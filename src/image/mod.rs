//! Просмотр фото и анимаций. Декодирует glycin в отдельном процессе.

pub mod drawing;
mod export;
mod external;
mod geometry;
mod view;

use crate::i18n::tr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::gio::prelude::{CancellableExt, FileExt};
use gtk::{gio, glib};

use crate::media;

pub use export::{Format, save, suggested_name};
pub use view::ImageView;

/// GIF часто указывают задержку 0; браузеры в этом случае берут около 100 мс.
const MIN_DELAY: Duration = Duration::from_millis(20);
const DEFAULT_DELAY: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub struct ImagePage {
    stack: gtk::Stack,
    view: ImageView,
    error: adw::StatusPage,
    /// Номер текущей загрузки. Устаревшая задача видит чужой номер и выходит.
    generation: Rc<Cell<u64>>,
    /// Отменяет декодирование, которое идёт прямо сейчас.
    cancel: Rc<RefCell<gio::Cancellable>>,
}

impl ImagePage {
    pub fn new() -> Self {
        let stack = gtk::Stack::new();
        let view = ImageView::default();
        let error = adw::StatusPage::builder()
            .icon_name("image-missing-symbolic")
            .title(tr(
                "Не удалось открыть изображение",
                "Could not open the image",
            ))
            .build();
        stack.add_named(&view, Some("view"));
        stack.add_named(&error, Some("error"));
        // RAW декодируется секунды, пустой экран выглядел бы зависанием.
        let spinner = gtk::Spinner::builder()
            .spinning(true)
            .width_request(48)
            .height_request(48)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        stack.add_named(&spinner, Some("loading"));
        Self {
            stack,
            view,
            error,
            generation: Rc::default(),
            cancel: Rc::default(),
        }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.stack
    }

    pub fn view(&self) -> &ImageView {
        &self.view
    }

    /// Показана ли картинка, поверх которой можно рисовать.
    pub fn editable(&self) -> bool {
        self.view.has_picture() && self.stack.visible_child_name().as_deref() == Some("view")
    }

    /// Останавливает анимацию на текущем кадре: под рисунком он не должен
    /// меняться.
    pub fn freeze(&self) {
        self.generation.set(self.generation.get() + 1);
    }

    /// Останавливает анимацию и освобождает картинку.
    pub fn clear(&self) {
        self.generation.set(self.generation.get() + 1);
        // Иначе при листании все пропущенные фото декодировались бы до конца.
        self.cancel.replace(gio::Cancellable::new()).cancel();
        self.view.show_new(None);
    }

    pub fn load(&self, file: gio::File) {
        self.clear();
        self.stack.set_visible_child_name("view");
        let page = self.clone();
        let generation = self.generation.get();
        // Берём здесь: задача стартует позже и могла бы взять уже новую отмену.
        let cancel = self.cancel.borrow().clone();
        glib::spawn_future_local(async move {
            if let Err(error) = page.play(file, generation, cancel).await
                && page.generation.get() == generation
            {
                // glycin вкладывает в текст всю свою конфигурацию.
                let short: String = error
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect();
                page.error
                    .set_description(Some(&glib::markup_escape_text(&short)));
                page.stack.set_visible_child_name("error");
            }
        });
    }

    async fn play(
        &self,
        file: gio::File,
        generation: u64,
        cancel: gio::Cancellable,
    ) -> Result<(), String> {
        let current = || self.generation.get() == generation;
        // Пока задача ждала запуска, могли открыть уже другой файл.
        if !current() {
            return Ok(());
        }
        if let Some(format) = file.basename().as_deref().and_then(media::external) {
            let path = file.path().ok_or(tr(
                "Этот формат открывается только с диска",
                "This format can only be opened from disk",
            ))?;
            self.stack.set_visible_child_name("loading");
            let texture = external::decode(&path, format, cancel).await?;
            if current() {
                self.view.show_new(Some(texture));
                self.stack.set_visible_child_name("view");
            }
            return Ok(());
        }
        let mut loader = glycin::Loader::new(file);
        loader.cancellable(cancel);
        let mut image = loader.load().await.map_err(|error| error.to_string())?;
        let mut frame = image
            .next_frame()
            .await
            .map_err(|error| error.to_string())?;
        if !current() {
            return Ok(());
        }
        self.view.show_new(Some(frame.texture()));

        // Без задержки это обычная картинка, с задержкой — анимация.
        while let Some(delay) = frame.delay() {
            let delay = if delay < MIN_DELAY {
                DEFAULT_DELAY
            } else {
                delay
            };
            glib::timeout_future(delay).await;
            if !current() {
                break;
            }
            frame = image
                .next_frame()
                .await
                .map_err(|error| error.to_string())?;
            if !current() {
                break;
            }
            self.view.show_frame(frame.texture());
        }
        Ok(())
    }
}
