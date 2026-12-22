//! Расчёты масштаба и смещения картинки. Никакого GTK, поэтому с тестами.

/// Размер картинки с учётом поворота на `quarters` четвертей круга.
pub fn rotated(width: f64, height: f64, quarters: u8) -> (f64, f64) {
    if quarters % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    }
}

/// Масштаб «вписать в окно». Маленькие картинки не растягиваем.
pub fn fit(image: (f64, f64), view: (f64, f64)) -> f64 {
    if image.0 <= 0.0 || image.1 <= 0.0 {
        return 1.0;
    }
    (view.0 / image.0).min(view.1 / image.1).min(1.0)
}

/// Во сколько раз менять масштаб на одно событие прокрутки. Колесо мыши
/// присылает щелчки, а тачпад (`smooth`) — пиксели, их в разы больше.
pub fn scroll_factor(dy: f64, smooth: bool) -> f64 {
    let step = if smooth { 0.005 } else { 1.15_f64.ln() };
    (-dy * step).exp().clamp(0.5, 2.0)
}

/// Новое смещение при увеличении в `factor` раз так, чтобы точка под курсором
/// осталась на месте. `cursor` и смещение отсчитываются от центра окна.
pub fn zoom_offset(offset: (f64, f64), cursor: (f64, f64), factor: f64) -> (f64, f64) {
    (
        cursor.0 - (cursor.0 - offset.0) * factor,
        cursor.1 - (cursor.1 - offset.1) * factor,
    )
}

/// Не даём утащить картинку за край: двигать можно только то, что не влезло.
pub fn clamp_offset(offset: (f64, f64), shown: (f64, f64), view: (f64, f64)) -> (f64, f64) {
    let clamp = |value: f64, shown: f64, view: f64| {
        let limit = ((shown - view) / 2.0).max(0.0);
        value.clamp(-limit, limit)
    };
    (
        clamp(offset.0, shown.0, view.0),
        clamp(offset.1, shown.1, view.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_shrinks_but_never_enlarges() {
        assert_eq!(fit((2000.0, 1000.0), (1000.0, 1000.0)), 0.5);
        assert_eq!(fit((10.0, 10.0), (1000.0, 1000.0)), 1.0);
    }

    #[test]
    fn quarter_turn_swaps_sides() {
        assert_eq!(rotated(4.0, 3.0, 1), (3.0, 4.0));
        assert_eq!(rotated(4.0, 3.0, 2), (4.0, 3.0));
    }

    #[test]
    fn touchpad_pixels_do_not_explode_zoom() {
        assert!((scroll_factor(-1.0, false) - 1.15).abs() < 1e-9);
        assert!(scroll_factor(-30.0, true) < 1.2);
        assert_eq!(scroll_factor(-10_000.0, true), 2.0);
    }

    #[test]
    fn point_under_cursor_stays_put() {
        assert_eq!(zoom_offset((0.0, 0.0), (100.0, 50.0), 2.0), (-100.0, -50.0));
    }

    #[test]
    fn offset_is_limited_to_hidden_part() {
        let view = (100.0, 100.0);
        assert_eq!(
            clamp_offset((500.0, 5.0), (300.0, 50.0), view),
            (100.0, 0.0)
        );
    }
}
