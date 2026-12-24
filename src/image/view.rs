//! Свой виджет GTK: рисует текстуру с масштабом, сдвигом и поворотом.

use std::cell::{Cell, RefCell};

use gtk::subclass::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk, prelude::*};

use super::drawing::{self, Drawing, Stroke, Tool};
use super::export::Job;
use super::geometry::{self, Placement};
use std::sync::Arc;

const MAX_ZOOM: f64 = 32.0;

/// Что сейчас делает перетаскивание мышью.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Drag {
    #[default]
    Pan,
    Draw,
}

/// Состояние режима редактирования.
pub struct Edit {
    pub drawing: Drawing,
    /// Штрих, который рисуется прямо сейчас.
    pub live: Option<Stroke>,
    /// Поворот на момент входа или последнего сохранения.
    pub saved_quarters: u8,
    /// Готовые штрихи: перерисовывать их на каждое движение мыши долго.
    pub cache: Option<(u64, Placement, (i32, i32), gdk::Texture)>,
}

/// Настройки кисти: живут дольше одного редактирования.
#[derive(Clone, Copy)]
pub struct Brush {
    pub tool: Tool,
    pub color: [f64; 4],
    /// Толщина в пикселях экрана: такой линия выглядит при рисовании.
    pub width: f64,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            tool: Tool::Pen,
            color: [0.88, 0.11, 0.14, 1.0],
            width: 4.0,
        }
    }
}

mod imp {
    use super::*;

    /// Состояние виджета. `Cell`/`RefCell` нужны, потому что все методы
    /// GTK получают `&self`, а не `&mut self`.
    #[derive(Default)]
    pub struct ImageView {
        pub texture: RefCell<Option<gdk::Texture>>,
        /// `None` — «вписать в окно», иначе пикселей экрана на пиксель файла.
        pub zoom: Cell<Option<f64>>,
        pub offset: Cell<(f64, f64)>,
        pub quarters: Cell<u8>,
        pub pointer: Cell<(f64, f64)>,
        pub drag_start: Cell<(f64, f64)>,
        pub drag: Cell<Drag>,
        pub edit: RefCell<Option<Edit>>,
        pub brush: Cell<Brush>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ImageView {
        const NAME: &'static str = "PrismImageView";
        type Type = super::ImageView;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for ImageView {
        fn constructed(&self) {
            self.parent_constructed();
            let view = self.obj();
            view.set_hexpand(true);
            view.set_vexpand(true);
            view.set_overflow(gtk::Overflow::Hidden);
            view.add_controls();
        }
    }

    impl WidgetImpl for ImageView {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let view = self.obj();
            let Some(texture) = self.texture.borrow().clone() else {
                return;
            };
            let scale = view.scale();
            let (width, height) = (
                f64::from(texture.width()) * scale,
                f64::from(texture.height()) * scale,
            );
            let offset = self.offset.get();
            // Сильное увеличение показываем пикселями, без размытия.
            let filter = if self.zoom.get().is_some_and(|zoom| zoom >= 4.0) {
                gsk::ScalingFilter::Nearest
            } else {
                gsk::ScalingFilter::Trilinear
            };

            snapshot.save();
            snapshot.translate(&graphene::Point::new(
                (f64::from(view.width()) / 2.0 + offset.0) as f32,
                (f64::from(view.height()) / 2.0 + offset.1) as f32,
            ));
            snapshot.rotate(f32::from(self.quarters.get()) * 90.0);
            snapshot.append_scaled_texture(
                &texture,
                filter,
                &graphene::Rect::new(
                    (-width / 2.0) as f32,
                    (-height / 2.0) as f32,
                    width as f32,
                    height as f32,
                ),
            );
            snapshot.restore();
            view.snapshot_drawing(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct ImageView(ObjectSubclass<imp::ImageView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ImageView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ImageView {
    /// Новая картинка: сбрасываем масштаб, сдвиг и поворот.
    pub fn show_new(&self, texture: Option<gdk::Texture>) {
        let state = self.imp();
        state.zoom.set(None);
        state.offset.set((0.0, 0.0));
        state.quarters.set(0);
        state.edit.replace(None);
        state.texture.replace(texture);
        self.queue_draw();
    }

    /// Следующий кадр анимации: всё, что настроил пользователь, сохраняется.
    pub fn show_frame(&self, texture: gdk::Texture) {
        self.imp().texture.replace(Some(texture));
        self.queue_draw();
    }

    pub fn fit(&self) {
        self.imp().zoom.set(None);
        self.imp().offset.set((0.0, 0.0));
        self.queue_draw();
    }

    pub fn actual_size(&self) {
        self.imp().zoom.set(Some(1.0));
        self.imp().offset.set((0.0, 0.0));
        self.queue_draw();
    }

    pub fn rotate(&self) {
        let state = self.imp();
        state.quarters.set((state.quarters.get() + 1) % 4);
        state.offset.set((0.0, 0.0));
        self.queue_draw();
    }

    pub fn zoom_by(&self, factor: f64) {
        self.zoom_at(factor, (0.0, 0.0));
    }

    pub fn has_picture(&self) -> bool {
        self.imp().texture.borrow().is_some()
    }

    pub fn editing(&self) -> bool {
        self.imp().edit.borrow().is_some()
    }

    pub fn start_edit(&self) {
        let state = self.imp();
        state.edit.replace(Some(Edit {
            drawing: Drawing::default(),
            live: None,
            saved_quarters: state.quarters.get(),
            cache: None,
        }));
        self.set_cursor_from_name(Some("crosshair"));
        self.queue_draw();
    }

    pub fn end_edit(&self) {
        self.imp().edit.replace(None);
        self.set_cursor(None);
        self.queue_draw();
    }

    /// Есть ли что терять.
    pub fn unsaved(&self) -> bool {
        let state = self.imp();
        state.edit.borrow().as_ref().is_some_and(|edit| {
            edit.drawing.changed() || edit.saved_quarters != state.quarters.get()
        })
    }

    pub fn brush(&self) -> Brush {
        self.imp().brush.get()
    }

    pub fn set_brush(&self, change: impl FnOnce(&mut Brush)) {
        let mut brush = self.brush();
        change(&mut brush);
        self.imp().brush.set(brush);
    }

    pub fn change_drawing(&self, change: impl FnOnce(&mut Drawing)) {
        if let Some(edit) = self.imp().edit.borrow_mut().as_mut() {
            change(&mut edit.drawing);
        }
        self.queue_draw();
    }

    /// Снимок того, что надо сохранить.
    pub fn job(&self) -> Option<Job> {
        let state = self.imp();
        Some(Job {
            texture: state.texture.borrow().clone()?,
            strokes: state.edit.borrow().as_ref()?.drawing.strokes().to_vec(),
            quarters: state.quarters.get(),
        })
    }

    pub fn mark_saved(&self, job: &Job) {
        if let Some(edit) = self.imp().edit.borrow_mut().as_mut() {
            edit.drawing.mark_saved(job.strokes.clone());
            edit.saved_quarters = job.quarters;
        }
    }

    fn placement(&self) -> Option<Placement> {
        let state = self.imp();
        let texture = state.texture.borrow();
        let texture = texture.as_ref()?;
        let offset = state.offset.get();
        Some(Placement {
            center: (
                f64::from(self.width()) / 2.0 + offset.0,
                f64::from(self.height()) / 2.0 + offset.1,
            ),
            scale: self.scale(),
            quarters: state.quarters.get(),
            image: (f64::from(texture.width()), f64::from(texture.height())),
        })
    }

    /// Начало штриха в точке окна. `false` — мимо картинки или не редактируем.
    pub fn pen_down(&self, x: f64, y: f64) -> bool {
        let Some(placement) = self.placement() else {
            return false;
        };
        let brush = self.brush();
        let point = placement.to_image((x, y));
        let mut edit = self.imp().edit.borrow_mut();
        let Some(edit) = edit.as_mut() else {
            return false;
        };
        if !placement.contains(point) {
            return false;
        }
        edit.live = Some(Stroke {
            tool: brush.tool,
            color: brush.color,
            // Иначе на большом фото линия была бы невидимо тонкой.
            width: brush.width / placement.scale,
            points: vec![point],
        });
        self.queue_draw();
        true
    }

    pub fn pen_move(&self, x: f64, y: f64) {
        let Some(placement) = self.placement() else {
            return;
        };
        let point = placement.to_image((x, y));
        if let Some(stroke) = self
            .imp()
            .edit
            .borrow_mut()
            .as_mut()
            .and_then(|edit| edit.live.as_mut())
        {
            stroke.extend(point);
        }
        self.queue_draw();
    }

    pub fn pen_up(&self) {
        if let Some(edit) = self.imp().edit.borrow_mut().as_mut()
            && let Some(stroke) = edit.live.take()
            && stroke.complete()
        {
            edit.drawing.push(stroke);
        }
        self.queue_draw();
    }

    fn snapshot_drawing(&self, snapshot: &gtk::Snapshot) {
        let Some(placement) = self.placement() else {
            return;
        };
        let size = (self.width(), self.height());
        let mut edit = self.imp().edit.borrow_mut();
        let Some(edit) = edit.as_mut() else {
            return;
        };
        let revision = edit.drawing.revision();
        let fresh = edit
            .cache
            .as_ref()
            .is_some_and(|(r, p, s, _)| (*r, *p, *s) == (revision, placement, size));
        if !fresh {
            let pixel = self
                .native()
                .and_then(|native| native.surface())
                .map_or(1.0, |surface| surface.scale());
            edit.cache = raster(size, pixel, placement, edit.drawing.strokes())
                .map(|texture| (revision, placement, size, texture));
        }
        if let Some((.., texture)) = &edit.cache {
            snapshot.append_texture(texture, &widget_rect(size));
        }
        if let Some(stroke) = &edit.live
            && let Some(node) = draw_node(size, placement, |cr| drawing::paint_one(cr, stroke))
        {
            snapshot.append_node(&node);
        }
    }

    /// Пикселей виджета на пиксель файла.
    fn scale(&self) -> f64 {
        let state = self.imp();
        let pixel = self
            .native()
            .and_then(|native| native.surface())
            .map_or(1.0, |surface| surface.scale());
        match state.zoom.get() {
            Some(zoom) => zoom / pixel,
            None => geometry::fit(self.image_size(), self.view_size()),
        }
    }

    fn image_size(&self) -> (f64, f64) {
        let state = self.imp();
        let texture = state.texture.borrow();
        let (width, height) = texture.as_ref().map_or((0.0, 0.0), |texture| {
            (f64::from(texture.width()), f64::from(texture.height()))
        });
        geometry::rotated(width, height, state.quarters.get())
    }

    fn view_size(&self) -> (f64, f64) {
        (f64::from(self.width()), f64::from(self.height()))
    }

    fn set_offset(&self, offset: (f64, f64)) {
        let (width, height) = self.image_size();
        let scale = self.scale();
        self.imp().offset.set(geometry::clamp_offset(
            offset,
            (width * scale, height * scale),
            self.view_size(),
        ));
        self.queue_draw();
    }

    fn zoom_at(&self, factor: f64, cursor: (f64, f64)) {
        let state = self.imp();
        if state.texture.borrow().is_none() {
            return;
        }
        let old = self.scale();
        let pixel = self
            .native()
            .and_then(|native| native.surface())
            .map_or(1.0, |surface| surface.scale());
        let smallest = geometry::fit(self.image_size(), self.view_size()).min(1.0 / pixel);
        let new = (old * factor).clamp(smallest, MAX_ZOOM);
        state.zoom.set(Some(new * pixel));
        self.set_offset(geometry::zoom_offset(state.offset.get(), cursor, new / old));
    }

    fn add_controls(&self) {
        // Колбэки получают виджет аргументом, поэтому цикла ссылок нет.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(|controller, x, y| {
            if let Some(view) = controller.widget().and_downcast::<ImageView>() {
                view.imp().pointer.set((x, y));
            }
        });
        self.add_controller(motion);

        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.connect_scroll(|controller, _, dy| {
            if let Some(view) = controller.widget().and_downcast::<ImageView>() {
                let (x, y) = view.imp().pointer.get();
                let (width, height) = view.view_size();
                let smooth = controller.unit() == gdk::ScrollUnit::Surface;
                let factor = geometry::scroll_factor(dy, smooth);
                view.zoom_at(factor, (x - width / 2.0, y - height / 2.0));
            }
            glib::Propagation::Stop
        });
        self.add_controller(scroll);

        let drag = gtk::GestureDrag::new();
        // Все кнопки: в редакторе средняя двигает картинку.
        drag.set_button(0);
        drag.connect_drag_begin(|gesture, x, y| {
            let Some(view) = gesture.widget().and_downcast::<ImageView>() else {
                return;
            };
            let button = gesture.current_button();
            let ctrl = gesture
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK);
            let state = view.imp();
            state.drag_start.set(state.offset.get());
            // Ctrl — чтобы двигать картинку и с тачпада.
            if view.editing() && button == gdk::BUTTON_PRIMARY && !ctrl {
                state.drag.set(Drag::Draw);
                view.pen_down(x, y);
            } else {
                state.drag.set(Drag::Pan);
            }
        });
        drag.connect_drag_update(|gesture, dx, dy| {
            let Some(view) = gesture.widget().and_downcast::<ImageView>() else {
                return;
            };
            match view.imp().drag.get() {
                Drag::Draw => {
                    if let Some((x, y)) = gesture.start_point() {
                        view.pen_move(x + dx, y + dy);
                    }
                }
                Drag::Pan => {
                    let start = view.imp().drag_start.get();
                    view.set_offset((start.0 + dx, start.1 + dy));
                }
            }
        });
        drag.connect_drag_end(|gesture, _, _| {
            if let Some(view) = gesture.widget().and_downcast::<ImageView>() {
                view.pen_up();
            }
        });
        // Прерванный жест (например, открылся диалог) тоже завершает штрих.
        drag.connect_cancel(|gesture, _| {
            if let Some(view) = gesture.widget().and_downcast::<ImageView>() {
                view.pen_up();
            }
        });
        self.add_controller(drag);
    }
}

fn widget_rect(size: (i32, i32)) -> graphene::Rect {
    graphene::Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32)
}

/// Переводит cairo в координаты картинки и обрезает по её краям.
fn place(cr: &cairo::Context, placement: Placement) {
    cr.translate(placement.center.0, placement.center.1);
    cr.rotate(f64::from(placement.quarters) * std::f64::consts::FRAC_PI_2);
    cr.scale(placement.scale, placement.scale);
    cr.translate(-placement.image.0 / 2.0, -placement.image.1 / 2.0);
    cr.rectangle(0.0, 0.0, placement.image.0, placement.image.1);
    cr.clip();
}

/// Готовые штрихи растровой картинкой: узел cairo GTK перерисовывал бы на
/// каждом кадре, а текстуру загружает в видеокарту один раз.
fn raster(
    size: (i32, i32),
    pixel: f64,
    placement: Placement,
    strokes: &[Arc<Stroke>],
) -> Option<gdk::Texture> {
    if strokes.is_empty() {
        return None;
    }
    let width = (f64::from(size.0) * pixel).ceil() as i32;
    let height = (f64::from(size.1) * pixel).ceil() as i32;
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        cr.scale(pixel, pixel);
        place(&cr, placement);
        if let Err(error) = drawing::paint(&cr, strokes) {
            eprintln!("PrismCodec: рисунок: {error}");
        }
    }
    let stride = surface.stride() as usize;
    let bytes = glib::Bytes::from_owned(surface.data().ok()?.to_vec());
    Some(
        gdk::MemoryTexture::new(
            width,
            height,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            stride,
        )
        .upcast(),
    )
}

/// Штрих под рукой меняется каждый кадр, ему кэш ни к чему.
fn draw_node(
    size: (i32, i32),
    placement: Placement,
    draw: impl FnOnce(&cairo::Context) -> Result<(), cairo::Error>,
) -> Option<gsk::RenderNode> {
    let snapshot = gtk::Snapshot::new();
    let cr = snapshot.append_cairo(&widget_rect(size));
    place(&cr, placement);
    if let Err(error) = draw(&cr) {
        eprintln!("PrismCodec: рисунок: {error}");
    }
    drop(cr);
    snapshot.to_node()
}
