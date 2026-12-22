//! Соседние файлы в папке: «предыдущий» и «следующий».

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::media::{self, Kind};

/// Сравнение «как человек»: `2.jpg` раньше `10.jpg`, регистр не важен.
fn natural(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    loop {
        let (Some(&x), Some(&y)) = (left.peek(), right.peek()) else {
            return left
                .peek()
                .is_some()
                .cmp(&right.peek().is_some())
                .then_with(|| a.cmp(b));
        };
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let take = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                let mut digits = String::new();
                while let Some(c) = chars.next_if(char::is_ascii_digit) {
                    digits.push(c);
                }
                digits
            };
            let (x, y) = (take(&mut left), take(&mut right));
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            // Числа любой длины: сначала по количеству цифр, потом по значению.
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            left.next();
            right.next();
            x.to_lowercase().cmp(y.to_lowercase())
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

fn sort(files: &mut [PathBuf]) {
    files.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
}

/// Сосед файла `current` в отсортированном списке, по кругу.
fn neighbor(mut files: Vec<PathBuf>, current: &Path, delta: isize) -> Option<PathBuf> {
    sort(&mut files);
    let index = files.iter().position(|file| file == current)?;
    let length = isize::try_from(files.len()).ok()?;
    let next = (isize::try_from(index).ok()? + delta).rem_euclid(length);
    files
        .into_iter()
        .nth(usize::try_from(next).ok()?)
        .filter(|file| file != current)
}

/// Файлы того же типа в папке `current`, по порядку.
pub fn siblings(current: &Path, kind: Kind) -> Vec<PathBuf> {
    let Some(entries) = current.parent().and_then(|folder| folder.read_dir().ok()) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        // Сам текущий файл оставляем, даже если его расширения нет в списке.
        .filter(|path| path == current || (media::belongs(path, kind) && path.is_file()))
        .collect();
    sort(&mut files);
    files
}

/// Следующий (`delta = 1`) или предыдущий (`-1`) файл, по кругу.
pub fn step(current: &Path, kind: Kind, delta: isize) -> Option<PathBuf> {
    neighbor(siblings(current, kind), current, delta)
}

/// Следующий файл без перехода в начало: для автопродолжения.
pub fn following(current: &Path, kind: Kind) -> Option<PathBuf> {
    after(siblings(current, kind), current)
}

fn after(files: Vec<PathBuf>, current: &Path) -> Option<PathBuf> {
    files.into_iter().skip_while(|file| file != current).nth(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn numbers_sort_by_value() {
        let mut files = paths(&["b10.png", "B2.png", "a.png", "b2a.png"]);
        sort(&mut files);
        assert_eq!(files, paths(&["a.png", "B2.png", "b2a.png", "b10.png"]));
    }

    #[test]
    fn autoplay_stops_at_the_last_file() {
        let files = paths(&["1", "2"]);
        assert_eq!(after(files.clone(), Path::new("1")), Some("2".into()));
        assert_eq!(after(files, Path::new("2")), None);
    }

    #[test]
    fn neighbor_wraps_both_ways() {
        let files = paths(&["1", "2", "3"]);
        let next = |current: &str, delta| neighbor(files.clone(), Path::new(current), delta);
        assert_eq!(next("3", 1), Some("1".into()));
        assert_eq!(next("1", -1), Some("3".into()));
        assert_eq!(next("нет", 1), None);
        assert_eq!(neighbor(paths(&["1"]), Path::new("1"), 1), None);
    }
}
