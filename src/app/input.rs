//! Ввод: действия окна, клавиши, мышь, перетаскивание файлов.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gdk::{self, Key};
use gtk::{gio, glib};

use super::Shell;

type Action = (&'static str, fn(&Rc<Shell>));

/// Действия, на которые ссылаются и кнопки, и клавиши.
const ACTIONS: &[Action] = &[
    ("open", |s| s.choose_file()),
    ("add-subtitles", |s| s.choose_file()),
    ("play", |s| s.player.toggle_pause()),
    ("previous", |s| s.step(-1)),
    ("next", |s| s.step(1)),
    ("fullscreen", |s| {
        s.window.set_fullscreened(!s.window.is_fullscreen())
    }),
    ("zoom-in", |s| s.images.view().zoom_by(1.25)),
    ("zoom-out", |s| s.images.view().zoom_by(0.8)),
    ("zoom-fit", |s| s.images.view().fit()),
    ("zoom-actual", |s| s.images.view().actual_size()),
    ("rotate", |s| s.images.view().rotate()),
    ("preferences", |s| s.show_preferences()),
    ("info", |s| s.toggle_info()),
    ("edit", |s| s.toggle_edit()),
    ("edit-save", |s| s.save_as(None)),
    ("undo", |s| {
        s.images.view().change_drawing(|drawing| drawing.undo())
    }),
    ("redo", |s| {
        s.images.view().change_drawing(|drawing| drawing.redo())
    }),
    ("edit-clear", |s| {
        s.images.view().change_drawing(|drawing| drawing.clear())
    }),
];

pub fn connect(shell: &Rc<Shell>) {
    for &(name, run) in ACTIONS {
        let action = gio::SimpleAction::new(name, None);
        let shell_ref = Rc::downgrade(shell);
        action.connect_activate(move |_, _| {
            if let Some(shell) = shell_ref.upgrade() {
                run(&shell);
            }
        });
        shell.window.add_action(&action);
    }
    keys(shell);
    mouse(shell);
    drop_files(shell);

    let shell_ref = Rc::downgrade(shell);
    shell.window.connect_fullscreened_notify(move |window| {
        let Some(shell) = shell_ref.upgrade() else {
            return;
        };
        // В полном экране панели лежат поверх картинки и не сдвигают её.
        let full = window.is_fullscreen();
        shell.toolbar.set_extend_content_to_top_edge(full);
        shell.toolbar.set_extend_content_to_bottom_edge(full);
        if full {
            shell.wake_chrome();
        } else {
            shell.set_chrome(true);
        }
    });

    // Плеер живёт до конца процесса и не получает Drop, поэтому звук
    // останавливаем явно. Render context освободится в unrealize.
    let player = shell.player.clone();
    let images = shell.images.clone();
    let store = shell.store.clone();
    let shell_ref = Rc::downgrade(shell);
    shell.window.connect_close_request(move |_| {
        // До остановки плеера и декодера: пользователь может передумать.
        if let Some(shell) = shell_ref.upgrade()
            && shell.guard(|shell| shell.window.close())
        {
            return glib::Propagation::Stop;
        }
        store.flush();
        // Останавливает и идущее декодирование отдельным процессом.
        images.clear();
        // Заодно запоминает позицию.
        player.stop();
        glib::Propagation::Proceed
    });
}

fn keys(shell: &Rc<Shell>) {
    let keys = gtk::EventControllerKey::new();
    // Capture: иначе кнопки и ползунки в фокусе забирают пробел и стрелки.
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let shell_ref = Rc::downgrade(shell);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        let Some(shell) = shell_ref.upgrade() else {
            return glib::Propagation::Proceed;
        };
        // В диалоге настроек буквы нужны полям ввода, а не плееру.
        if shell.window.visible_dialog().is_some() {
            return glib::Propagation::Proceed;
        }
        // В открытом меню клавиши нужны самому меню.
        let in_menu = gtk::prelude::GtkWindowExt::focus(&shell.window)
            .is_some_and(|focus| focus.ancestor(gtk::Popover::static_type()).is_some());
        if in_menu {
            return glib::Propagation::Proceed;
        }
        let key = key.to_lower();
        if modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
            if shell.editing() {
                let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
                let action = match key {
                    Key::z | Key::Cyrillic_ya if shift => Some("redo"),
                    Key::z | Key::Cyrillic_ya => Some("undo"),
                    Key::y | Key::Cyrillic_en => Some("redo"),
                    Key::s | Key::Cyrillic_yeru => Some("edit-save"),
                    _ => None,
                };
                if let Some(action) = action {
                    ActionGroupExt::activate_action(&shell.window, action, None);
                    return glib::Propagation::Stop;
                }
            }
            // Cyrillic_shcha — та же клавиша, что «o», в русской раскладке.
            if matches!(key, Key::o | Key::Cyrillic_shcha) {
                shell.choose_file();
                return glib::Propagation::Stop;
            }
            if matches!(key, Key::comma | Key::Cyrillic_be) {
                shell.show_preferences();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        if modifiers.contains(gdk::ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        if press(&shell, key) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    shell.window.add_controller(keys);
}

/// Обрабатывает клавишу. Буквы перечислены для латинской и русской раскладок.
fn press(shell: &Rc<Shell>, key: Key) -> bool {
    let player = &shell.player;
    let image = shell.images.view();
    if shell.editing() {
        match key {
            Key::Escape if shell.window.is_fullscreen() => {}
            Key::Escape => {
                shell.done_editing();
                return true;
            }
            // Стрелки и пробел нужны ползунку толщины и кнопкам панели.
            Key::Left | Key::Right | Key::Up | Key::Down | Key::space => return false,
            _ => {}
        }
    }
    match (shell.page().as_str(), key) {
        (_, Key::f | Key::Cyrillic_a) => {
            shell.window.set_fullscreened(!shell.window.is_fullscreen());
        }
        (_, Key::Escape) => shell.window.set_fullscreened(false),
        (_, Key::q | Key::Cyrillic_shorti) => shell.window.close(),
        (_, Key::Page_Up) => shell.step(-1),
        (_, Key::Page_Down) => shell.step(1),

        ("video", Key::i | Key::Cyrillic_sha) => shell.toggle_info(),
        ("video", Key::space) => player.toggle_pause(),
        ("video", Key::Left) => player.command(&["seek", "-5"]),
        ("video", Key::Right) => player.command(&["seek", "5"]),
        ("video", Key::Up) => player.command(&["add", "volume", "5"]),
        ("video", Key::Down) => player.command(&["add", "volume", "-5"]),
        ("video", Key::m | Key::Cyrillic_softsign) => player.command(&["cycle", "mute"]),

        ("image", Key::e | Key::Cyrillic_u) => shell.toggle_edit(),
        ("image", Key::Left) => shell.step(-1),
        ("image", Key::Right | Key::space) => shell.step(1),
        ("image", Key::plus | Key::equal | Key::KP_Add) => image.zoom_by(1.25),
        ("image", Key::minus | Key::KP_Subtract) => image.zoom_by(0.8),
        ("image", Key::_0 | Key::KP_0) => image.fit(),
        ("image", Key::_1 | Key::KP_1) => image.actual_size(),
        ("image", Key::r | Key::Cyrillic_ka) => image.rotate(),
        _ => return false,
    }
    true
}

fn mouse(shell: &Rc<Shell>) {
    let motion = gtk::EventControllerMotion::new();
    let last = Cell::new((0.0, 0.0));
    let shell_ref = Rc::downgrade(shell);
    motion.connect_motion(move |_, x, y| {
        // GTK присылает motion и без движения мыши, например при смене виджета.
        if last.replace((x, y)) == (x, y) {
            return;
        }
        if let Some(shell) = shell_ref.upgrade()
            && shell.window.is_fullscreen()
        {
            shell.wake_chrome();
        }
    });
    shell.window.add_controller(motion);

    let click = gtk::GestureClick::new();
    let shell_ref = Rc::downgrade(shell);
    click.connect_pressed(move |_, presses, _, _| {
        if let Some(shell) = shell_ref.upgrade()
            && presses == 2
            && shell.page() != "empty"
            // Две точки подряд в редакторе — не двойной щелчок.
            && !shell.editing()
        {
            shell.window.set_fullscreened(!shell.window.is_fullscreen());
        }
    });
    shell.pages.add_controller(click);
}

fn drop_files(shell: &Rc<Shell>) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let shell_ref = Rc::downgrade(shell);
    target.connect_drop(move |_, value, _, _| {
        let file = value
            .get::<gdk::FileList>()
            .ok()
            .and_then(|list| list.files().into_iter().next());
        match (shell_ref.upgrade(), file) {
            (Some(shell), Some(file)) => {
                shell.open(file);
                true
            }
            _ => false,
        }
    });
    shell.window.add_controller(target);
}
