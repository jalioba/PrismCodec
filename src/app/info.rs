//! Панель информации о файле поверх видео.

use std::cell::RefCell;
use std::collections::HashMap;

use adw::prelude::*;

/// Собирает текст панели из свойств mpv. Отсутствующие строки пропускаются.
fn format(values: &HashMap<String, String>) -> String {
    let get = |name: &str| {
        values
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    };
    let number = |name: &str| get(name).and_then(|v| v.parse::<f64>().ok());
    let mut lines = Vec::new();
    if let Some(format) = get("file-format") {
        lines.push(format!("Контейнер: {format}"));
    }
    if let Some(codec) = get("video-codec") {
        lines.push(format!("Видео: {codec}"));
    }
    let mut picture = Vec::new();
    if let (Some(w), Some(h)) = (get("video-params/w"), get("video-params/h")) {
        picture.push(format!("{w}×{h}"));
    }
    if let Some(fps) = number("container-fps") {
        picture.push(format!("{:.3} кадр/с", fps));
    }
    if let Some(bitrate) = number("video-bitrate") {
        picture.push(format!("{:.1} Мбит/с", bitrate / 1e6));
    }
    if !picture.is_empty() {
        lines.push(picture.join(", "));
    }
    if get("video-codec").is_some() {
        let hwdec = get("hwdec-current").filter(|v| *v != "no");
        lines.push(format!(
            "Аппаратное декодирование: {}",
            hwdec.unwrap_or("нет")
        ));
        lines.push(format!(
            "Пропущено кадров: {} (декодер: {})",
            get("frame-drop-count").unwrap_or("0"),
            get("decoder-frame-drop-count").unwrap_or("0")
        ));
    }
    if let Some(codec) = get("audio-codec-name") {
        let mut sound = vec![format!("Звук: {codec}")];
        if let Some(channels) = get("audio-params/channel-count") {
            sound.push(format!("каналов: {channels}"));
        }
        if let Some(rate) = number("audio-params/samplerate") {
            sound.push(format!("{} кГц", rate / 1000.0));
        }
        if let Some(bitrate) = number("audio-bitrate") {
            sound.push(format!("{:.0} кбит/с", bitrate / 1e3));
        }
        lines.push(sound.join(", "));
    }
    lines.join("\n")
}

pub struct InfoPanel {
    pub label: gtk::Label,
    values: RefCell<HashMap<String, String>>,
}

impl InfoPanel {
    pub fn new() -> Self {
        let label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_top(12)
            .margin_start(12)
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            // Щелчки и двойные щелчки проходят к видео под панелью.
            .can_target(false)
            .build();
        label.add_css_class("osd");
        label.add_css_class("info-panel");
        Self {
            label,
            values: RefCell::default(),
        }
    }

    pub fn set(&self, name: String, value: String) {
        self.values.borrow_mut().insert(name, value);
        self.label.set_label(&format(&self.values.borrow()));
    }

    pub fn clear(&self) {
        self.values.borrow_mut().clear();
        self.label.set_label("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_values_and_skips_missing() {
        let values: HashMap<String, String> = [
            ("video-codec", "hevc"),
            ("video-params/w", "3840"),
            ("video-params/h", "2160"),
            ("video-bitrate", "15500000"),
            ("hwdec-current", "vaapi"),
            ("audio-codec-name", ""),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let text = format(&values);
        assert!(text.contains("3840×2160, 15.5 Мбит/с"));
        assert!(text.contains("декодирование: vaapi"));
        assert!(!text.contains("Звук"));
    }
}
