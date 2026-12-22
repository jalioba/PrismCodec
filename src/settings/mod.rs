//! Настройки из окна: модель, перевод в опции mpv и чтение/запись файлов.
//!
//! Здесь нет GTK-виджетов и самого mpv, поэтому всё проверяется тестами.

use crate::i18n::tr;
use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

mod store;

pub use store::{Store, settings_path};

/// «Подпись по-русски, по-английски, значение».
pub type Choices = &'static [(&'static str, &'static str, &'static str)];

/// Названия языков не переводятся: свой язык должен быть виден из любого.
pub const LANGUAGES: Choices = &[
    ("Как в системе", "Same as system", "auto"),
    ("Русский", "Русский", "ru"),
    ("English", "English", "en"),
];

pub const HWDEC: Choices = &[
    ("Автоматически", "Automatic", "auto-safe"),
    ("VA-API", "VA-API", "vaapi"),
    ("VA-API с копированием", "VA-API (copy-back)", "vaapi-copy"),
    ("Выключено (процессор)", "Off (CPU)", "no"),
];
pub const DEINTERLACE: Choices = &[
    ("Выключен", "Off", "no"),
    ("Включён", "On", "yes"),
    ("Авто", "Auto", "auto"),
];
pub const SCALERS: Choices = &[
    ("Lanczos", "Lanczos", "lanczos"),
    ("Билинейный (быстрый)", "Bilinear (fast)", "bilinear"),
    ("Spline36", "Spline36", "spline36"),
    ("Mitchell", "Mitchell", "mitchell"),
    (
        "EWA Lanczos (резкий, тяжёлый)",
        "EWA Lanczos (sharp, heavy)",
        "ewa_lanczossharp",
    ),
];
pub const DOWNSCALERS: Choices = &[
    ("Hermite", "Hermite", "hermite"),
    ("Билинейный (быстрый)", "Bilinear (fast)", "bilinear"),
    ("Mitchell", "Mitchell", "mitchell"),
    ("Lanczos", "Lanczos", "lanczos"),
];
pub const TONE_MAPPING: Choices = &[
    ("Авто", "Auto", "auto"),
    ("BT.2390", "BT.2390", "bt.2390"),
    ("Mobius", "Mobius", "mobius"),
    ("Hable", "Hable", "hable"),
    ("Reinhard", "Reinhard", "reinhard"),
    ("Linear", "Linear", "linear"),
    ("Обрезка", "Clip", "clip"),
];
pub const ASPECT: Choices = &[
    ("Как в файле", "From file", "-2"),
    ("16:9", "16:9", "16:9"),
    ("4:3", "4:3", "4:3"),
    ("2.35:1", "2.35:1", "2.35:1"),
];
pub const CHANNELS: Choices = &[
    ("Автоматически", "Automatic", "auto-safe"),
    ("Стерео", "Stereo", "stereo"),
    ("5.1", "5.1", "5.1"),
    ("7.1", "7.1", "7.1"),
];
pub const ASS_OVERRIDE: Choices = &[
    ("Только масштаб", "Scale only", "scale"),
    ("Не менять", "Keep", "no"),
    ("Заменить своим", "Replace with mine", "force"),
];
pub const CODEPAGES: Choices = &[
    ("Авто", "Auto", "auto"),
    ("Windows-1251", "Windows-1251", "cp1251"),
    ("KOI8-R", "KOI8-R", "koi8-r"),
    ("UTF-8", "UTF-8", "utf-8"),
];

/// Частоты полос эквалайзера, Гц.
pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// Форматы, которые отдаются ресиверу без декодирования.
const SPDIF: &str = "ac3,eac3,dts,dts-hd,truehd";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Язык интерфейса: «auto», «ru» или «en». В mpv не передаётся.
    pub language: String,

    pub hwdec: String,
    pub threads: u32,
    pub deinterlace: String,

    pub scale: String,
    pub cscale: String,
    pub dscale: String,
    pub deband: bool,
    pub tone_mapping: String,
    pub aspect: String,
    pub panscan: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,

    pub audio_device: String,
    pub channels: String,
    pub passthrough: bool,
    pub normalize: bool,
    pub equalizer: [f64; 10],
    pub audio_languages: String,

    pub sub_font: String,
    pub sub_size: f64,
    pub sub_color: String,
    pub sub_position: f64,
    pub sub_ass_override: String,
    pub sub_languages: String,
    pub sub_codepage: String,

    pub remember_position: bool,
    pub play_next: bool,
}

/// Значения по умолчанию совпадают с поведением приложения без настроек.
impl Default for Settings {
    fn default() -> Self {
        let text = str::to_owned;
        Self {
            language: text("auto"),
            hwdec: text("auto-safe"),
            threads: 0,
            deinterlace: text("no"),
            scale: text("lanczos"),
            cscale: text("lanczos"),
            dscale: text("hermite"),
            deband: false,
            tone_mapping: text("auto"),
            aspect: text("-2"),
            panscan: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            audio_device: text("auto"),
            channels: text("auto-safe"),
            passthrough: false,
            normalize: false,
            equalizer: [0.0; 10],
            audio_languages: String::new(),
            sub_font: text("sans-serif"),
            sub_size: 38.0,
            sub_color: text("#FFFFFF"),
            sub_position: 100.0,
            sub_ass_override: text("scale"),
            sub_languages: String::new(),
            sub_codepage: text("auto"),
            remember_position: true,
            play_next: false,
        }
    }
}

impl Settings {
    /// Файл могли править руками: возвращаем значения в допустимые пределы.
    fn sanitize(&mut self) {
        let default = Self::default();
        let choice = |value: &mut String, choices: Choices, fallback: &str| {
            if !choices.iter().any(|(_, _, known)| known == value) {
                *value = fallback.to_owned();
            }
        };
        choice(&mut self.language, LANGUAGES, "auto");
        choice(&mut self.hwdec, HWDEC, &default.hwdec);
        choice(&mut self.deinterlace, DEINTERLACE, &default.deinterlace);
        choice(&mut self.scale, SCALERS, &default.scale);
        choice(&mut self.cscale, SCALERS, &default.cscale);
        choice(&mut self.dscale, DOWNSCALERS, &default.dscale);
        choice(&mut self.tone_mapping, TONE_MAPPING, &default.tone_mapping);
        choice(&mut self.aspect, ASPECT, &default.aspect);
        choice(&mut self.channels, CHANNELS, &default.channels);
        choice(&mut self.sub_ass_override, ASS_OVERRIDE, "scale");
        choice(&mut self.sub_codepage, CODEPAGES, "auto");

        // NaN не проходит ни одно сравнение, поэтому проверяем отдельно.
        let clamp = |value: &mut f64, low: f64, high: f64, fallback: f64| {
            *value = if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            };
        };
        self.threads = self.threads.min(64);
        clamp(&mut self.panscan, 0.0, 1.0, 0.0);
        for value in [
            &mut self.brightness,
            &mut self.contrast,
            &mut self.saturation,
            &mut self.gamma,
        ] {
            clamp(value, -100.0, 100.0, 0.0);
        }
        for band in &mut self.equalizer {
            clamp(band, -12.0, 12.0, 0.0);
        }
        clamp(&mut self.sub_size, 10.0, 120.0, default.sub_size);
        clamp(&mut self.sub_position, 0.0, 150.0, default.sub_position);
    }

    /// Строка фильтров `af`: эквалайзер и нормализация. С passthrough звук не
    /// декодируется, поэтому фильтры к нему неприменимы.
    fn audio_filters(&self) -> String {
        if self.passthrough {
            return String::new();
        }
        let mut filters: Vec<String> = BANDS
            .iter()
            .zip(self.equalizer)
            .filter(|(_, gain)| *gain != 0.0)
            .map(|(hz, gain)| format!("equalizer=f={hz}:width_type=o:w=1:g={gain}"))
            .collect();
        if self.normalize {
            filters.push("dynaudnorm".to_owned());
        }
        if filters.is_empty() {
            String::new()
        } else {
            format!("lavfi=[{}]", filters.join(","))
        }
    }

    /// Всё в виде опций mpv: этим пользуются и запуск, и изменения на ходу.
    pub fn options(&self) -> Vec<(&'static str, String)> {
        let yes_no = |flag: bool| if flag { "yes" } else { "no" }.to_owned();
        let spdif = if self.passthrough { SPDIF } else { "" };
        vec![
            ("hwdec", self.hwdec.clone()),
            ("vd-lavc-threads", self.threads.to_string()),
            ("deinterlace", self.deinterlace.clone()),
            ("scale", self.scale.clone()),
            ("cscale", self.cscale.clone()),
            ("dscale", self.dscale.clone()),
            ("deband", yes_no(self.deband)),
            ("tone-mapping", self.tone_mapping.clone()),
            ("video-aspect-override", self.aspect.clone()),
            ("panscan", self.panscan.to_string()),
            ("brightness", self.brightness.to_string()),
            ("contrast", self.contrast.to_string()),
            ("saturation", self.saturation.to_string()),
            ("gamma", self.gamma.to_string()),
            ("audio-device", self.audio_device.clone()),
            ("audio-channels", self.channels.clone()),
            ("audio-spdif", spdif.to_owned()),
            ("af", self.audio_filters()),
            ("alang", languages(&self.audio_languages)),
            ("sub-font", self.sub_font.clone()),
            ("sub-font-size", self.sub_size.to_string()),
            ("sub-color", self.sub_color.clone()),
            ("sub-pos", self.sub_position.to_string()),
            ("sub-ass-override", self.sub_ass_override.clone()),
            ("slang", languages(&self.sub_languages)),
            ("sub-codepage", self.sub_codepage.clone()),
        ]
    }
}

/// mpv не убирает пробелы сам, и « eng» не совпал бы с дорожкой.
fn languages(list: &str) -> String {
    let parts: Vec<&str> = list.split(',').map(str::trim).collect();
    parts.join(",")
}

/// Цвет mpv `#AARRGGBB` в виде `#RRGGBBAA`, который понимает GTK.
pub fn css_color(mpv: &str) -> String {
    match mpv.strip_prefix('#') {
        Some(hex) if hex.len() == 8 && hex.is_ascii() => format!("#{}{}", &hex[2..], &hex[..2]),
        _ => mpv.to_owned(),
    }
}

/// Опции, заданные в `mpv.conf`: окно настроек их не трогает.
pub fn conf_keys(text: &str) -> HashSet<String> {
    // Сами собой применяются строки до первой секции и из `[default]`.
    let mut active = true;
    text.lines()
        .map(str::trim)
        .filter(move |line| {
            if let Some(section) = line.strip_prefix('[') {
                active = section.starts_with("default]");
                return false;
            }
            active && !line.is_empty() && !line.starts_with('#')
        })
        .map(|line| {
            let key = line.split(['=', '#']).next().unwrap_or_default().trim();
            let key = key.trim_start_matches("--");
            let key = key.strip_prefix("no-").unwrap_or(key);
            // `af-add` и подобные меняют список `af`.
            ["-add", "-append", "-pre", "-set", "-remove", "-clr"]
                .iter()
                .find_map(|suffix| key.strip_suffix(suffix))
                .unwrap_or(key)
                .to_owned()
        })
        .collect()
}

/// Опции, которые нужно отправить mpv после изменения настроек.
pub fn changed(
    old: &Settings,
    new: &Settings,
    overridden: &HashSet<String>,
) -> Vec<(&'static str, String)> {
    old.options()
        .into_iter()
        .zip(new.options())
        .filter(|(old, new)| old.1 != new.1 && !overridden.contains(new.0))
        .map(|(_, new)| new)
        .collect()
}

/// Только язык и без побочных действий: нужен до запуска GTK.
pub fn saved_language(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    match toml::from_str::<Settings>(&text) {
        Ok(mut settings) => {
            settings.sanitize();
            settings.language
        }
        Err(_) => "auto".to_owned(),
    }
}

/// Читает настройки. Испорченный файл откладывается в `.bak`, а не теряется.
/// Второе значение — предупреждение для пользователя.
pub fn load(path: &Path) -> (Settings, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Settings::default(), None);
        }
        Err(error) => Err(error.to_string()),
    };
    let parsed = text.and_then(|text| toml::from_str(&text).map_err(|error| error.to_string()));
    match parsed.map(|settings: Settings| settings) {
        Ok(mut settings) => {
            settings.sanitize();
            (settings, None)
        }
        Err(error) => {
            eprintln!("PrismCodec: {}: {error}", path.display());
            let _ = std::fs::rename(path, path.with_extension("toml.bak"));
            (
                Settings::default(),
                Some(
                    tr(
                        "Файл настроек повреждён, копия в settings.toml.bak",
                        "The settings file is corrupt, a copy is in settings.toml.bak",
                    )
                    .to_owned(),
                ),
            )
        }
    }
}

/// Пишет файл целиком или не пишет совсем: через временный и переименование.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    // Иначе переименование заменило бы ссылку (dotfiles) обычным файлом.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(temporary, path)
}

pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    let text = toml::to_string(settings).map_err(std::io::Error::other)?;
    write(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(settings: &Settings, name: &str) -> String {
        let found = settings.options().into_iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value).unwrap_or_default()
    }

    #[test]
    fn filters_combine_and_passthrough_disables_them() {
        let mut settings = Settings::default();
        assert_eq!(value(&settings, "af"), "");
        settings.equalizer[0] = 3.0;
        settings.normalize = true;
        assert_eq!(
            value(&settings, "af"),
            "lavfi=[equalizer=f=31:width_type=o:w=1:g=3,dynaudnorm]"
        );
        settings.passthrough = true;
        assert_eq!(value(&settings, "af"), "");
        assert_eq!(value(&settings, "audio-spdif"), SPDIF);
    }

    #[test]
    fn hand_edited_values_are_sanitized() {
        let mut settings: Settings = toml::from_str(
            "hwdec = 'magic'\nbrightness = 900.0\nsub_size = nan\nequalizer = [99.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]",
        )
        .unwrap();
        settings.sanitize();
        assert_eq!(settings.hwdec, "auto-safe");
        assert_eq!(settings.brightness, 100.0);
        assert_eq!(settings.sub_size, 38.0);
        assert_eq!(settings.equalizer[0], 12.0);
    }

    #[test]
    fn defaults_pass_their_own_check() {
        let mut settings = Settings::default();
        settings.sanitize();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn mpv_colors_are_reordered_for_gtk() {
        assert_eq!(css_color("#80FF0000"), "#FF000080");
        assert_eq!(css_color("#FFFFFF"), "#FFFFFF");
        let settings = Settings {
            audio_languages: " rus, eng ".to_owned(),
            ..Settings::default()
        };
        assert_eq!(value(&settings, "alang"), "rus,eng");
    }

    #[test]
    fn writing_keeps_symlinks() {
        let folder = std::env::temp_dir().join(format!("prismcodec-link-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (real, link) = (folder.join("real.conf"), folder.join("mpv.conf"));
        std::fs::write(&real, "a").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, "b").unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read_to_string(real).unwrap(), "b");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn mpv_conf_keys() {
        let keys = conf_keys(
            "# comment\nvo=gpu-next\n --deband\nno-hr-seek\naf-add=x\nscale = ewa_lanczos # why\n[cinema]\ngamma=1\n[default]\nsub-pos=90",
        );
        let mut keys: Vec<_> = keys.into_iter().collect();
        keys.sort();
        assert_eq!(keys, ["af", "deband", "hr-seek", "scale", "sub-pos", "vo"]);
    }

    #[test]
    fn only_changed_and_not_overridden_options_are_sent() {
        let old = Settings::default();
        let new = Settings {
            deband: true,
            brightness: 5.0,
            ..Settings::default()
        };
        let overridden = HashSet::from(["deband".to_owned()]);
        assert_eq!(
            changed(&old, &new, &overridden),
            [("brightness", "5".to_owned())]
        );
    }

    #[test]
    fn corrupt_file_is_kept_and_defaults_used() {
        let folder = std::env::temp_dir().join(format!("prismcodec-test-{}", std::process::id()));
        let path = folder.join("settings.toml");
        write(&path, "not = = toml").unwrap();
        let (settings, warning) = load(&path);
        assert_eq!(settings, Settings::default());
        assert!(warning.is_some());
        assert!(path.with_extension("toml.bak").exists());

        let saved = Settings {
            play_next: true,
            ..Settings::default()
        };
        save(&path, &saved).unwrap();
        assert_eq!(load(&path).0, saved);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
