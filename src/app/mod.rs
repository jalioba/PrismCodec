//! Окно приложения: что открыть, горячие клавиши, полный экран.

mod controls;
mod editor;
mod info;
mod input;
mod preferences;

use crate::i18n::tr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::image::ImagePage;
use crate::media::{self, Kind};
use crate::player::{Player, PlayerEvent, mpv};
use crate::playlist;
use crate::settings::Store;
use controls::Controls;
use info::InfoPanel;

/// Через сколько без движения мыши прятать панели в полном экране.
const HIDE_AFTER: Duration = Duration::from_millis(2500);

/// Стиль панели информации.
pub fn load_style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(".info-panel { padding: 8px 12px; border-radius: 8px; }");
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Единственное окно процесса: создаётся при первом обращении.
#[derive(Clone, Default)]
pub struct WindowSlot(Rc<RefCell<Option<Rc<Shell>>>>);

impl WindowSlot {
    /// Вызывать только после завершения главного цикла.
    pub fn shutdown(&self) {
        if let Some(shell) = self.0.borrow().as_ref() {
            shell.player.shutdown();
        }
    }

    /// Показывает окно. `None`, если mpv не запустился.
    pub fn present(&self, application: &adw::Application) -> Option<Rc<Shell>> {
        if let Some(shell) = self.0.borrow().as_ref() {
            shell.window.present();
            return Some(shell.clone());
        }

        let mut store = Store::open();
        let options = store.get().options();
        let setup = mpv::Setup {
            options: &options,
            conf: &store.conf_path,
            state_dir: &store.state_dir,
            resume: store.get().remember_position,
            keep_device: store.overridden.contains("audio-device"),
        };
        let (player, conf_failed) = match Player::new(&setup) {
            Ok(player) => player,
            Err(error) => {
                eprintln!(
                    "PrismCodec: {}: {error:#}",
                    tr("не удалось запустить mpv", "could not start mpv")
                );
                application.quit();
                return None;
            }
        };
        // Пропущенный mpv.conf ничего не задаёт: строки не блокируем.
        if conf_failed && let Some(store) = Rc::get_mut(&mut store) {
            store.overridden.clear();
        }
        let shell = Shell::build(application, player, store);
        shell.window.present();
        if let Some(warning) = &shell.store.warning {
            shell.toast(warning);
        }
        if conf_failed {
            shell.toast(tr(
                "mpv.conf содержит ошибку и пропущен",
                "mpv.conf has an error and was skipped",
            ));
        }
        self.0.replace(Some(shell.clone()));
        Some(shell)
    }
}

/// Всё, из чего состоит окно. Колбэки держат только `Weak<Shell>`:
/// сильные ссылки из виджетов на `Shell` образовали бы цикл.
pub struct Shell {
    application: adw::Application,
    window: adw::ApplicationWindow,
    toolbar: adw::ToolbarView,
    toasts: adw::ToastOverlay,
    /// Страницы «empty», «video», «image».
    pages: gtk::Stack,
    player: Player,
    images: ImagePage,
    controls: Controls,
    info: InfoPanel,
    store: Rc<Store>,
    current: RefCell<Option<gio::File>>,
    paused: Cell<bool>,
    /// Текущее видео не открылось; ждём, уйдёт ли mpv в простой.
    failed: Cell<bool>,
    /// Cookie запрета засыпания экрана; 0 — запрета нет.
    inhibit: Cell<u32>,
    /// Идёт сохранение фото: открывать другое и закрывать окно рано.
    saving: Cell<bool>,
    /// Номер последнего таймера скрытия панелей.
    hide_timer: Cell<u64>,
}

impl Shell {
    fn build(application: &adw::Application, player: Player, store: Rc<Store>) -> Rc<Self> {
        let images = ImagePage::new();
        let controls = Controls::new(&player, images.view());

        let open = gtk::Button::with_label(tr("Открыть файл…", "Open File…"));
        open.set_action_name(Some("win.open"));
        open.set_halign(gtk::Align::Center);
        open.add_css_class("pill");
        open.add_css_class("suggested-action");
        let empty = adw::StatusPage::builder()
            .title("PrismCodec")
            .description(tr(
                "Перетащите сюда видео или фото",
                "Drop a video or a photo here",
            ))
            .child(&open)
            .build();

        // Логотип вшит в программу: под `cargo run` иконки в системе ещё нет.
        let logo = glib::Bytes::from_static(include_bytes!("../../LOGO.png"));
        match gtk::gdk::Texture::from_bytes(&logo) {
            Ok(texture) => empty.set_paintable(Some(&texture)),
            Err(error) => eprintln!("PrismCodec: логотип: {error}"),
        }

        let pages = gtk::Stack::new();
        pages.add_named(&empty, Some("empty"));
        pages.add_named(player.widget(), Some("video"));
        pages.add_named(images.widget(), Some("image"));

        let info = InfoPanel::new();
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&pages));
        overlay.add_overlay(&info.label);

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&overlay));

        let header = adw::HeaderBar::new();
        let open_button = gtk::Button::from_icon_name("document-open-symbolic");
        open_button.set_action_name(Some("win.open"));
        open_button.set_tooltip_text(Some(tr("Открыть (Ctrl+O)", "Open (Ctrl+O)")));
        header.pack_start(&open_button);
        for (icon, action, tooltip) in [
            (
                "emblem-system-symbolic",
                "win.preferences",
                tr("Настройки (Ctrl+,)", "Settings (Ctrl+,)"),
            ),
            (
                "dialog-information-symbolic",
                "win.info",
                tr("Информация (i)", "Information (i)"),
            ),
        ] {
            let button = gtk::Button::from_icon_name(icon);
            button.set_action_name(Some(action));
            button.set_tooltip_text(Some(tooltip));
            header.pack_end(&button);
        }

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_bottom_bar(&controls.bar);
        toolbar.set_top_bar_style(adw::ToolbarStyle::Raised);
        toolbar.set_bottom_bar_style(adw::ToolbarStyle::Raised);
        toolbar.set_reveal_bottom_bars(false);
        toolbar.set_content(Some(&toasts));

        let window = adw::ApplicationWindow::builder()
            .application(application)
            .title("PrismCodec")
            .default_width(1280)
            .default_height(720)
            .content(&toolbar)
            .build();

        let shell = Rc::new(Self {
            application: application.clone(),
            window,
            toolbar,
            toasts,
            pages,
            player,
            images,
            controls,
            info,
            store,
            current: RefCell::default(),
            paused: Cell::new(false),
            failed: Cell::new(false),
            saving: Cell::new(false),
            inhibit: Cell::new(0),
            hide_timer: Cell::new(0),
        });
        shell.connect_player();
        shell.connect_files();
        input::connect(&shell);
        shell
    }

    fn connect_player(self: &Rc<Self>) {
        let shell = Rc::downgrade(self);
        self.player.connect_events(move |event| {
            let Some(shell) = shell.upgrade() else { return };
            match event {
                PlayerEvent::Time(seconds) => shell.controls.set_time(seconds),
                PlayerEvent::Duration(seconds) => shell.controls.set_duration(seconds),
                PlayerEvent::Volume(volume) => shell.controls.set_volume(volume),
                PlayerEvent::Pause(paused) => {
                    shell.paused.set(paused);
                    shell.controls.set_paused(paused);
                    shell.update_inhibit();
                }
                PlayerEvent::EndReached(ended) => {
                    if ended && shell.page() == "video" && shell.store.get().play_next {
                        shell.follow();
                    }
                }
                PlayerEvent::Info(name, value) => shell.info.set(name, value),
                PlayerEvent::Failed => {
                    shell.toast(tr("Не удалось открыть файл", "Could not open the file"));
                    shell.failed.set(true);
                }
                // В списке воспроизведения mpv после ошибки идёт дальше,
                // поэтому пустую страницу показываем, только когда играть нечего.
                PlayerEvent::Idle(idle) => {
                    if idle && shell.failed.take() && shell.page() == "video" {
                        shell.show_page("empty");
                    }
                }
            }
        });
    }

    fn page(&self) -> glib::GString {
        self.pages.visible_child_name().unwrap_or_default()
    }

    fn show_page(&self, name: &str) {
        self.pages.set_visible_child_name(name);
        if name != "video" {
            self.set_info(false);
        }
        if name != "empty" {
            self.controls.bar.set_visible_child_name(name);
        }
        // В полном экране панели остаются как были: пользователь мог только
        // что нажать на них «следующий». На пустой странице они нужны всегда.
        let visible =
            name == "empty" || !self.window.is_fullscreen() || self.toolbar.reveals_top_bars();
        self.set_chrome(visible);
        self.update_inhibit();
    }

    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    pub fn open(self: &Rc<Self>, file: gio::File) {
        let kind = file.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE);
        if kind == gio::FileType::Directory {
            self.toast(tr(
                "Папки пока не открываются",
                "Folders cannot be opened yet",
            ));
            return;
        }
        let name = file.basename().unwrap_or_default();
        let target = mpv::target(file.path().as_deref(), &file.uri());
        if media::kind_of(&name) != Kind::Subtitle {
            let next = file.clone();
            if self.guard(move |shell| shell.open(next.clone())) {
                return;
            }
            self.images.view().end_edit();
        }
        match media::kind_of(&name) {
            Kind::Subtitle => {
                if self.page() == "video" {
                    self.player.command(&["sub-add", &target, "select"]);
                } else {
                    self.toast(tr("Сначала откройте видео", "Open a video first"));
                }
                return;
            }
            Kind::Image => {
                // Вернуться к этому видео из интерфейса нельзя: выгружаем.
                self.player.stop();
                self.show_page("image");
                self.images.load(file.clone());
            }
            Kind::Video => {
                self.images.clear();
                // Сначала страница: при первом показе создаётся render context.
                self.show_page("video");
                self.failed.set(false);
                self.player.load(&target);
            }
        }
        self.window.set_title(Some(&name.to_string_lossy()));
        self.current.replace(Some(file));
    }

    /// Соседний файл того же типа в папке. Папку читаем в отдельном потоке:
    /// большая или сетевая заморозила бы окно.
    fn step(self: &Rc<Self>, delta: isize) {
        let Some(file) = self.current.borrow().clone() else {
            return;
        };
        let Some(path) = file.path() else { return };
        let shell = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let kind = media::kind_of(&path);
            let next = gio::spawn_blocking(move || playlist::step(&path, kind, delta)).await;
            let (Some(shell), Ok(Some(next))) = (shell.upgrade(), next) else {
                return;
            };
            // Пока читали папку, пользователь мог открыть что-то другое.
            if shell.current.borrow().as_ref() == Some(&file) {
                shell.open(gio::File::for_path(next));
            }
        });
    }

    fn set_info(&self, on: bool) {
        if on == self.info.label.is_visible() {
            return;
        }
        self.info.clear();
        self.info.label.set_visible(on);
        self.player.show_info(on);
    }

    fn toggle_info(&self) {
        if self.page() == "video" {
            self.set_info(!self.info.label.is_visible());
        }
    }

    fn show_preferences(&self) {
        if self.window.visible_dialog().is_some() {
            return;
        }
        self.set_chrome(true);
        preferences::dialog(&self.store, &self.player, self.page() == "video")
            .present(Some(&self.window));
    }

    /// Следующий файл в папке после досмотренного; на последнем остаёмся.
    fn follow(self: &Rc<Self>) {
        let Some(file) = self.current.borrow().clone() else {
            return;
        };
        let Some(path) = file.path() else { return };
        let shell = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let kind = media::kind_of(&path);
            let next = gio::spawn_blocking(move || playlist::following(&path, kind)).await;
            let (Some(shell), Ok(Some(next))) = (shell.upgrade(), next) else {
                return;
            };
            // Пока читалась папка, пользователь мог перемотать или сменить файл.
            if shell.current.borrow().as_ref() == Some(&file)
                && shell.page() == "video"
                && shell.player.ended()
            {
                shell.open(gio::File::for_path(next));
            }
        });
    }

    /// Меню со списком видео в папке: строится при каждом открытии.
    fn connect_files(self: &Rc<Self>) {
        let shell = Rc::downgrade(self);
        self.controls.files.set_create_popup_func(move |button| {
            let list = gtk::ListBox::new();
            list.set_selection_mode(gtk::SelectionMode::None);
            let scroll = gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .propagate_natural_width(true)
                .max_content_height(480)
                .build();
            let popover = gtk::Popover::builder().child(&scroll).build();
            button.set_popover(Some(&popover));
            if let Some(shell) = shell.upgrade() {
                shell.fill_files(&list, &popover);
            }
        });
    }

    fn fill_files(self: &Rc<Self>, list: &gtk::ListBox, popover: &gtk::Popover) {
        let Some(current) = self.current.borrow().as_ref().and_then(|file| file.path()) else {
            return;
        };
        let shell = Rc::downgrade(self);
        let (list, popover) = (list.clone(), popover.downgrade());
        glib::spawn_future_local(async move {
            let folder = current.clone();
            let kind = media::kind_of(&current);
            let Ok(files) = gio::spawn_blocking(move || playlist::siblings(&folder, kind)).await
            else {
                return;
            };
            for path in files {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let label = gtk::Label::builder()
                    .label(name.as_ref())
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .max_width_chars(48)
                    .xalign(0.0)
                    .build();
                let button = gtk::Button::builder().child(&label).build();
                button.add_css_class("flat");
                if path == current {
                    button.add_css_class("accent");
                }
                let shell = shell.clone();
                let popover = popover.clone();
                button.connect_clicked(move |_| {
                    if let Some(popover) = popover.upgrade() {
                        popover.popdown();
                    }
                    if let Some(shell) = shell.upgrade() {
                        shell.open(gio::File::for_path(&path));
                    }
                });
                list.append(&button);
            }
        });
    }

    /// Не даём экрану гаснуть, пока видео на экране и играет.
    fn update_inhibit(&self) {
        let wanted = self.page() == "video" && !self.paused.get();
        let cookie = self.inhibit.get();
        if wanted && cookie == 0 {
            self.inhibit.set(self.application.inhibit(
                Some(&self.window),
                gtk::ApplicationInhibitFlags::IDLE,
                Some(tr("Воспроизведение видео", "Playing a video")),
            ));
        } else if !wanted && cookie != 0 {
            self.application.uninhibit(cookie);
            self.inhibit.set(0);
        }
    }

    fn set_chrome(&self, visible: bool) {
        self.toolbar.set_reveal_top_bars(visible);
        self.toolbar
            .set_reveal_bottom_bars(visible && self.page() != "empty");
        self.window
            .set_cursor_from_name(if visible { None } else { Some("none") });
    }

    /// Показать панели и спрятать их снова после паузы (только в полном экране).
    fn wake_chrome(self: &Rc<Self>) {
        self.set_chrome(true);
        let number = self.hide_timer.get() + 1;
        self.hide_timer.set(number);
        let shell = Rc::downgrade(self);
        glib::timeout_add_local_once(HIDE_AFTER, move || {
            let Some(shell) = shell.upgrade() else { return };
            if shell.hide_timer.get() == number
                && shell.window.is_fullscreen()
                && !shell.controls.menu_open()
                && !shell.editing()
                && shell.window.visible_dialog().is_none()
                && shell.page() != "empty"
            {
                shell.set_chrome(false);
            }
        });
    }

    fn choose_file(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title(tr("Открыть", "Open"))
            .build();
        if let Some(folder) = self
            .current
            .borrow()
            .as_ref()
            .and_then(|file| file.parent())
        {
            dialog.set_initial_folder(Some(&folder));
        }
        let shell = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            // Err — это и отмена пользователем, поэтому молчим.
            if let (Some(shell), Ok(file)) = (shell.upgrade(), result) {
                shell.open(file);
            }
        });
    }
}
