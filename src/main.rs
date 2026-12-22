mod app;
mod i18n;
mod image;
mod media;
mod player;
mod playlist;
mod settings;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "dev.prismcodec.PrismCodec";

fn main() -> glib::ExitCode {
    // С Vulkan-рендерером GTK (по умолчанию) видео в полном экране теряло
    // кадры, с GL — нет. Свой GSK_RENDERER пользователя имеет приоритет.
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: самое начало main, других потоков ещё нет.
        unsafe { std::env::set_var("GSK_RENDERER", "gl") };
    }

    // Язык нужен раньше всего: уже чтение настроек может выдать предупреждение.
    let language = settings::saved_language(&settings::settings_path());
    i18n::init(&language, &glib::language_names());
    // Строки самих GTK и libadwaita следуют той же настройке.
    if language != "auto" {
        // SAFETY: самое начало main, других потоков ещё нет.
        unsafe { std::env::set_var("LANGUAGE", &language) };
    }

    let application = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // GTK при инициализации применяет системную локаль, а libmpv отказывается
    // создаваться, если разделитель дробной части не "C". Возвращаем только его.
    application.connect_startup(|_| {
        // SAFETY: на этом этапе работает только главный поток приложения,
        // а строка — статический NUL-терминированный литерал.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        app::load_style();
    });

    let window = app::WindowSlot::default();

    application.connect_activate({
        let window = window.clone();
        move |application| {
            window.present(application);
        }
    });

    let opener = window.clone();
    application.connect_open(move |application, files, _hint| {
        let Some(file) = files.first() else { return };
        if let Some(shell) = opener.present(application) {
            shell.open(file.clone());
        }
    });

    let code = application.run();
    window.shutdown();
    code
}
