//! Окно настроек: страницы поверх модели из `crate::settings`.

use crate::i18n::{tr, trf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::player::Player;
use crate::settings::{self, BANDS, Choices, Settings, Store};

/// Что нужно каждой строке: где хранить и кому отправлять изменения.
#[derive(Clone)]
struct Ctx {
    store: Rc<Store>,
    player: Player,
}

impl Ctx {
    fn change(&self, change: impl FnOnce(&mut Settings)) {
        for (name, value) in self.store.update(change) {
            self.player.set_option(name, &value);
        }
    }

    /// Опция, заданная в `mpv.conf`, из окна не меняется.
    fn lock(&self, row: &impl IsA<adw::PreferencesRow>, option: &str) {
        if self.store.overridden.contains(option) {
            let row = row.upcast_ref::<adw::PreferencesRow>();
            row.set_sensitive(false);
            row.set_title(&trf!(
                "{} (задано в mpv.conf)",
                "{} (set in mpv.conf)",
                row.title()
            ));
        }
    }

    fn choice(
        &self,
        title: &str,
        option: &str,
        choices: &[(String, String)],
        current: &str,
        set: fn(&mut Settings, String),
    ) -> adw::ComboRow {
        let labels: Vec<&str> = choices.iter().map(|(label, _)| label.as_str()).collect();
        let row = adw::ComboRow::builder()
            .title(title)
            .use_markup(false)
            .model(&gtk::StringList::new(&labels))
            .build();
        // Значение выставляем до подключения сигнала, чтобы ничего не менять.
        let selected = choices.iter().position(|(_, value)| value == current);
        row.set_selected(selected.and_then(|i| i.try_into().ok()).unwrap_or(0));
        let ctx = self.clone();
        let values: Vec<String> = choices.iter().map(|(_, value)| value.clone()).collect();
        row.connect_selected_notify(move |row| {
            if let Some(value) = values.get(row.selected() as usize) {
                ctx.change(|s| set(s, value.clone()));
            }
        });
        self.lock(&row, option);
        row
    }

    fn switch(
        &self,
        title: &str,
        option: &str,
        active: bool,
        set: fn(&mut Settings, bool),
    ) -> adw::SwitchRow {
        let row = adw::SwitchRow::builder()
            .title(title)
            .active(active)
            .build();
        let ctx = self.clone();
        row.connect_active_notify(move |row| ctx.change(|s| set(s, row.is_active())));
        self.lock(&row, option);
        row
    }

    fn number(
        &self,
        title: &str,
        option: &str,
        (low, high, step): (f64, f64, f64),
        current: f64,
        set: impl Fn(&mut Settings, f64) + 'static,
    ) -> adw::SpinRow {
        let row = adw::SpinRow::with_range(low, high, step);
        row.set_title(title);
        row.set_digits(if step < 1.0 { 2 } else { 0 });
        row.set_value(current);
        let ctx = self.clone();
        row.connect_value_notify(move |row| ctx.change(|s| set(s, row.value())));
        self.lock(&row, option);
        row
    }

    fn text(
        &self,
        title: &str,
        option: &str,
        current: &str,
        set: fn(&mut Settings, String),
    ) -> adw::EntryRow {
        let row = adw::EntryRow::builder()
            .title(title)
            .text(current)
            .show_apply_button(true)
            .build();
        let ctx = self.clone();
        row.connect_apply(move |row| ctx.change(|s| set(s, row.text().trim().to_owned())));
        self.lock(&row, option);
        row
    }

    /// Задержка относится только к текущему файлу, поэтому не сохраняется.
    /// Без открытого видео значение разошлось бы на все следующие файлы.
    fn delay(&self, title: &str, option: &'static str, has_video: bool) -> adw::SpinRow {
        let row = adw::SpinRow::with_range(-60.0, 60.0, 0.1);
        row.set_title(title);
        row.set_subtitle(tr("Только для текущего файла", "Current file only"));
        row.set_digits(1);
        let current = self.player.property(option).and_then(|v| v.parse().ok());
        row.set_value(current.unwrap_or(0.0));
        row.set_sensitive(has_video);
        self.lock(&row, option);
        let player = self.player.clone();
        row.connect_value_notify(move |row| {
            player.set_option(option, &format!("{:.1}", row.value()));
        });
        row
    }
}

fn owned(choices: Choices) -> Vec<(String, String)> {
    choices
        .iter()
        .map(|&(ru, en, value)| (tr(ru, en).to_owned(), value.to_owned()))
        .collect()
}

fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    for row in rows {
        group.add(*row);
    }
    group
}

fn page(title: &str, icon: &str, groups: &[adw::PreferencesGroup]) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .name(title)
        .title(title)
        .icon_name(icon)
        .build();
    for group in groups {
        page.add(group);
    }
    page
}

fn general(ctx: &Ctx, s: &Settings) -> adw::PreferencesPage {
    let language = ctx.choice(
        "Язык / Language",
        "",
        &owned(settings::LANGUAGES),
        &s.language,
        |s, v| s.language = v,
    );
    language.set_subtitle(tr("Применится после перезапуска", "Applies after restart"));
    let remember = adw::SwitchRow::builder()
        .title(tr("Продолжать с места остановки", "Resume playback"))
        .active(s.remember_position)
        .build();
    remember.connect_active_notify({
        let ctx = ctx.clone();
        move |row| {
            ctx.change(|s| s.remember_position = row.is_active());
            ctx.player.set_remember_position(row.is_active());
        }
    });
    ctx.lock(&remember, "resume-playback");
    let next = ctx.switch(
        tr(
            "Включать следующий файл по окончании",
            "Play the next file when one ends",
        ),
        "",
        s.play_next,
        |s, v| s.play_next = v,
    );
    page(
        tr("Общие", "General"),
        "preferences-system-symbolic",
        &[
            group(tr("Интерфейс", "Interface"), &[language.upcast_ref()]),
            group(
                tr("Воспроизведение", "Playback"),
                &[remember.upcast_ref(), next.upcast_ref()],
            ),
        ],
    )
}

fn decoding(ctx: &Ctx, s: &Settings) -> adw::PreferencesPage {
    let hwdec = ctx.choice(
        tr("Аппаратное декодирование", "Hardware decoding"),
        "hwdec",
        &owned(settings::HWDEC),
        &s.hwdec,
        |s, v| s.hwdec = v,
    );
    let threads = ctx.number(
        tr("Потоки процессора (0 — авто)", "CPU threads (0 for auto)"),
        "vd-lavc-threads",
        (0.0, 64.0, 1.0),
        f64::from(s.threads),
        |s, v| s.threads = v as u32,
    );
    threads.set_subtitle(tr(
        "Действует со следующего файла",
        "Applies from the next file",
    ));
    let deinterlace = ctx.choice(
        tr("Деинтерлейс", "Deinterlace"),
        "deinterlace",
        &owned(settings::DEINTERLACE),
        &s.deinterlace,
        |s, v| s.deinterlace = v,
    );
    page(
        tr("Декодирование", "Decoding"),
        "application-x-firmware-symbolic",
        &[group(
            tr("Декодер", "Decoder"),
            &[
                hwdec.upcast_ref(),
                threads.upcast_ref(),
                deinterlace.upcast_ref(),
            ],
        )],
    )
}

fn video(ctx: &Ctx, s: &Settings) -> adw::PreferencesPage {
    let scale = ctx.choice(
        tr("Увеличение", "Upscaling"),
        "scale",
        &owned(settings::SCALERS),
        &s.scale,
        |s, v| s.scale = v,
    );
    let cscale = ctx.choice(
        tr("Увеличение цветности", "Chroma upscaling"),
        "cscale",
        &owned(settings::SCALERS),
        &s.cscale,
        |s, v| s.cscale = v,
    );
    let dscale = ctx.choice(
        tr("Уменьшение", "Downscaling"),
        "dscale",
        &owned(settings::DOWNSCALERS),
        &s.dscale,
        |s, v| s.dscale = v,
    );
    let deband = ctx.switch(
        tr(
            "Убирать полосы на градиентах (deband)",
            "Remove banding in gradients (deband)",
        ),
        "deband",
        s.deband,
        |s, v| s.deband = v,
    );
    // Замер на 4K60: один deband теряет кадры, масштабаторы по отдельности нет.
    deband.set_subtitle(tr("На 4K60 пропускает кадры", "Drops frames at 4K60"));
    let tone = ctx.choice(
        tr("Тонмаппинг HDR", "HDR tone mapping"),
        "tone-mapping",
        &owned(settings::TONE_MAPPING),
        &s.tone_mapping,
        |s, v| s.tone_mapping = v,
    );
    let aspect = ctx.choice(
        tr("Соотношение сторон", "Aspect ratio"),
        "video-aspect-override",
        &owned(settings::ASPECT),
        &s.aspect,
        |s, v| s.aspect = v,
    );
    let panscan = ctx.number(
        tr("Обрезать чёрные полосы", "Crop black bars"),
        "panscan",
        (0.0, 1.0, 0.05),
        s.panscan,
        |s, v| s.panscan = v,
    );
    let range = (-100.0, 100.0, 1.0);
    let brightness = ctx.number(
        tr("Яркость", "Brightness"),
        "brightness",
        range,
        s.brightness,
        |s, v| s.brightness = v,
    );
    let contrast = ctx.number(
        tr("Контраст", "Contrast"),
        "contrast",
        range,
        s.contrast,
        |s, v| s.contrast = v,
    );
    let saturation = ctx.number(
        tr("Насыщенность", "Saturation"),
        "saturation",
        range,
        s.saturation,
        |s, v| s.saturation = v,
    );
    let gamma = ctx.number(
        tr("Гамма", "Gamma"),
        "gamma",
        range,
        s.gamma,
        |s, v| s.gamma = v,
    );
    page(
        tr("Видео", "Video"),
        "video-display-symbolic",
        &[
            group(
                tr("Масштабирование", "Scaling"),
                &[
                    scale.upcast_ref(),
                    cscale.upcast_ref(),
                    dscale.upcast_ref(),
                    deband.upcast_ref(),
                ],
            ),
            group(
                tr("Кадр", "Frame"),
                &[tone.upcast_ref(), aspect.upcast_ref(), panscan.upcast_ref()],
            ),
            group(
                tr("Изображение", "Picture"),
                &[
                    brightness.upcast_ref(),
                    contrast.upcast_ref(),
                    saturation.upcast_ref(),
                    gamma.upcast_ref(),
                ],
            ),
        ],
    )
}

fn audio(ctx: &Ctx, s: &Settings, has_video: bool) -> adw::PreferencesPage {
    let mut devices: Vec<(String, String)> = ctx
        .player
        .audio_devices()
        .into_iter()
        .map(|(name, description)| (description, name))
        .collect();
    if devices.is_empty() {
        devices.push((String::new(), "auto".to_owned()));
    }
    // Подпись «auto» даёт сам mpv, и она всегда английская.
    for (label, name) in &mut devices {
        if name == "auto" {
            *label = tr("Автоматически", "Automatic").to_owned();
        }
    }
    let device = ctx.choice(
        tr("Устройство вывода", "Output device"),
        "audio-device",
        &devices,
        &s.audio_device,
        |s, v| s.audio_device = v,
    );
    let channels = ctx.choice(
        tr("Каналы", "Channels"),
        "audio-channels",
        &owned(settings::CHANNELS),
        &s.channels,
        |s, v| s.channels = v,
    );
    let passthrough = ctx.switch(
        tr(
            "Passthrough на ресивер (AC3, DTS, TrueHD)",
            "Passthrough to a receiver (AC3, DTS, TrueHD)",
        ),
        "audio-spdif",
        s.passthrough,
        |s, v| s.passthrough = v,
    );
    let normalize = ctx.switch(
        tr("Выравнивать громкость", "Normalize volume"),
        "af",
        s.normalize,
        |s, v| s.normalize = v,
    );

    let equalizer = adw::ExpanderRow::builder()
        .title(tr("Эквалайзер, дБ", "Equalizer, dB"))
        .build();
    let mut bands = Vec::new();
    for (index, hz) in BANDS.into_iter().enumerate() {
        let title = if hz < 1000 {
            trf!("{hz} Гц", "{hz} Hz")
        } else {
            trf!("{} кГц", "{} kHz", hz / 1000)
        };
        let row = ctx.number(
            &title,
            "",
            (-12.0, 12.0, 1.0),
            s.equalizer[index],
            move |s, v| s.equalizer[index] = v,
        );
        equalizer.add_row(&row);
        bands.push(row);
    }
    let reset = gtk::Button::with_label(tr("Сбросить", "Reset"));
    reset.set_valign(gtk::Align::Center);
    reset.connect_clicked(move |_| {
        for band in &bands {
            band.set_value(0.0);
        }
    });
    equalizer.add_suffix(&reset);
    ctx.lock(&equalizer, "af");

    // С passthrough звук не декодируется: фильтры не действуют.
    for widget in [
        normalize.upcast_ref::<gtk::Widget>(),
        equalizer.upcast_ref(),
    ] {
        if !ctx.store.overridden.contains("af") {
            passthrough
                .bind_property("active", widget, "sensitive")
                .invert_boolean()
                .sync_create()
                .build();
        }
    }

    let languages = ctx.text(
        tr(
            "Предпочитаемые языки (rus,eng)",
            "Preferred languages (rus,eng)",
        ),
        "alang",
        &s.audio_languages,
        |s, v| s.audio_languages = v,
    );
    let delay = ctx.delay(
        tr("Задержка звука, с", "Audio delay, s"),
        "audio-delay",
        has_video,
    );
    page(
        tr("Звук", "Audio"),
        "audio-speakers-symbolic",
        &[
            group(
                tr("Вывод", "Output"),
                &[
                    device.upcast_ref(),
                    channels.upcast_ref(),
                    passthrough.upcast_ref(),
                ],
            ),
            group(
                tr("Обработка", "Processing"),
                &[normalize.upcast_ref(), equalizer.upcast_ref()],
            ),
            group(
                tr("Дорожки", "Tracks"),
                &[languages.upcast_ref(), delay.upcast_ref()],
            ),
        ],
    )
}

fn color_row(ctx: &Ctx, current: &str) -> adw::ActionRow {
    let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    button.set_valign(gtk::Align::Center);
    if let Ok(color) = gdk::RGBA::parse(settings::css_color(current)) {
        button.set_rgba(&color);
    }
    button.connect_rgba_notify({
        let ctx = ctx.clone();
        move |button| {
            let color = button.rgba();
            let byte = |channel: f32| (channel * 255.0).round() as u8;
            // Порядок mpv: #AARRGGBB.
            let value = format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                byte(color.alpha()),
                byte(color.red()),
                byte(color.green()),
                byte(color.blue())
            );
            ctx.change(|s| s.sub_color = value);
        }
    });
    let row = adw::ActionRow::builder().title(tr("Цвет", "Color")).build();
    row.add_suffix(&button);
    ctx.lock(&row, "sub-color");
    row
}

fn subtitles(ctx: &Ctx, s: &Settings, has_video: bool) -> adw::PreferencesPage {
    let font = ctx.text(tr("Шрифт", "Font"), "sub-font", &s.sub_font, |s, v| {
        s.sub_font = v
    });
    let size = ctx.number(
        tr("Размер", "Size"),
        "sub-font-size",
        (10.0, 120.0, 1.0),
        s.sub_size,
        |s, v| s.sub_size = v,
    );
    let color = color_row(ctx, &s.sub_color);
    let position = ctx.number(
        tr(
            "Положение по вертикали (100 — внизу)",
            "Vertical position (100 is bottom)",
        ),
        "sub-pos",
        (0.0, 150.0, 1.0),
        s.sub_position,
        |s, v| s.sub_position = v,
    );
    let ass = ctx.choice(
        tr("Оформление ASS-субтитров", "ASS subtitle styling"),
        "sub-ass-override",
        &owned(settings::ASS_OVERRIDE),
        &s.sub_ass_override,
        |s, v| s.sub_ass_override = v,
    );
    let languages = ctx.text(
        tr(
            "Предпочитаемые языки (rus,eng)",
            "Preferred languages (rus,eng)",
        ),
        "slang",
        &s.sub_languages,
        |s, v| s.sub_languages = v,
    );
    let codepage = ctx.choice(
        tr("Кодировка внешних субтитров", "External subtitle encoding"),
        "sub-codepage",
        &owned(settings::CODEPAGES),
        &s.sub_codepage,
        |s, v| s.sub_codepage = v,
    );
    let delay = ctx.delay(
        tr("Задержка субтитров, с", "Subtitle delay, s"),
        "sub-delay",
        has_video,
    );
    let style = group(
        tr("Оформление", "Style"),
        &[
            font.upcast_ref(),
            size.upcast_ref(),
            color.upcast_ref(),
            position.upcast_ref(),
            ass.upcast_ref(),
        ],
    );
    style.set_description(Some(tr(
        "У ASS-субтитров своё оформление: шрифт и цвет меняются только с «Заменить своим».",
        "ASS subtitles have their own style: font and color change only with “Replace with mine”.",
    )));
    page(
        tr("Субтитры", "Subtitles"),
        "media-view-subtitles-symbolic",
        &[
            style,
            group(
                tr("Дорожки", "Tracks"),
                &[
                    languages.upcast_ref(),
                    codepage.upcast_ref(),
                    delay.upcast_ref(),
                ],
            ),
        ],
    )
}

/// Страница редактора `mpv.conf`. Возвращает и функцию сохранения: она нужна
/// ещё и при закрытии окна, чтобы правки не пропали молча.
fn expert(ctx: &Ctx, dialog: &adw::PreferencesDialog) -> (adw::PreferencesPage, Rc<dyn Fn()>) {
    // Пустой редактор значит только «файла нет»: иначе сохранение затёрло бы его.
    let (text, broken) = match std::fs::read_to_string(&ctx.store.conf_path) {
        Ok(text) => (text, None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (String::new(), None),
        Err(error) => (String::new(), Some(error.to_string())),
    };
    let view = gtk::TextView::builder()
        .monospace(true)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(8)
        .right_margin(8)
        .build();
    let buffer = view.buffer();
    buffer.set_text(&text);
    buffer.set_modified(false);

    let scroll = gtk::ScrolledWindow::builder()
        .child(&view)
        .min_content_height(320)
        .build();
    scroll.add_css_class("card");

    let save: Rc<dyn Fn()> = Rc::new({
        let store = ctx.store.clone();
        let dialog = dialog.downgrade();
        let buffer = buffer.clone();
        move || {
            if !buffer.is_modified() {
                return;
            }
            let (start, end) = buffer.bounds();
            let message = match settings::write(&store.conf_path, &buffer.text(&start, &end, false))
            {
                Ok(()) => {
                    buffer.set_modified(false);
                    tr(
                        "mpv.conf сохранён, применится после перезапуска",
                        "mpv.conf saved, applies after restart",
                    )
                    .to_owned()
                }
                Err(error) => {
                    // Диалог может уже закрываться, и тост никто не увидит.
                    eprintln!("PrismCodec: не удалось сохранить mpv.conf: {error}");
                    trf!(
                        "Не удалось сохранить mpv.conf: {error}",
                        "Could not save mpv.conf: {error}"
                    )
                }
            };
            if let Some(dialog) = dialog.upgrade() {
                dialog.add_toast(adw::Toast::new(&glib::markup_escape_text(&message)));
            }
        }
    });

    let button = gtk::Button::with_label(tr("Сохранить", "Save"));
    button.set_halign(gtk::Align::End);
    button.set_margin_top(8);
    button.add_css_class("suggested-action");
    button.connect_clicked({
        let save = save.clone();
        move |_| save()
    });

    if let Some(error) = &broken {
        view.set_editable(false);
        button.set_sensitive(false);
        buffer.set_text(&trf!(
            "Файл не открыт, изменить его здесь нельзя: {error}",
            "The file could not be read and cannot be edited here: {error}"
        ));
        buffer.set_modified(false);
    }

    let group = adw::PreferencesGroup::builder()
        .title("mpv.conf")
        .description(tr(
            "Любые опции mpv, по одной в строке. Они сильнее настроек из этого окна \
             и применяются после перезапуска.",
            "Any mpv options, one per line. They override the settings in this window \
             and apply after restart.",
        ))
        .build();
    group.add(&scroll);
    group.add(&button);
    (
        page(
            tr("Эксперт", "Expert"),
            "utilities-terminal-symbolic",
            &[group],
        ),
        save,
    )
}

pub fn dialog(store: &Rc<Store>, player: &Player, has_video: bool) -> adw::PreferencesDialog {
    let ctx = Ctx {
        store: store.clone(),
        player: player.clone(),
    };
    let settings = store.get();
    let dialog = adw::PreferencesDialog::builder()
        .title(tr("Настройки", "Settings"))
        .search_enabled(true)
        .content_width(720)
        .content_height(640)
        .build();
    for page in [
        general(&ctx, &settings),
        decoding(&ctx, &settings),
        video(&ctx, &settings),
        audio(&ctx, &settings, has_video),
        subtitles(&ctx, &settings, has_video),
    ] {
        dialog.add(&page);
    }
    let (page, save) = expert(&ctx, &dialog);
    dialog.add(&page);
    dialog.connect_closed(move |_| {
        save();
        ctx.store.flush();
    });
    dialog
}
