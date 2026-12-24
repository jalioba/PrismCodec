//! Режим редактирования фото: вход, выход, сохранение и защита от потери
//! нарисованного.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{tr, trf};
use crate::image::{self, Format};

use super::Shell;

/// Что сделать после сохранения или отказа от правок.
type Then = Rc<dyn Fn(&Rc<Shell>)>;

impl Shell {
    pub(super) fn editing(&self) -> bool {
        self.images.view().editing()
    }

    pub(super) fn toggle_edit(self: &Rc<Self>) {
        if self.editing() {
            self.done_editing();
        } else if self.page() == "image" && self.images.editable() {
            self.images.freeze();
            self.images.view().start_edit();
            self.controls.bar.set_visible_child_name("edit");
            self.set_chrome(true);
        }
    }

    pub(super) fn done_editing(self: &Rc<Self>) {
        // После ответа на вопрос спрашиваем заново: пока файл сохранялся,
        // могли нарисовать ещё.
        if !self.guard(|shell| shell.done_editing()) {
            self.leave_editor();
        }
    }

    /// Выход без вопросов: картинка читается заново, потому что анимацию
    /// остановили, а оригинал могли перезаписать. Редактирование к этому
    /// моменту может быть уже выключено ответом «не сохранять».
    fn leave_editor(&self) {
        self.images.view().end_edit();
        self.controls.bar.set_visible_child_name("image");
        if let Some(file) = self.current.borrow().clone() {
            self.images.load(file);
        }
    }

    /// Если есть что терять, спрашивает и возвращает `true`: вызывающий должен
    /// остановиться, `then` выполнится после ответа.
    pub(super) fn guard(self: &Rc<Self>, then: impl Fn(&Rc<Shell>) + 'static) -> bool {
        if self.saving.get() {
            self.toast(tr(
                "Подождите, файл сохраняется",
                "Please wait, the file is being saved",
            ));
            return true;
        }
        // Штрих под зажатой кнопкой тоже жалко.
        self.images.view().pen_up();
        if !self.images.view().unsaved() {
            return false;
        }
        if self.window.visible_dialog().is_some() {
            return true;
        }
        let dialog = adw::AlertDialog::new(
            Some(tr("Сохранить изменения?", "Save changes?")),
            Some(tr(
                "Нарисованное пропадёт, если его не сохранить.",
                "Your drawing will be lost if you do not save it.",
            )),
        );
        dialog.add_response("cancel", tr("Отмена", "Cancel"));
        dialog.add_response("discard", tr("Не сохранять", "Discard"));
        dialog.add_response("save", tr("Сохранить…", "Save…"));
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        let then: Then = Rc::new(then);
        let shell = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let Some(shell) = shell.upgrade() else { return };
            match response {
                "discard" => {
                    shell.images.view().end_edit();
                    then(&shell);
                }
                "save" => shell.save_as(Some(then.clone())),
                _ => {}
            }
        });
        dialog.present(Some(&self.window));
        true
    }

    /// Спрашивает, куда сохранить, и сохраняет.
    pub(super) fn save_as(self: &Rc<Self>, then: Option<Then>) {
        if !self.editing() || self.saving.get() {
            return;
        }
        // Незаконченный штрих тоже должен попасть в файл.
        self.images.view().pen_up();
        let Some(source) = self.current.borrow().clone() else {
            return;
        };
        self.set_saving(true);
        let shell = self.clone();
        glib::spawn_future_local(async move {
            let saved = shell.save_dialog(&source).await;
            shell.set_saving(false);
            if saved && let Some(then) = then {
                then(&shell);
            }
        });
    }

    fn set_saving(&self, saving: bool) {
        self.saving.set(saving);
        self.controls.edit.set_sensitive(!saving);
    }

    /// `true`, если файл записан.
    async fn save_dialog(&self, source: &gio::File) -> bool {
        let dialog = gtk::FileDialog::builder()
            .title(tr("Сохранить как", "Save As"))
            .build();
        if let Some(path) = source.path() {
            dialog.set_initial_name(Some(&image::suggested_name(&path)));
            if let Some(folder) = path.parent() {
                dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
            }
        }
        // Ошибка здесь — это «пользователь закрыл диалог».
        let Ok(target) = dialog.save_future(Some(&self.window)).await else {
            return false;
        };
        let Some(path) = target.path() else {
            self.toast(tr(
                "Сохранить можно только на диск",
                "Can only save to a local disk",
            ));
            return false;
        };
        let Some(format) = Format::from_name(&path) else {
            self.toast(tr(
                "Имя должно заканчиваться на .png, .jpg или .webp",
                "The name must end with .png, .jpg or .webp",
            ));
            return false;
        };
        // Свой вопрос: не всякий диалог выбора файла спрашивает о замене.
        if same_file(source, &target) && !self.confirm_overwrite().await {
            return false;
        }
        let Some(job) = self.images.view().job() else {
            return false;
        };
        match image::save(job.clone(), &target, format).await {
            Ok(()) => {
                self.images.view().mark_saved(&job);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.toast_plain(&trf!("Сохранено: {name}", "Saved: {name}"));
                true
            }
            Err(error) => {
                self.toast_plain(&trf!(
                    "Не удалось сохранить: {error}",
                    "Could not save: {error}"
                ));
                false
            }
        }
    }

    async fn confirm_overwrite(&self) -> bool {
        let dialog = adw::AlertDialog::new(
            Some(tr("Заменить оригинал?", "Replace the original?")),
            Some(tr(
                "Исходное фото и его данные (дата съёмки, место) будут потеряны.",
                "The original photo and its data (date, location) will be lost.",
            )),
        );
        dialog.add_response("cancel", tr("Отмена", "Cancel"));
        dialog.add_response("replace", tr("Заменить", "Replace"));
        dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.choose_future(Some(&self.window)).await == "replace"
    }

    /// Тост с произвольным текстом: имя файла не должно читаться как разметка.
    fn toast_plain(&self, text: &str) {
        self.toast(&glib::markup_escape_text(text));
    }
}

fn same_file(a: &gio::File, b: &gio::File) -> bool {
    let real = |file: &gio::File| file.path().and_then(|p| std::fs::canonicalize(p).ok());
    a.equal(b) || real(a).is_some_and(|path| Some(path) == real(b))
}
