//! Два языка интерфейса. Оба текста пишутся рядом, поэтому забыть перевод
//! нельзя: без второго аргумента код не соберётся.

use std::sync::atomic::{AtomicBool, Ordering};

/// Пока язык не выбран, интерфейс русский.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Выбирает язык: `setting` — «ru», «en» или «auto», `system` — языки системы
/// в порядке предпочтения.
pub fn init(setting: &str, system: &[impl AsRef<str>]) {
    ENGLISH.store(wants_english(setting, system), Ordering::Relaxed);
}

fn wants_english(setting: &str, system: &[impl AsRef<str>]) -> bool {
    match setting {
        "ru" => false,
        "en" => true,
        _ => !system
            .first()
            .is_some_and(|name| name.as_ref().starts_with("ru")),
    }
}

/// Постоянная строка: `tr("Открыть", "Open")`.
pub fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { ru }
}

/// Строка с подстановками: `trf!("Видео: {codec}", "Video: {codec}")`.
macro_rules! trf {
    ($ru:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $arg)*)
        } else {
            format!($ru $(, $arg)*)
        }
    };
}
pub(crate) use trf;

#[cfg(test)]
mod tests {
    use super::*;

    // Глобальный язык тесты не меняют: они идут параллельно.
    #[test]
    fn explicit_setting_beats_system_locale() {
        assert!(wants_english("en", &["ru_RU.UTF-8"]));
        assert!(!wants_english("ru", &["en_US.UTF-8"]));
    }

    #[test]
    fn auto_is_russian_only_for_russian_locale() {
        assert!(!wants_english("auto", &["ru_RU.UTF-8", "ru", "C"]));
        assert!(wants_english("auto", &["de_DE", "ru"]));
        assert!(wants_english("auto", &["C"]));
    }
}
