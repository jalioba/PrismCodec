//! Запасной декодер для форматов, которых не знает glycin: RAW камер, PSD и
//! другие. Работает отдельным процессом `magick` внутри песочницы `bwrap`.

use crate::i18n::{tr, trf};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use gtk::gio::prelude::{CancellableExt, CancellableExtManual};
use gtk::glib::thread_guard::ThreadGuard;
use gtk::{gdk, gio, glib};

use crate::media::External;

/// Жёсткий предел: собственный `-limit time` ImageMagick проверяет не везде.
const TIMEOUT: Duration = Duration::from_secs(60);

const MAGICK: &str = "/usr/bin/magick";

/// Песочница: чужой файл разбирают большие библиотеки на C, поэтому процессу
/// не видны ни домашняя папка, ни сеть. Писать можно только во временный
/// `/tmp`, который исчезает вместе с процессом. Сам файл приходит через stdin.
#[rustfmt::skip]
const SANDBOX: &[&str] = &[
    "bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
    "--ro-bind", "/usr", "/usr",
    "--symlink", "usr/lib", "/lib",
    "--symlink", "usr/lib", "/lib64",
    "--ro-bind-try", "/etc/ImageMagick-7", "/etc/ImageMagick-7",
    "--ro-bind-try", "/etc/fonts", "/etc/fonts",
    "--ro-bind-try", "/etc/ld.so.cache", "/etc/ld.so.cache",
    "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
    "--", MAGICK,
];

/// Пределы ImageMagick против повреждённых и вредных файлов.
const LIMITS: &[(&str, &str)] = &[
    ("memory", "2GiB"),
    ("map", "4GiB"),
    ("disk", "4GiB"),
    ("width", "16KP"),
    ("height", "16KP"),
    ("time", "60"),
];

/// Команда декодирования. Имя файла в неё не попадает: символы вроде `[`, `@`
/// и `:` имеют для ImageMagick особый смысл.
fn command(format: External) -> Vec<String> {
    let mut args: Vec<String> = SANDBOX.iter().map(|&arg| arg.to_owned()).collect();
    for (name, value) in LIMITS {
        args.extend(["-limit", name, value].map(str::to_owned));
    }
    if format.raw {
        // Баланс белого, записанный камерой.
        args.extend(["-define", "dng:use-camera-wb=true"].map(str::to_owned));
    }
    // XCF читается как список слоёв, их надо объединить. У остальных берём
    // первый кадр: у PSD это уже сведённая картинка.
    let layered = format.coder == "XCF";
    // Явный формат: по содержимому другой декодер выбрать нельзя. Именно
    // /dev/stdin, а не «-»: для «-» ImageMagick сначала копирует весь файл.
    let frame = if layered { "" } else { "[0]" };
    args.push(format!("{}:/dev/stdin{frame}", format.coder));
    if layered {
        args.extend(["-background", "none", "-layers", "merge"].map(str::to_owned));
    }
    // Это нужно и для RAW: ImageMagick не поворачивает кадр сам, а только
    // помечает ориентацию.
    args.push("-auto-orient".to_owned());
    args.extend(
        [
            "-colorspace",
            "sRGB",
            "-depth",
            "8",
            "-compress",
            "none",
            "tiff:-",
        ]
        .map(str::to_owned),
    );
    args
}

/// Открывает только обычный файл: на именованном канале открытие зависло бы.
fn open(path: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err(tr("Это не обычный файл", "Not a regular file").to_owned());
    }
    Ok(file)
}

/// Декодирует файл. При отмене и по тайм-ауту процесс убивается.
pub async fn decode(
    path: &Path,
    format: External,
    cancel: gio::Cancellable,
) -> Result<gdk::Texture, String> {
    // ImageMagick в пакете необязателен: без подсказки ошибка bwrap непонятна.
    if !Path::new(MAGICK).exists() {
        return Err(tr(
            "Для этого формата установите пакет imagemagick",
            "Install the imagemagick package to open this format",
        )
        .to_owned());
    }
    let launcher = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    );
    launcher.take_stdin_fd(Some(open(path)?.into()));
    let args = command(format);
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let process = launcher.spawn(&args).map_err(|error| {
        trf!(
            "Не запустился декодер (нужны bubblewrap и imagemagick): {error}",
            "The decoder did not start (bubblewrap and imagemagick are required): {error}"
        )
    })?;

    // Убитый bwrap забирает с собой magick (--die-with-parent) и его /tmp.
    // Колбэк обязан быть Send, а Subprocess таковым не объявлен. ThreadGuard
    // разрешает это и паникует при обращении из чужого потока; cancel() у нас
    // вызывается только из главного.
    let child = ThreadGuard::new(process.clone());
    let handler = cancel.connect_cancelled(move |_| child.get_ref().force_exit());
    let output = gio::CancellableFuture::new(process.communicate_future(None), cancel.clone());
    let output = glib::future_with_timeout(TIMEOUT, output).await;
    if let Some(handler) = handler {
        cancel.disconnect_cancelled(handler);
    }
    let Ok(output) = output else {
        process.force_exit();
        return Err(tr(
            "Декодирование заняло слишком много времени",
            "Decoding took too long",
        )
        .to_owned());
    };
    let (stdout, stderr) = output
        .map_err(|_| tr("Отменено", "Cancelled").to_owned())?
        .map_err(|error| error.to_string())?;
    if !process.is_successful() {
        let message = stderr.map_or_else(String::new, |bytes| {
            String::from_utf8_lossy(&bytes).chars().take(300).collect()
        });
        return Err(trf!(
            "ImageMagick не смог прочитать файл. {message}",
            "ImageMagick could not read the file. {message}"
        ));
    }
    let bytes: glib::Bytes = stdout.ok_or(tr(
        "ImageMagick ничего не вернул",
        "ImageMagick returned nothing",
    ))?;
    if cancel.is_cancelled() {
        return Err(tr("Отменено", "Cancelled").to_owned());
    }
    // Разбор большого TIFF тоже не должен подвешивать интерфейс.
    gio::spawn_blocking(move || gdk::Texture::from_bytes(&bytes))
        .await
        .map_err(|_| tr("Сбой при разборе картинки", "Failed to parse the picture").to_owned())?
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(coder: &'static str, raw: bool) -> String {
        command(External { coder, raw }).join(" ")
    }

    #[test]
    fn runs_inside_sandbox_without_network() {
        let command = joined("PSD", false);
        assert!(command.starts_with("bwrap --unshare-all --die-with-parent"));
        assert!(!command.contains("/home"));
        assert!(command.contains("-- /usr/bin/magick -limit memory 2GiB"));
    }

    #[test]
    fn raw_uses_camera_white_balance_and_is_rotated() {
        let command = joined("CR2", true);
        assert!(command.contains("dng:use-camera-wb=true CR2:/dev/stdin[0]"));
        assert!(command.contains("-auto-orient"));
    }

    #[test]
    fn xcf_layers_are_merged_and_other_formats_take_first_frame() {
        assert!(joined("XCF", false).contains("XCF:/dev/stdin -background none -layers merge"));
        assert!(joined("PSD", false).contains("PSD:/dev/stdin[0] -auto-orient"));
    }

    #[test]
    fn only_regular_files_are_opened() {
        assert!(open(Path::new("/dev/null")).is_err());
    }
}
