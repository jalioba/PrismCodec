//! Видеоплеер: ядро mpv плюс GTK-виджет, в который оно рисует.

mod gl;
pub mod mpv;
pub mod tracks;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use libmpv2::Mpv;
use libmpv2::render::RenderContext;

pub use mpv::PlayerEvent;
use tracks::{Track, TrackType};

type Listener = Rc<RefCell<Option<Box<dyn Fn(PlayerEvent)>>>>;

/// Дешёвый в клонировании «пульт»: все клоны управляют одним плеером.
#[derive(Clone)]
pub struct Player {
    mpv: &'static Mpv,
    area: gtk::GLArea,
    render: Rc<RefCell<Option<RenderContext<'static>>>>,
    /// Файл, который попросили открыть раньше, чем появился render context.
    pending: Rc<RefCell<Option<String>>>,
    size: Rc<Cell<(i32, i32)>>,
    listener: Listener,
    /// Копия `eof-reached`: спрашивать mpv из потока отрисовки незачем.
    ended: Rc<Cell<bool>>,
    /// Есть открытый файл, позицию которого стоит запомнить.
    loaded: Rc<Cell<bool>>,
    remember: Rc<Cell<bool>>,
}

impl Player {
    /// Второе значение — предупреждение о пропущенном `mpv.conf`.
    pub fn new(setup: &mpv::Setup) -> anyhow::Result<(Self, bool)> {
        let (mpv, woken, conf_failed) = mpv::start(setup)?;
        let listener = Listener::default();
        let ended = Rc::new(Cell::new(false));
        gtk::glib::spawn_future_local({
            let listener = listener.clone();
            let ended = ended.clone();
            async move {
                while woken.recv().await.is_ok() {
                    mpv::drain_events(mpv, |event| {
                        if let PlayerEvent::EndReached(value) = &event {
                            let value = *value;
                            ended.set(value);
                        }
                        if let Some(listener) = listener.borrow().as_ref() {
                            listener(event);
                        }
                    });
                }
            }
        });
        let player = Self {
            mpv,
            listener,
            ended,
            area: gtk::GLArea::builder().hexpand(true).vexpand(true).build(),
            render: Rc::default(),
            pending: Rc::default(),
            size: Rc::default(),
            loaded: Rc::default(),
            remember: Rc::new(Cell::new(setup.resume)),
        };
        gl::connect(&player);
        // Сохранённого устройства может уже не быть: без замены не было бы звука.
        let device = player.property("audio-device").unwrap_or_default();
        if device != "auto" && !setup.keep_device {
            let devices = player.audio_devices();
            // Пустой список значит «ещё неизвестно», а не «устройства нет».
            if !devices.is_empty() && !devices.iter().any(|(n, _)| *n == device) {
                player.set_option("audio-device", "auto");
            }
        }
        Ok((player, conf_failed))
    }

    pub fn widget(&self) -> &gtk::GLArea {
        &self.area
    }

    /// Кому сообщать о событиях плеера. Слушатель один: окно.
    pub fn connect_events(&self, listener: impl Fn(PlayerEvent) + 'static) {
        self.listener.replace(Some(Box::new(listener)));
    }

    pub fn load(&self, target: &str) {
        self.save_position();
        self.ended.set(false);
        self.loaded.set(true);
        // Пауза переживает смену файла, поэтому снимаем её явно.
        self.command(&["set", "pause", "no"]);
        // Без render context mpv заиграл бы файл без картинки.
        if self.render.borrow().is_some() {
            self.command(&["loadfile", target]);
        } else {
            self.pending.replace(Some(target.to_owned()));
        }
    }

    /// Выгружает файл и отменяет отложенное открытие.
    pub fn stop(&self) {
        self.save_position();
        self.loaded.set(false);
        self.pending.take();
        self.command(&["stop"]);
    }

    /// Запоминает позицию текущего файла; у досмотренного забывает.
    /// Вызывать до `stop` и `loadfile`: команды выполняются по порядку.
    fn save_position(&self) {
        // Пока файл ждёт render context, запоминать нечего.
        if !self.loaded.get() || self.pending.borrow().is_some() || !self.remember.get() {
            return;
        }
        if self.ended.get() {
            self.command(&["delete-watch-later-config"]);
        } else {
            self.command(&["write-watch-later-config"]);
        }
    }

    pub fn ended(&self) -> bool {
        self.ended.get()
    }

    pub fn set_remember_position(&self, remember: bool) {
        self.remember.set(remember);
        self.set_option("resume-playback", if remember { "yes" } else { "no" });
    }

    pub fn set_option(&self, name: &str, value: &str) {
        self.command(&["set", name, value]);
    }

    /// Устройства вывода звука: имя для mpv и понятное описание.
    pub fn audio_devices(&self) -> Vec<(String, String)> {
        let count = self
            .property("audio-device-list/count")
            .and_then(|count| count.parse::<usize>().ok())
            .unwrap_or(0);
        (0..count)
            .filter_map(|index| {
                let name = self.property(&format!("audio-device-list/{index}/name"))?;
                let description = self.property(&format!("audio-device-list/{index}/description"));
                let description = description.unwrap_or_else(|| name.clone());
                Some((name, description))
            })
            .collect()
    }

    pub fn show_info(&self, on: bool) {
        mpv::observe_info(self.mpv, on);
    }

    /// Пауза/пуск. В конце файла «пуск» начинает его сначала.
    pub fn toggle_pause(&self) {
        if self.ended.get() {
            self.command(&["seek", "0", "absolute"]);
            self.command(&["set", "pause", "no"]);
        } else {
            self.command(&["cycle", "pause"]);
        }
    }

    pub fn tracks(&self, kind: TrackType) -> Vec<Track> {
        tracks::read(kind, |name| self.property(name))
    }

    pub fn property(&self, name: &str) -> Option<String> {
        self.mpv
            .get_property::<libmpv2::MpvStr>(name)
            .ok()
            .map(|value| value.to_string())
    }

    /// Останавливает ядро mpv перед выходом из процесса. После этого вызова
    /// плеером пользоваться нельзя, поэтому он только для конца `main`.
    pub fn shutdown(&self) {
        // С живым render context уничтожать ядро нельзя.
        if self.render.borrow().is_some() {
            return;
        }
        // SAFETY: вызывается один раз после выхода из главного цикла: задача
        // событий и колбэки GTK больше не выполняются, render context нет.
        unsafe { libmpv2_sys::mpv_terminate_destroy(self.mpv.ctx.as_ptr()) };
    }

    pub fn command(&self, args: &[&str]) {
        if let Err(error) = mpv::command_async(self.mpv, args) {
            eprintln!("PrismCodec: команда {args:?}: {error:#}");
        }
    }
}
