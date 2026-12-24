//! Нижняя панель: управление видео (с меню дорожек) или фото.

use crate::i18n::tr;
use adw::prelude::*;
use gtk::glib;

use crate::image::ImageView;
use crate::image::drawing::Tool;
use crate::player::Player;
use crate::player::tracks::TrackType;
use crate::settings::CODEPAGES;

pub struct Controls {
    pub bar: gtk::Stack,
    /// Панель редактора фото: на время сохранения выключается.
    pub edit: gtk::Box,
    /// Список файлов папки; содержимое задаёт окно.
    pub files: gtk::MenuButton,
    play: gtk::Button,
    position: gtk::Label,
    duration: gtk::Label,
    seek: gtk::Scale,
    volume: gtk::Scale,
    audio: gtk::MenuButton,
    subtitles: gtk::MenuButton,
}

/// `м:сс`, а для длинных файлов `ч:мм:сс`.
fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Кнопка, запускающая действие окна (`win.<action>`).
fn action_button(icon: &str, action: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_action_name(Some(action));
    button.set_tooltip_text(Some(tooltip));
    button
}

/// Инструменты, цвет, толщина и кнопки редактора.
fn editor_row(view: &ImageView) -> gtk::Box {
    let panel = row();
    panel.set_halign(gtk::Align::Center);
    let brush = view.brush();

    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tools.add_css_class("linked");
    let mut group: Option<gtk::ToggleButton> = None;
    for (tool, label) in [
        (Tool::Pen, tr("Перо", "Pen")),
        (Tool::Highlighter, tr("Маркер", "Marker")),
        (Tool::Arrow, tr("Стрелка", "Arrow")),
        (Tool::Rectangle, tr("Рамка", "Box")),
    ] {
        let button = gtk::ToggleButton::with_label(label);
        button.set_group(group.as_ref());
        button.set_active(tool == brush.tool);
        let view = view.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                view.set_brush(|brush| brush.tool = tool);
            }
        });
        tools.append(&button);
        group.get_or_insert(button);
    }
    panel.append(&tools);

    let color = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    color.set_tooltip_text(Some(tr("Цвет", "Color")));
    let [red, green, blue, alpha] = brush.color.map(|channel| channel as f32);
    color.set_rgba(&gtk::gdk::RGBA::new(red, green, blue, alpha));
    color.connect_rgba_notify({
        let view = view.clone();
        move |button| {
            let c = button.rgba();
            view.set_brush(|brush| {
                brush.color = [c.red(), c.green(), c.blue(), c.alpha()].map(f64::from);
            });
        }
    });
    panel.append(&color);

    let width = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 40.0, 1.0);
    width.set_value(brush.width);
    width.set_size_request(120, -1);
    width.set_tooltip_text(Some(tr("Толщина", "Width")));
    width.connect_value_changed({
        let view = view.clone();
        move |scale| view.set_brush(|brush| brush.width = scale.value())
    });
    panel.append(&width);

    for (icon, action, tooltip) in [
        (
            "edit-undo-symbolic",
            "win.undo",
            tr("Отменить (Ctrl+Z)", "Undo (Ctrl+Z)"),
        ),
        (
            "edit-redo-symbolic",
            "win.redo",
            tr("Вернуть (Ctrl+Y)", "Redo (Ctrl+Y)"),
        ),
        (
            "edit-clear-all-symbolic",
            "win.edit-clear",
            tr("Стереть всё", "Clear all"),
        ),
        (
            "object-rotate-right-symbolic",
            "win.rotate",
            tr("Повернуть (r)", "Rotate (r)"),
        ),
        (
            "document-save-as-symbolic",
            "win.edit-save",
            tr("Сохранить как (Ctrl+S)", "Save as (Ctrl+S)"),
        ),
        (
            "object-select-symbolic",
            "win.edit",
            tr("Готово (Esc)", "Done (Esc)"),
        ),
    ] {
        panel.append(&action_button(icon, action, tooltip));
    }
    panel
}

fn row() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.add_css_class("toolbar");
    row
}

impl Controls {
    pub fn new(player: &Player, view: &ImageView) -> Self {
        let play = action_button(
            "media-playback-start-symbolic",
            "win.play",
            tr("Пауза (пробел)", "Pause (Space)"),
        );
        let position = gtk::Label::new(Some("0:00"));
        let duration = gtk::Label::new(Some("0:00"));
        position.add_css_class("numeric");
        duration.add_css_class("numeric");

        let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
        seek.set_hexpand(true);
        // change-value приходит только от действий пользователя, а не от set_value.
        seek.connect_change_value({
            let player = player.clone();
            move |_, _, value| {
                // Отрицательное «absolute» mpv отсчитывает от конца файла.
                player.command(&["seek", &value.max(0.0).to_string(), "absolute"]);
                glib::Propagation::Proceed
            }
        });

        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 130.0, 5.0);
        volume.set_size_request(110, -1);
        volume.set_tooltip_text(Some(tr(
            "Громкость (↑/↓, m — без звука)",
            "Volume (↑/↓, m to mute)",
        )));
        volume.connect_change_value({
            let player = player.clone();
            move |_, _, value| {
                player.command(&["set", "volume", &value.clamp(0.0, 130.0).to_string()]);
                glib::Propagation::Proceed
            }
        });

        let files = gtk::MenuButton::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text(tr("Файлы в папке", "Files in the folder"))
            .direction(gtk::ArrowType::Up)
            .build();
        let audio = track_button(player, TrackType::Audio);
        let subtitles = track_button(player, TrackType::Subtitle);

        let video = row();
        for widget in [
            action_button(
                "media-skip-backward-symbolic",
                "win.previous",
                tr("Предыдущий файл", "Previous file"),
            )
            .upcast::<gtk::Widget>(),
            play.clone().upcast(),
            action_button(
                "media-skip-forward-symbolic",
                "win.next",
                tr("Следующий файл", "Next file"),
            )
            .upcast(),
            position.clone().upcast(),
            seek.clone().upcast(),
            duration.clone().upcast(),
            files.clone().upcast(),
            audio.clone().upcast(),
            subtitles.clone().upcast(),
            volume.clone().upcast(),
            action_button(
                "view-fullscreen-symbolic",
                "win.fullscreen",
                tr("Полный экран (f)", "Fullscreen (f)"),
            )
            .upcast(),
        ] {
            video.append(&widget);
        }

        let image = row();
        image.set_halign(gtk::Align::Center);
        let edit = editor_row(view);
        for (icon, action, tooltip) in [
            (
                "go-previous-symbolic",
                "win.previous",
                tr("Предыдущее (←)", "Previous (←)"),
            ),
            (
                "go-next-symbolic",
                "win.next",
                tr("Следующее (→)", "Next (→)"),
            ),
            (
                "zoom-out-symbolic",
                "win.zoom-out",
                tr("Меньше (−)", "Zoom out (−)"),
            ),
            (
                "zoom-fit-best-symbolic",
                "win.zoom-fit",
                tr("Вписать (0)", "Fit (0)"),
            ),
            ("zoom-original-symbolic", "win.zoom-actual", "100 % (1)"),
            (
                "zoom-in-symbolic",
                "win.zoom-in",
                tr("Больше (+)", "Zoom in (+)"),
            ),
            (
                "object-rotate-right-symbolic",
                "win.rotate",
                tr("Повернуть (r)", "Rotate (r)"),
            ),
            (
                "document-edit-symbolic",
                "win.edit",
                tr("Рисовать (e)", "Draw (e)"),
            ),
            (
                "view-fullscreen-symbolic",
                "win.fullscreen",
                tr("Полный экран (f)", "Fullscreen (f)"),
            ),
        ] {
            image.append(&action_button(icon, action, tooltip));
        }

        let bar = gtk::Stack::new();
        bar.add_named(&video, Some("video"));
        bar.add_named(&image, Some("image"));

        bar.add_named(&edit, Some("edit"));

        Self {
            bar,
            edit,
            files,
            play,
            position,
            duration,
            seek,
            volume,
            audio,
            subtitles,
        }
    }

    pub fn set_time(&self, seconds: f64) {
        self.position.set_label(&format_time(seconds));
        self.seek.set_value(seconds);
    }

    pub fn set_duration(&self, seconds: f64) {
        self.duration.set_label(&format_time(seconds));
        self.seek.set_range(0.0, seconds.max(1.0));
    }

    pub fn set_paused(&self, paused: bool) {
        self.play.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
    }

    pub fn set_volume(&self, volume: f64) {
        self.volume.set_value(volume);
    }

    /// Открыто ли меню дорожек: тогда панель в полном экране не прячем.
    pub fn menu_open(&self) -> bool {
        [&self.audio, &self.subtitles, &self.files]
            .iter()
            .any(|button| button.popover().is_some_and(|popover| popover.is_visible()))
    }
}

/// Кнопка с меню дорожек. Меню строится заново при каждом открытии,
/// поэтому всегда показывает дорожки текущего файла.
fn track_button(player: &Player, kind: TrackType) -> gtk::MenuButton {
    let (icon, tooltip) = match kind {
        TrackType::Audio => (
            "audio-x-generic-symbolic",
            tr("Аудиодорожка", "Audio track"),
        ),
        TrackType::Subtitle => ("media-view-subtitles-symbolic", tr("Субтитры", "Subtitles")),
    };
    let button = gtk::MenuButton::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .direction(gtk::ArrowType::Up)
        .build();
    let player = player.clone();
    button.set_create_popup_func(move |button| {
        button.set_popover(Some(&track_popover(&player, kind)));
    });
    button
}

fn track_popover(player: &Player, kind: TrackType) -> gtk::Popover {
    let property = match kind {
        TrackType::Audio => "aid",
        TrackType::Subtitle => "sid",
    };
    let list = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let tracks = player.tracks(kind);
    let mut items = vec![(
        tr("Выключить", "Off").to_owned(),
        "no".to_owned(),
        !tracks.iter().any(|track| track.selected),
    )];
    items.extend(
        tracks
            .into_iter()
            .map(|track| (track.label, track.id, track.selected)),
    );
    radio_list(&list, items, {
        let player = player.clone();
        move |id| player.command(&["set", property, id])
    });

    if kind == TrackType::Subtitle {
        let add = gtk::Button::with_label(tr("Добавить файл субтитров…", "Add Subtitle File…"));
        add.set_action_name(Some("win.add-subtitles"));
        list.append(&add);

        list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let heading = gtk::Label::new(Some(tr(
            "Кодировка внешних субтитров",
            "External subtitle encoding",
        )));
        heading.add_css_class("heading");
        list.append(&heading);

        let current = player.property("sub-codepage");
        let items = CODEPAGES
            .iter()
            .map(|&(ru, en, value)| {
                let active = current.as_deref() == Some(value);
                (tr(ru, en).to_owned(), value.to_owned(), active)
            })
            .collect();
        radio_list(&list, items, {
            let player = player.clone();
            move |codepage| {
                player.command(&["set", "sub-codepage", codepage]);
                player.command(&["sub-reload"]);
            }
        });
    }

    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .propagate_natural_width(true)
        .max_content_height(480)
        .build();
    gtk::Popover::builder().child(&scroll).build()
}

/// Группа переключателей: подпись, значение, выбран ли.
fn radio_list(
    parent: &gtk::Box,
    items: Vec<(String, String, bool)>,
    select: impl Fn(&str) + Clone + 'static,
) {
    let mut group: Option<gtk::CheckButton> = None;
    for (label, value, active) in items {
        // Название дорожки берётся из файла и может быть сколь угодно длинным.
        let text = gtk::Label::builder()
            .label(&label)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(48)
            .xalign(0.0)
            .build();
        let check = gtk::CheckButton::new();
        check.set_child(Some(&text));
        check.set_group(group.as_ref());
        // Отмечаем до подключения сигнала, чтобы не слать лишнюю команду.
        check.set_active(active);
        let select = select.clone();
        check.connect_toggled(move |check| {
            if check.is_active() {
                select(&value);
            }
        });
        parent.append(&check);
        group.get_or_insert(check);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_format() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3600.0 + 62.0), "1:01:02");
        assert_eq!(format_time(-1.0), "0:00");
    }
}
