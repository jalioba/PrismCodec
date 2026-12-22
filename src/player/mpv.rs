//! Всё общение с ядром mpv: запуск, команды, события.

use std::ffi::{CString, c_char};
use std::path::Path;

use anyhow::{Context, anyhow};
use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv, mpv_error};

/// Что отдать mpv: обычный путь, а если его нет (или он не UTF-8) — URI.
pub fn target(path: Option<&Path>, uri: &str) -> String {
    path.and_then(Path::to_str).unwrap_or(uri).to_owned()
}

/// То, что интерфейсу нужно знать о плеере.
#[derive(Debug, PartialEq)]
pub enum PlayerEvent {
    Time(f64),
    Duration(f64),
    Pause(bool),
    Volume(f64),
    EndReached(bool),
    Idle(bool),
    Failed,
    /// Свойство для панели информации; пустая строка — значения нет.
    Info(String, String),
}

/// Идентификатор наблюдения панели информации: по нему его и снимают.
const INFO_ID: u64 = 1;

/// Что показывает панель информации.
pub const INFO_PROPERTIES: &[&str] = &[
    "file-format",
    "video-codec",
    "video-params/w",
    "video-params/h",
    "container-fps",
    "video-bitrate",
    "hwdec-current",
    "frame-drop-count",
    "decoder-frame-drop-count",
    "audio-codec-name",
    "audio-params/channel-count",
    "audio-params/samplerate",
    "audio-bitrate",
];

/// С чем запускать ядро.
pub struct Setup<'a> {
    /// Настройки из окна в виде опций mpv.
    pub options: &'a [(&'static str, String)],
    /// Пользовательский `mpv.conf`, он сильнее настроек из окна.
    pub conf: &'a Path,
    /// Куда складывать запомненные позиции.
    pub state_dir: &'a Path,
    pub resume: bool,
    /// Устройство звука задано в `mpv.conf`: подменять его нельзя.
    pub keep_device: bool,
}

/// Порядок: настройки окна, потом `mpv.conf`, потом обязательные для
/// встраивания опции — каждый следующий слой сильнее предыдущего.
fn create(setup: &Setup, with_conf: bool) -> libmpv2::Result<Mpv> {
    Mpv::with_initializer(|init| {
        let set = |name: &str, value: &str| {
            // Одна неверная настройка не должна мешать запуску.
            if let Err(error) = init.set_option(name, value) {
                eprintln!("PrismCodec: опция {name}={value}: {error}");
            }
        };
        // Подхватывать субтитры, лежащие рядом с видео.
        set("sub-auto", "fuzzy");
        set("msg-level", "all=warn");
        for (name, value) in setup.options {
            set(name, value);
        }
        set("resume-playback", if setup.resume { "yes" } else { "no" });
        // Иначе позиция вернула бы и старые яркость, громкость и фильтры.
        set("watch-later-options", "start,aid,sid,sub-delay,audio-delay");
        // Выбранная дорожка и задержки относятся только к своему файлу.
        set("reset-on-next-file", "aid,sid,sub-delay,audio-delay");
        if with_conf
            && let Some(conf) = setup.conf.to_str()
            && setup.conf.is_file()
        {
            init.load_config(conf)?;
        }
        if let Some(folder) = setup.state_dir.to_str() {
            set("watch-later-dir", folder);
        }
        // Рисуем сами через render API, своё окно mpv открывать не должен.
        set("vo", "libmpv");
        // Иначе render() ждёт времени показа кадра и замораживает интерфейс.
        set("video-timing-offset", "0");
        set("idle", "yes");
        set("keep-open", "yes");
        set("save-position-on-quit", "no");
        set("terminal", "yes");
        set("input-terminal", "no");
        // Подробные логи для отладки: PRISMCODEC_MSG_LEVEL=all=warn,vo/libmpv=v
        if let Ok(level) = std::env::var("PRISMCODEC_MSG_LEVEL") {
            set("msg-level", &level);
        }
        Ok(())
    })
}

/// Создаёт ядро mpv. Оно одно на процесс и живёт до выхода, поэтому
/// намеренно «утекает»: так ссылка на него получает время жизни `'static`.
///
/// Второе значение сообщает, что в очереди есть события, третье — что с
/// `mpv.conf` запуститься не удалось и он пропущен.
pub fn start(setup: &Setup) -> anyhow::Result<(&'static Mpv, async_channel::Receiver<()>, bool)> {
    let (mut mpv, conf_failed) = match create(setup, true) {
        Ok(mpv) => (mpv, false),
        Err(error) => {
            // Редактор mpv.conf живёт внутри приложения: оно обязано открыться.
            eprintln!("PrismCodec: запуск с mpv.conf не удался: {error}");
            let mpv = create(setup, false).map_err(|error| anyhow!("{error}"))?;
            (mpv, true)
        }
    };

    // Колбэк приходит из потока mpv: трогать отсюда mpv и GTK нельзя,
    // можно только разбудить главный цикл. Одного «звонка» в очереди хватает.
    let (wake, woken) = async_channel::bounded::<()>(1);
    mpv.set_wakeup_callback(move || {
        let _ = wake.try_send(());
    });

    for (name, format) in [
        ("time-pos", Format::Double),
        ("duration", Format::Double),
        ("pause", Format::Flag),
        ("volume", Format::Double),
        ("eof-reached", Format::Flag),
        ("idle-active", Format::Flag),
    ] {
        mpv.observe_property(name, format, 0)
            .map_err(|error| anyhow!("{error}"))
            .with_context(|| format!("наблюдение за {name}"))?;
    }

    Ok((Box::leak(Box::new(mpv)), woken, conf_failed))
}

/// Вычитывает все накопившиеся события.
pub fn drain_events(mpv: &Mpv, mut handle: impl FnMut(PlayerEvent)) {
    while let Some(event) = mpv.wait_event(0.0) {
        match event {
            Ok(Event::PropertyChange {
                name,
                change,
                reply_userdata: INFO_ID,
            }) => {
                let value = match change {
                    PropertyData::Str(value) => value.to_owned(),
                    _ => String::new(),
                };
                handle(PlayerEvent::Info(name.to_owned(), value));
            }
            Ok(Event::PropertyChange { name, change, .. }) => match (name, change) {
                ("time-pos", PropertyData::Double(v)) => handle(PlayerEvent::Time(v)),
                ("duration", PropertyData::Double(v)) => handle(PlayerEvent::Duration(v)),
                ("pause", PropertyData::Flag(v)) => handle(PlayerEvent::Pause(v)),
                ("volume", PropertyData::Double(v)) => handle(PlayerEvent::Volume(v)),
                ("eof-reached", PropertyData::Flag(v)) => handle(PlayerEvent::EndReached(v)),
                ("idle-active", PropertyData::Flag(v)) => handle(PlayerEvent::Idle(v)),
                _ => {}
            },
            Ok(_) => {}
            Err(libmpv2::Error::Raw(code))
                if code == mpv_error::LoadingFailed
                    || code == mpv_error::NothingToPlay
                    || code == mpv_error::UnknownFormat
                    || code == mpv_error::AoInitFailed
                    || code == mpv_error::VoInitFailed =>
            {
                handle(PlayerEvent::Failed);
            }
            Err(error) => eprintln!("PrismCodec: ошибка mpv: {error}"),
        }
    }
}

/// Включает и выключает наблюдение за свойствами панели информации.
pub fn observe_info(mpv: &Mpv, on: bool) {
    let result = if on {
        INFO_PROPERTIES
            .iter()
            .try_for_each(|name| mpv.observe_property(name, Format::String, INFO_ID))
    } else {
        mpv.unobserve_property(INFO_ID)
    };
    if let Err(error) = result {
        eprintln!("PrismCodec: панель информации: {error}");
    }
}

/// Команда без ожидания ответа: главный поток заодно рисует видео,
/// и ждать в нём ядро mpv нельзя. В обёртке libmpv2 такой функции нет.
pub fn command_async(mpv: &Mpv, args: &[&str]) -> anyhow::Result<()> {
    let args = args
        .iter()
        .map(|arg| CString::new(*arg))
        .collect::<Result<Vec<_>, _>>()?;
    let mut pointers: Vec<*const c_char> = args.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());

    // SAFETY: handle жив (его держит `&Mpv`), массив заканчивается NULL,
    // строки живут до конца вызова, а mpv копирует их до возврата.
    let code =
        unsafe { libmpv2_sys::mpv_command_async(mpv.ctx.as_ptr(), 0, pointers.as_mut_ptr()) };
    anyhow::ensure!(code >= 0, "mpv вернул код {code}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn target_prefers_local_path() {
        let path = Path::new("/tmp/фильм 1.mkv");
        assert_eq!(target(Some(path), "file:///x"), "/tmp/фильм 1.mkv");
    }

    #[test]
    fn target_falls_back_to_uri() {
        let uri = "https://example.com/a.mp4";
        assert_eq!(target(None, uri), uri);
    }

    #[test]
    fn target_uses_uri_for_non_utf8_path() {
        let path = Path::new(OsStr::from_bytes(b"/tmp/\xff.mkv"));
        assert_eq!(
            target(Some(path), "file:///tmp/%FF.mkv"),
            "file:///tmp/%FF.mkv"
        );
    }
}
