//! Свой виджет GTK: рисует текстуру с масштабом, сдвигом и поворотом.

use std::cell::{Cell, RefCell};

use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use super::geometry;

const MAX_ZOOM: f64 = 32.0;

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
        drag.connect_drag_begin(|gesture, _, _| {
            if let Some(view) = gesture.widget().and_downcast::<ImageView>() {
                view.imp().drag_start.set(view.imp().offset.get());
            }
        });
        drag.connect_drag_update(|gesture, x, y| {
            if let Some(view) = gesture.widget().and_downcast::<ImageView>() {
                let start = view.imp().drag_start.get();
                view.set_offset((start.0 + x, start.1 + y));
            }
        });
        self.add_controller(drag);
    }
}
