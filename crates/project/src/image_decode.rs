//! Turning image bytes into the image GPUI draws.

use std::sync::Arc;

use anyhow::{Context as _, Result};
pub use image::ImageFormat;
use image::Pixel as _;

pub(super) fn guess_image_format(content: &[u8]) -> Result<ImageFormat> {
    image::guess_format(content).or_else(|error| {
        if has_tga_header(content) {
            Ok(ImageFormat::Tga)
        } else {
            Err(error.into())
        }
    })
}

/// TGA has no magic bytes, which is why `image` never guesses it.
fn has_tga_header(content: &[u8]) -> bool {
    let Some(
        [
            _,
            0 | 1,
            1..=3 | 9..=11,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            size @ ..,
            8 | 15 | 16 | 24 | 32,
            _,
        ],
    ) = content.first_chunk::<18>()
    else {
        return false;
    };
    let [width_low, width_high, height_low, height_high] = *size;
    [width_low, width_high] != [0, 0] && [height_low, height_high] != [0, 0]
}

pub(super) fn create_gpui_image(content: Vec<u8>) -> Result<Arc<gpui::Image>> {
    let format = match guess_image_format(&content)? {
        ImageFormat::Png => gpui::ImageFormat::Png,
        ImageFormat::Jpeg => gpui::ImageFormat::Jpeg,
        ImageFormat::WebP => gpui::ImageFormat::Webp,
        ImageFormat::Gif => gpui::ImageFormat::Gif,
        ImageFormat::Bmp => gpui::ImageFormat::Bmp,
        ImageFormat::Tiff => gpui::ImageFormat::Tiff,
        ImageFormat::Ico => gpui::ImageFormat::Ico,
        ImageFormat::Pnm => gpui::ImageFormat::Pnm,
        format => return convert_to_png(&content, format),
    };
    Ok(Arc::new(gpui::Image::from_bytes(format, content)))
}

/// Converts the formats that GPUI has no counterpart for.
fn convert_to_png(content: &[u8], format: ImageFormat) -> Result<Arc<gpui::Image>> {
    let mut image = image::load_from_memory_with_format(content, format)
        .with_context(|| format!("decoding {format:?} image"))?;
    if matches!(format, ImageFormat::Hdr | ImageFormat::OpenExr) {
        let mut linear = image.into_rgba32f();
        for pixel in linear.pixels_mut() {
            pixel.apply_without_alpha(linear_to_srgb);
        }
        image = linear.into();
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image.into_rgba8().write_to(&mut png, ImageFormat::Png)?;
    Ok(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png.into_inner(),
    )))
}

fn linear_to_srgb(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}
