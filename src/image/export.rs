//! Сохранение фото с рисунком: пиксели собираются в отдельном потоке,
//! кодирует glycin в своей песочнице.

use std::path::Path;
use std::sync::Arc;

use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};

use crate::i18n::{tr, trf};

use super::drawing::{self, Stroke};
use super::geometry;

/// Cairo не умеет поверхности больше.
const MAX_SIDE: i32 = 32_767;
const JPEG_QUALITY: u8 = 92;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Webp,
}

impl Format {
    pub fn from_name(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            _ => None,
        }
    }
}

/// Имя по умолчанию: рядом с оригиналом, но не поверх него.
pub fn suggested_name(source: &Path) -> String {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let extension = match Format::from_name(source) {
        Some(_) => source.extension().unwrap_or_default().to_string_lossy(),
        None => "png".into(),
    };
    format!("{stem}-edited.{extension}")
}

/// Всё, что нужно для сохранения, снятое в момент нажатия кнопки.
#[derive(Clone)]
pub struct Job {
    pub texture: gdk::Texture,
    pub strokes: Vec<Arc<Stroke>>,
    pub quarters: u8,
}

/// Пиксели результата: RGBA, а для JPEG — RGB на белом фоне.
fn render(job: &Job, format: Format) -> Result<(u32, u32, Vec<u8>), String> {
    let (width, height) = (job.texture.width(), job.texture.height());
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(tr(
            "Картинка слишком большая для редактора",
            "The picture is too large for the editor",
        )
        .to_owned());
    }
    let text = |error: cairo::Error| error.to_string();

    // Фото в том формате, который cairo читает напрямую.
    let mut downloader = gdk::TextureDownloader::new(&job.texture);
    downloader.set_format(gdk::MemoryFormat::B8g8r8a8Premultiplied);
    let (bytes, stride) = downloader.download_bytes();
    let photo = cairo::ImageSurface::create_for_data(
        bytes.to_vec(),
        cairo::Format::ARgb32,
        width,
        height,
        i32::try_from(stride).map_err(|error| error.to_string())?,
    )
    .map_err(text)?;
    drop(bytes);

    let size = geometry::rotated(f64::from(width), f64::from(height), job.quarters);
    let (out_width, out_height) = (size.0 as i32, size.1 as i32);
    let mut output =
        cairo::ImageSurface::create(cairo::Format::ARgb32, out_width, out_height).map_err(text)?;
    {
        let cr = cairo::Context::new(&output).map_err(text)?;
        cr.translate(size.0 / 2.0, size.1 / 2.0);
        cr.rotate(f64::from(job.quarters) * std::f64::consts::FRAC_PI_2);
        cr.translate(-f64::from(width) / 2.0, -f64::from(height) / 2.0);
        cr.set_source_surface(&photo, 0.0, 0.0).map_err(text)?;
        // Поворот кратен 90°: пиксели переносятся без смешивания.
        cr.source().set_filter(cairo::Filter::Nearest);
        cr.paint().map_err(text)?;
        cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
        cr.clip();
        drawing::paint(&cr, &job.strokes).map_err(text)?;
    }
    drop(photo);

    let data = output.data().map_err(|error| error.to_string())?;
    let pixels = convert(&data, format == Format::Jpeg);
    Ok((out_width as u32, out_height as u32, pixels))
}

/// BGRA с умноженной альфой (как у cairo на x86_64) в RGBA или RGB на белом.
fn convert(data: &[u8], on_white: bool) -> Vec<u8> {
    let channels = if on_white { 3 } else { 4 };
    let mut pixels = Vec::with_capacity(data.len() / 4 * channels);
    for bgra in data.as_chunks::<4>().0 {
        let [b, g, r, a] = *bgra;
        if on_white {
            let over = |c: u8| c.saturating_add(255 - a);
            pixels.extend_from_slice(&[over(r), over(g), over(b)]);
        } else {
            let straight = |c: u8| match a {
                0 => 0,
                255 => c,
                _ => ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8,
            };
            pixels.extend_from_slice(&[straight(r), straight(g), straight(b), a]);
        }
    }
    pixels
}

/// Собирает, кодирует и записывает файл. GIO пишет через временный файл, но
/// для ссылок может писать поверх: полная гарантия есть не всегда.
pub async fn save(job: Job, file: &gio::File, format: Format) -> Result<(), String> {
    let (width, height, pixels) = gio::spawn_blocking(move || render(&job, format))
        .await
        .map_err(|_| {
            tr("Сбой при сборке картинки", "Failed to compose the picture").to_owned()
        })??;

    let failed = |error: &dyn std::fmt::Display| {
        trf!(
            "Не удалось закодировать: {error}",
            "Could not encode: {error}"
        )
    };
    let (mime, layout) = match format {
        Format::Png => (glycin::MimeType::PNG, glycin::MemoryFormat::R8g8b8a8),
        Format::Jpeg => (glycin::MimeType::JPEG, glycin::MemoryFormat::R8g8b8),
        Format::Webp => (glycin::MimeType::WEBP, glycin::MemoryFormat::R8g8b8a8),
    };
    let mut creator = glycin::Creator::new(mime)
        .await
        .map_err(|error| failed(&error))?;
    creator
        .add_frame(width, height, layout, pixels)
        .map_err(|error| failed(&error))?;
    if format == Format::Jpeg {
        // Если кодировщик не умеет задавать качество, остаётся его обычное.
        let _ = creator.set_encoding_quality(JPEG_QUALITY);
    }
    let encoded = creator.create().await.map_err(|error| failed(&error))?;

    file.replace_contents_future(
        glib::Bytes::from_owned(encoded.data_full()),
        None,
        false,
        gio::FileCreateFlags::NONE,
    )
    .await
    .map(|_| ())
    .map_err(|(_, error)| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_name_never_equals_source() {
        assert_eq!(suggested_name(Path::new("/a/cat.JPG")), "cat-edited.JPG");
        assert_eq!(suggested_name(Path::new("/a/cat.cr2")), "cat-edited.png");
    }

    #[test]
    fn format_follows_extension() {
        assert_eq!(Format::from_name(Path::new("x.Jpeg")), Some(Format::Jpeg));
        assert_eq!(Format::from_name(Path::new("x.tiff")), None);
        assert_eq!(Format::from_name(Path::new("x")), None);
    }

    #[test]
    fn pixels_are_converted_from_cairo_order() {
        // Полупрозрачный красный: в cairo цвет уже умножен на альфу.
        let cairo = [0, 0, 128, 128];
        assert_eq!(convert(&cairo, false), [255, 0, 0, 128]);
        assert_eq!(convert(&cairo, true), [255, 127, 127]);
    }
}
