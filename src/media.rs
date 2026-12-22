//! Определение типа файла по расширению.

use std::path::Path;

/// Что открывать: плеером, просмотрщиком или как субтитры к текущему видео.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Image,
    Subtitle,
}

const IMAGES: &[&str] = &[
    "apng", "avif", "bmp", "cur", "dds", "exr", "gif", "hdr", "heic", "heif", "hif", "ico", "j2k",
    "jfif", "jp2", "jpe", "jpeg", "jpg", "jxl", "pbm", "pgm", "png", "pnm", "ppm", "qoi", "svg",
    "svgz", "tga", "tif", "tiff", "webp", "xbm", "xpm",
];
/// Форматы, которых не знает glycin: расширение и имя декодера ImageMagick.
/// EPS и PDF сюда намеренно не входят: для них запускался бы Ghostscript.
const RAW: &[(&str, &str)] = &[
    ("3fr", "3FR"),
    ("arw", "ARW"),
    ("cr2", "CR2"),
    ("cr3", "CR3"),
    ("crw", "CRW"),
    ("dcr", "DCR"),
    ("dng", "DNG"),
    ("erf", "ERF"),
    ("fff", "FFF"),
    ("iiq", "IIQ"),
    ("k25", "K25"),
    ("kdc", "KDC"),
    ("mdc", "MDC"),
    ("mef", "MEF"),
    ("mos", "MOS"),
    ("mrw", "MRW"),
    ("nef", "NEF"),
    ("nrw", "NRW"),
    ("orf", "ORF"),
    ("pef", "PEF"),
    ("raf", "RAF"),
    ("raw", "RAW"),
    ("rmf", "RMF"),
    ("rw2", "RW2"),
    ("rwl", "RWL"),
    ("sr2", "SR2"),
    ("srf", "SRF"),
    ("srw", "SRW"),
    ("sti", "STI"),
    ("x3f", "X3F"),
];
const OTHER: &[(&str, &str)] = &[
    ("dib", "DIB"),
    ("dpx", "DPX"),
    ("fits", "FITS"),
    ("pam", "PAM"),
    ("pcx", "PCX"),
    ("psb", "PSB"),
    ("psd", "PSD"),
    ("ras", "SUN"),
    ("sgi", "SGI"),
    ("xcf", "XCF"),
];

/// Как декодировать файл вне glycin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct External {
    pub coder: &'static str,
    pub raw: bool,
}

/// `None`, если файл открывает glycin. RAW нужно отсеять до него: такой файл
/// похож на TIFF, и glycin «успешно» показал бы крошечное превью.
pub fn external(path: &Path) -> Option<External> {
    let ext = extension(path)?;
    let find = |list: &[(&str, &'static str)]| {
        list.iter()
            .find(|(known, _)| *known == ext)
            .map(|&(_, coder)| coder)
    };
    if let Some(coder) = find(RAW) {
        return Some(External { coder, raw: true });
    }
    find(OTHER).map(|coder| External { coder, raw: false })
}

const SUBTITLES: &[&str] = &["ass", "srt", "ssa", "sub", "sup", "vtt"];
/// Только для листания папки: незнакомый файл всё равно отдаём mpv.
const VIDEOS: &[&str] = &[
    "3gp", "avi", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "mts", "ogm", "ogv",
    "ts", "vob", "webm", "wmv", "aac", "flac", "m4a", "mka", "mp3", "ogg", "opus", "wav",
];

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// Тип открываемого файла. Всё незнакомое считаем видео: mpv умеет больше,
/// чем перечислено в списке, и сам сообщит об ошибке.
pub fn kind_of(path: &Path) -> Kind {
    if external(path).is_some() {
        return Kind::Image;
    }
    match extension(path) {
        Some(ext) if IMAGES.contains(&ext.as_str()) => Kind::Image,
        Some(ext) if SUBTITLES.contains(&ext.as_str()) => Kind::Subtitle,
        _ => Kind::Video,
    }
}

/// Показывать ли файл при переходе «предыдущий/следующий» внутри этого типа.
pub fn belongs(path: &Path, kind: Kind) -> bool {
    let list = match kind {
        Kind::Image => IMAGES,
        Kind::Video => VIDEOS,
        Kind::Subtitle => SUBTITLES,
    };
    extension(path).is_some_and(|ext| list.contains(&ext.as_str()))
        || (kind == Kind::Image && external(path).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str) -> Kind {
        kind_of(Path::new(name))
    }

    #[test]
    fn detects_by_extension_ignoring_case() {
        assert_eq!(kind("a.JPG"), Kind::Image);
        assert_eq!(kind("a.gif"), Kind::Image);
        assert_eq!(kind("a.Srt"), Kind::Subtitle);
        assert_eq!(kind("a.mkv"), Kind::Video);
    }

    #[test]
    fn raw_and_psd_bypass_glycin() {
        let dng = External {
            coder: "DNG",
            raw: true,
        };
        assert_eq!(external(Path::new("a.DNG")), Some(dng));
        assert_eq!(external(Path::new("a.psd")).map(|f| f.raw), Some(false));
        assert_eq!(external(Path::new("a.tif")), None);
        assert_eq!(external(Path::new("a.pdf")), None);
        assert_eq!(kind("a.nef"), Kind::Image);
        assert!(belongs(Path::new("a.cr2"), Kind::Image));
    }

    #[test]
    fn unknown_goes_to_mpv() {
        assert_eq!(kind("noext"), Kind::Video);
        assert_eq!(kind("a.xyz"), Kind::Video);
    }

    #[test]
    fn folder_navigation_skips_unrelated_files() {
        assert!(belongs(Path::new("a.mp4"), Kind::Video));
        assert!(!belongs(Path::new("a.txt"), Kind::Video));
        assert!(!belongs(Path::new("a.mp4"), Kind::Image));
    }
}
