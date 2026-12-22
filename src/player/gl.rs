//! Связка `GtkGLArea` и render API mpv.

use crate::i18n::tr;
use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{Context, anyhow};
use gdk4_wayland::WaylandDisplay;
use gtk::glib;
use libmpv2::Mpv;
use libmpv2::render::{
    OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update,
};

use super::Player;

const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;

type GetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type GetIntegerv = unsafe extern "system" fn(u32, *mut i32);

/// Указатели на функции OpenGL берём у EGL: на Wayland он есть всегда.
#[derive(Clone, Copy)]
struct Egl(GetProcAddress);

impl Egl {
    fn load() -> anyhow::Result<Self> {
        // SAFETY: libEGL уже загружена самим GTK, а сигнатура совпадает
        // с объявлением eglGetProcAddress в спецификации EGL.
        unsafe {
            let library = libloading::Library::new("libEGL.so.1")?;
            let function = *library.get::<GetProcAddress>(b"eglGetProcAddress\0")?;
            // Библиотека должна остаться в памяти, пока жив указатель.
            std::mem::forget(library);
            Ok(Self(function))
        }
    }

    fn address(&self, name: &str) -> *mut c_void {
        match CString::new(name) {
            // SAFETY: передаём корректную NUL-терминированную строку.
            Ok(name) => unsafe { (self.0)(name.as_ptr()) },
            Err(_) => std::ptr::null_mut(),
        }
    }
}

fn get_proc_address(egl: &Egl, name: &str) -> *mut c_void {
    egl.address(name)
}

pub fn connect(player: &Player) {
    let egl = match Egl::load() {
        Ok(egl) => egl,
        Err(error) => {
            eprintln!(
                "PrismCodec: {}: {error:#}",
                tr("EGL недоступен", "EGL is unavailable")
            );
            return;
        }
    };
    let get_integerv = egl.address("glGetIntegerv");
    // SAFETY: функция из ядра OpenGL с этой сигнатурой; NULL превращается в None.
    let get_integerv: Option<GetIntegerv> = unsafe { std::mem::transmute(get_integerv) };

    // Колбэки ниже берут из `player` только нужные поля. Сам виджет они
    // получают аргументом: захват `player.area` дал бы цикл ссылок.
    let (mpv, render, pending, size) = (
        player.mpv,
        player.render.clone(),
        player.pending.clone(),
        player.size.clone(),
    );

    player.area.connect_realize({
        let render = render.clone();
        move |area| {
            area.make_current();
            if let Some(error) = area.error() {
                eprintln!(
                    "PrismCodec: {}: {error}",
                    tr("нет OpenGL-контекста", "no OpenGL context")
                );
                return;
            }
            match create_context(area, mpv, egl) {
                Ok(mut context) => {
                    redraw_on_update(&mut context, render.clone(), area);
                    render.replace(Some(context));
                    if let Some(target) = pending.take()
                        && let Err(error) = super::mpv::command_async(mpv, &["loadfile", &target])
                    {
                        eprintln!("PrismCodec: loadfile: {error:#}");
                    }
                }
                Err(error) => eprintln!("PrismCodec: render context: {error:#}"),
            }
        }
    });

    // Контекст mpv держит GL-объекты, поэтому освобождаем его, пока GL жив.
    player.area.connect_unrealize({
        let render = render.clone();
        move |area| {
            area.make_current();
            if let Some(mut context) = render.take() {
                // Ошибка в libmpv2: его Drop освобождает замыкание колбэка
                // раньше, чем mpv перестаёт его вызывать (use-after-free).
                // Пустое замыкание не занимает кучу, поздний вызов безвреден.
                // Оно не должно ничего захватывать.
                context.set_update_callback(|| {});
            }
        }
    });

    // Размер в физических пикселях: при дробном масштабе он не равен размеру виджета.
    player.area.connect_resize({
        let size = size.clone();
        move |_, width, height| size.set((width, height))
    });

    player.area.connect_render(move |_, _| {
        let (width, height) = size.get();
        if let (Some(context), Some(get_integerv)) = (render.borrow().as_ref(), get_integerv) {
            let mut framebuffer = 0;
            // SAFETY: внутри сигнала render GL-контекст активен.
            unsafe { get_integerv(GL_FRAMEBUFFER_BINDING, &mut framebuffer) };
            if let Err(error) = context.render::<Egl>(framebuffer, width, height, true) {
                eprintln!("PrismCodec: отрисовка: {error}");
            }
        }
        glib::Propagation::Stop
    });
}

fn create_context(
    area: &gtk::GLArea,
    mpv: &'static Mpv,
    egl: Egl,
) -> anyhow::Result<RenderContext<'static>> {
    let mut params = vec![
        RenderParam::ApiType(RenderParamApiType::OpenGl),
        RenderParam::InitParams(OpenGLInitParams {
            get_proc_address,
            ctx: egl,
        }),
    ];
    // С wl_display mpv получает кадры VA-API без копирования через ОЗУ.
    let display = area
        .display()
        .downcast::<WaylandDisplay>()
        .ok()
        .and_then(|display| display.wl_display_raw())
        .context(tr(
            "PrismCodec работает только под Wayland",
            "PrismCodec works only under Wayland",
        ))?;
    params.push(RenderParam::WaylandDisplay(display.as_ptr()));

    let context = mpv
        .create_render_context(params)
        .map_err(|error| anyhow!("{error}"))?;

    Ok(context)
}

/// Перерисовывает виджет, когда mpv сообщает о новом кадре.
fn redraw_on_update(
    context: &mut RenderContext<'static>,
    render: Rc<RefCell<Option<RenderContext<'static>>>>,
    area: &gtk::GLArea,
) {
    // Колбэк приходит из потока mpv, поэтому только будит главный цикл.
    let (redraw, redraws) = async_channel::bounded::<()>(1);
    context.set_update_callback(move || {
        let _ = redraw.try_send(());
    });

    // Задача завершится сама: освобождение контекста закрывает канал.
    let area = area.downgrade();
    glib::spawn_future_local(async move {
        while redraws.recv().await.is_ok() {
            let Some(area) = area.upgrade() else { break };
            let new_frame = match render.borrow().as_ref().map(RenderContext::update) {
                Some(Ok(flags)) => flags & mpv_render_update::Frame != 0,
                _ => false,
            };
            if new_frame {
                area.queue_render();
            }
        }
    });
}
