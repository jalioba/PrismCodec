//! Где лежат настройки и когда они записываются.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;

use super::{Settings, changed, conf_keys, load, save};

/// Пауза перед записью: ползунок присылает десятки изменений в секунду.
const SAVE_DELAY: Duration = Duration::from_millis(500);

pub struct Store {
    path: PathBuf,
    pub conf_path: PathBuf,
    pub state_dir: PathBuf,
    value: RefCell<Settings>,
    /// Опции из `mpv.conf`, какими они были при запуске.
    pub overridden: HashSet<String>,
    pending: Cell<u64>,
    dirty: Cell<bool>,
    pub warning: Option<String>,
}

/// Файл настроек из окна.
pub fn settings_path() -> PathBuf {
    glib::user_config_dir().join("prismcodec/settings.toml")
}

impl Store {
    pub fn open() -> Rc<Self> {
        let path = settings_path();
        let config = glib::user_config_dir().join("prismcodec");
        let conf_path = config.join("mpv.conf");
        let (value, warning) = load(&path);
        let overridden = std::fs::read(&conf_path)
            .map(|bytes| conf_keys(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default();
        Rc::new(Self {
            path,
            conf_path,
            // Свой каталог, чтобы не смешиваться с позициями обычного mpv.
            state_dir: ::glib::user_state_dir().join("prismcodec/watch_later"),
            value: RefCell::new(value),
            overridden,
            pending: Cell::new(0),
            dirty: Cell::new(false),
            warning,
        })
    }

    pub fn get(&self) -> Settings {
        self.value.borrow().clone()
    }

    /// Меняет настройки и возвращает опции, которые нужно отправить mpv.
    pub fn update(
        self: &Rc<Self>,
        change: impl FnOnce(&mut Settings),
    ) -> Vec<(&'static str, String)> {
        let old = self.get();
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return Vec::new();
        }
        let options = changed(&old, &new, &self.overridden);
        self.value.replace(new);
        self.schedule_save();
        options
    }

    fn schedule_save(self: &Rc<Self>) {
        self.dirty.set(true);
        let number = self.pending.get() + 1;
        self.pending.set(number);
        let store = self.clone();
        glib::timeout_add_local_once(SAVE_DELAY, move || {
            if store.pending.get() == number {
                store.flush();
            }
        });
    }

    /// Записывает несохранённое сейчас же: нужно при закрытии окна.
    pub fn flush(&self) {
        if self.dirty.take()
            && let Err(error) = save(&self.path, &self.value.borrow())
        {
            eprintln!("PrismCodec: не удалось сохранить настройки: {error}");
        }
    }
}
