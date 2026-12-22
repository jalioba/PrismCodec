//! Список дорожек из свойств `track-list/N/...`.

use crate::i18n::{tr, trf};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackType {
    Audio,
    Subtitle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Номер внутри своего типа, его принимают свойства `aid` и `sid`.
    pub id: String,
    pub selected: bool,
    pub label: String,
}

/// Читает дорожки одного типа. `property` отдаёт свойство mpv строкой;
/// благодаря этому разбор проверяется тестами без самого mpv.
pub fn read(wanted: TrackType, property: impl Fn(&str) -> Option<String>) -> Vec<Track> {
    let count = property("track-list/count")
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0);
    let wanted = match wanted {
        TrackType::Audio => "audio",
        TrackType::Subtitle => "sub",
    };

    (0..count)
        .filter_map(|index| {
            let get = |name: &str| property(&format!("track-list/{index}/{name}"));
            if get("type")? != wanted {
                return None;
            }
            let id = get("id")?;
            let mut details: Vec<String> = ["title", "lang", "codec"]
                .into_iter()
                .filter_map(get)
                .filter(|value| !value.is_empty())
                .collect();
            if get("external").as_deref() == Some("yes") {
                details.push(tr("внешняя", "external").to_owned());
            }
            let label = if details.is_empty() {
                trf!("Дорожка {id}", "Track {id}")
            } else {
                format!("{id}: {}", details.join(" · "))
            };
            Some(Track {
                selected: get("selected").as_deref() == Some("yes"),
                id,
                label,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fake(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn keeps_only_wanted_type_and_builds_labels() {
        let property = fake(&[
            ("track-list/count", "3"),
            ("track-list/0/type", "video"),
            ("track-list/0/id", "1"),
            ("track-list/1/type", "audio"),
            ("track-list/1/id", "1"),
            ("track-list/1/lang", "rus"),
            ("track-list/1/codec", "aac"),
            ("track-list/1/selected", "yes"),
            ("track-list/2/type", "sub"),
            ("track-list/2/id", "1"),
            ("track-list/2/external", "yes"),
        ]);
        assert_eq!(
            read(TrackType::Audio, &property),
            [Track {
                id: "1".into(),
                selected: true,
                label: "1: rus · aac".into()
            }]
        );
        assert_eq!(read(TrackType::Subtitle, &property)[0].label, "1: внешняя");
    }

    #[test]
    fn no_file_means_no_tracks() {
        assert!(read(TrackType::Audio, fake(&[])).is_empty());
    }
}
