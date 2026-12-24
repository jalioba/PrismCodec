//! Рисунок поверх фото: штрихи, отмена и отрисовка.
//!
//! Всё хранится в пикселях самой картинки, поэтому масштаб и поворот на экране
//! не влияют на результат. Экран и сохранение рисует одна функция [`paint`].

use std::sync::Arc;

use gtk::cairo;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Pen,
    Highlighter,
    Arrow,
    Rectangle,
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub tool: Tool,
    /// Красный, зелёный, синий, прозрачность — от 0 до 1.
    pub color: [f64; 4],
    pub width: f64,
    pub points: Vec<(f64, f64)>,
}

impl Stroke {
    /// Щелчок без движения — это точка пером, но не стрелка и не рамка.
    pub fn complete(&self) -> bool {
        matches!(self.tool, Tool::Pen | Tool::Highlighter) || self.points.len() > 1
    }

    /// Добавляет точку. Стрелка и прямоугольник помнят только начало и конец.
    pub fn extend(&mut self, point: (f64, f64)) {
        match self.tool {
            Tool::Pen | Tool::Highlighter => self.points.push(point),
            Tool::Arrow | Tool::Rectangle => {
                self.points.truncate(1);
                self.points.push(point);
            }
        }
    }
}

/// Штрихи и история. `Arc`, чтобы отдать список в поток сохранения без копий.
#[derive(Default)]
pub struct Drawing {
    strokes: Vec<Arc<Stroke>>,
    undo: Vec<Vec<Arc<Stroke>>>,
    redo: Vec<Vec<Arc<Stroke>>>,
    /// Что было в последнем сохранённом файле.
    saved: Vec<Arc<Stroke>>,
    /// Растёт при каждом изменении списка: по нему сбрасывается кэш отрисовки.
    revision: u64,
}

impl Drawing {
    pub fn strokes(&self) -> &[Arc<Stroke>] {
        &self.strokes
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn push(&mut self, stroke: Stroke) {
        self.change(|strokes| strokes.push(Arc::new(stroke)));
    }

    /// Стирает всё; это тоже можно отменить.
    pub fn clear(&mut self) {
        if !self.strokes.is_empty() {
            self.change(Vec::clear);
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Arc<Stroke>>)) {
        self.undo.push(self.strokes.clone());
        self.redo.clear();
        change(&mut self.strokes);
        self.revision += 1;
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.strokes, previous));
            self.revision += 1;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.strokes, next));
            self.revision += 1;
        }
    }

    /// Отличается ли рисунок от сохранённого. Отмена до сохранённого — «нет».
    pub fn changed(&self) -> bool {
        self.strokes.len() != self.saved.len()
            || !self
                .strokes
                .iter()
                .zip(&self.saved)
                .all(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub fn mark_saved(&mut self, saved: Vec<Arc<Stroke>>) {
        self.saved = saved;
    }
}

/// Рисует штрихи в координатах картинки.
pub fn paint(cr: &cairo::Context, strokes: &[Arc<Stroke>]) -> Result<(), cairo::Error> {
    for stroke in strokes {
        paint_one(cr, stroke)?;
    }
    Ok(())
}

pub fn paint_one(cr: &cairo::Context, stroke: &Stroke) -> Result<(), cairo::Error> {
    let Some(&first) = stroke.points.first() else {
        return Ok(());
    };
    let last = stroke.points.last().copied().unwrap_or(first);
    let [red, green, blue, alpha] = stroke.color;
    let (alpha, width) = match stroke.tool {
        Tool::Highlighter => (alpha * 0.4, stroke.width * 4.0),
        _ => (alpha, stroke.width),
    };
    cr.set_source_rgba(red, green, blue, alpha);
    cr.set_line_width(width);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.new_path();
    match stroke.tool {
        Tool::Pen | Tool::Highlighter => curve(cr, &stroke.points),
        Tool::Rectangle => cr.rectangle(first.0, first.1, last.0 - first.0, last.1 - first.1),
        Tool::Arrow => {
            cr.move_to(first.0, first.1);
            cr.line_to(last.0, last.1);
            let angle = (last.1 - first.1).atan2(last.0 - first.0);
            let length = (last.0 - first.0).hypot(last.1 - first.1);
            // Наконечник не длиннее половины короткой стрелки.
            let head = (width * 5.0).min(length / 2.0);
            let wing = |side: f64| {
                let a = angle + side * 0.5;
                (last.0 - head * a.cos(), last.1 - head * a.sin())
            };
            let (left, right) = (wing(1.0), wing(-1.0));
            cr.move_to(left.0, left.1);
            cr.line_to(last.0, last.1);
            cr.line_to(right.0, right.1);
        }
    }
    cr.stroke()
}

/// Сглаженная линия: кривые идут между серединами отрезков, а сами точки
/// мыши служат управляющими.
fn curve(cr: &cairo::Context, points: &[(f64, f64)]) {
    let Some(&start) = points.first() else {
        return;
    };
    cr.move_to(start.0, start.1);
    let mut from = start;
    for pair in points.windows(2).skip(1) {
        let (control, next) = (pair[0], pair[1]);
        let to = ((control.0 + next.0) / 2.0, (control.1 + next.1) / 2.0);
        // Квадратичная кривая в виде кубической, другой в cairo нет.
        let third = |a: f64, b: f64| a + (b - a) * 2.0 / 3.0;
        cr.curve_to(
            third(from.0, control.0),
            third(from.1, control.1),
            third(to.0, control.0),
            third(to.1, control.1),
            to.0,
            to.1,
        );
        from = to;
    }
    // Последний отрезок; при одной точке даёт точку благодаря круглым концам.
    let end = points.last().copied().unwrap_or(start);
    cr.line_to(end.0, end.1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(tool: Tool, points: &[(f64, f64)]) -> Stroke {
        Stroke {
            tool,
            color: [1.0, 0.0, 0.0, 1.0],
            width: 4.0,
            points: points.to_vec(),
        }
    }

    /// Красный и альфа пикселя после рисования на прозрачном листе.
    fn pixel(stroke: Stroke, x: usize, y: usize) -> (u8, u8) {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 40, 40).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            paint_one(&cr, &stroke).unwrap();
        }
        let stride = surface.stride() as usize;
        let data = surface.data().unwrap();
        let at = y * stride + x * 4;
        (data[at + 2], data[at + 3])
    }

    #[test]
    fn single_click_leaves_a_dot() {
        assert_eq!(
            pixel(stroke(Tool::Pen, &[(20.0, 20.0)]), 20, 20),
            (255, 255)
        );
    }

    #[test]
    fn highlighter_is_translucent() {
        let line = stroke(Tool::Highlighter, &[(0.0, 20.0), (40.0, 20.0)]);
        let (_, alpha) = pixel(line, 20, 20);
        assert!((90..=115).contains(&alpha), "{alpha}");
    }

    #[test]
    fn rectangle_is_hollow() {
        let shape = stroke(Tool::Rectangle, &[(5.0, 5.0), (35.0, 35.0)]);
        assert_eq!(pixel(shape.clone(), 20, 20).1, 0);
        assert_eq!(pixel(shape, 5, 20).1, 255);
    }

    #[test]
    fn shapes_keep_only_two_points() {
        let mut arrow = stroke(Tool::Arrow, &[(0.0, 0.0)]);
        arrow.extend((1.0, 1.0));
        arrow.extend((2.0, 2.0));
        assert_eq!(arrow.points, [(0.0, 0.0), (2.0, 2.0)]);
        assert!(arrow.complete());
        assert!(!stroke(Tool::Rectangle, &[(1.0, 1.0)]).complete());
        assert!(stroke(Tool::Pen, &[(1.0, 1.0)]).complete());
    }

    #[test]
    fn undo_redo_and_saved_state() {
        let mut drawing = Drawing::default();
        assert!(!drawing.changed());
        drawing.push(stroke(Tool::Pen, &[(1.0, 1.0)]));
        assert!(drawing.changed());
        drawing.mark_saved(drawing.strokes().to_vec());
        drawing.clear();
        assert!(drawing.changed());
        drawing.undo();
        assert!(!drawing.changed());
        drawing.redo();
        assert!(drawing.strokes().is_empty());
        drawing.undo();
        drawing.undo();
        assert!(drawing.strokes().is_empty());
    }
}
