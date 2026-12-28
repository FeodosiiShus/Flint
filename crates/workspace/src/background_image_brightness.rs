use image::RgbaImage;

const DARK_BRIGHTNESS_LIMIT: f32 = 0.36;
const LIGHT_BRIGHTNESS_LIMIT: f32 = 0.66;
const BRIGHTNESS_PERCENTILE: f32 = 0.95;

pub(super) fn limit_brightness(image: &mut RgbaImage, blurred: &mut RgbaImage, is_light: bool) {
    let mut levels: Vec<f32> = blurred.pixels().map(pixel_luminance).collect();
    if levels.is_empty() {
        return;
    }
    levels.sort_unstable_by(f32::total_cmp);
    let factor = if is_light {
        let low = percentile(&levels, 1. - BRIGHTNESS_PERCENTILE);
        ((1. - LIGHT_BRIGHTNESS_LIMIT) / (1. - low)).min(1.)
    } else {
        let high = percentile(&levels, BRIGHTNESS_PERCENTILE);
        (DARK_BRIGHTNESS_LIMIT / high).min(1.)
    };
    if factor >= 1. {
        return;
    }
    for pixel in image.pixels_mut().chain(blurred.pixels_mut()) {
        for channel in &mut pixel.0[..3] {
            let value = f32::from(*channel);
            let limited = if is_light {
                255. - (255. - value) * factor
            } else {
                value * factor
            };
            *channel = limited.round().clamp(0., 255.) as u8;
        }
    }
}

fn pixel_luminance(pixel: &image::Rgba<u8>) -> f32 {
    let [red, green, blue, _] = pixel.0.map(f32::from);
    (red * 0.2126 + green * 0.7152 + blue * 0.0722) / 255.
}

fn percentile(sorted: &[f32], fraction: f32) -> f32 {
    let position = fraction * (sorted.len() - 1) as f32;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let weight = position - lower as f32;
    sorted[lower] + (sorted[upper] - sorted[lower]) * weight
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    fn luminance(image: &RgbaImage) -> Vec<f32> {
        let mut values: Vec<f32> = image.pixels().map(pixel_luminance).collect();
        values.sort_unstable_by(f32::total_cmp);
        values
    }

    #[test]
    fn a_dark_picture_is_dimmed_until_its_blurred_ninety_fifth_stays_under_the_limit() {
        let mut image = RgbaImage::from_pixel(2, 2, Rgba([220, 220, 220, 255]));
        let mut blurred = RgbaImage::from_pixel(1, 1, Rgba([200, 200, 200, 255]));
        limit_brightness(&mut image, &mut blurred, false);

        let levels = luminance(&blurred);
        assert!(levels[levels.len() - 1] <= DARK_BRIGHTNESS_LIMIT + 1. / 255.);
        assert!(luminance(&image)[0] < 220. / 255.);
        assert_eq!(image.get_pixel(0, 0)[0], 101);
        assert_eq!(blurred.get_pixel(0, 0)[0], 92);
    }

    #[test]
    fn a_light_picture_is_lifted_until_its_blurred_fifth_stays_over_the_limit() {
        let mut image = RgbaImage::from_pixel(2, 2, Rgba([40, 40, 40, 255]));
        let mut blurred = RgbaImage::from_pixel(1, 1, Rgba([40, 40, 40, 255]));
        limit_brightness(&mut image, &mut blurred, true);

        let levels = luminance(&blurred);
        assert!(levels[0] >= LIGHT_BRIGHTNESS_LIMIT - 1. / 255.);
        assert!(luminance(&image)[0] > 40. / 255.);
        assert_eq!(image.get_pixel(0, 0)[0], blurred.get_pixel(0, 0)[0]);
    }

    #[test]
    fn a_picture_already_inside_the_limit_is_left_whole() {
        let original = RgbaImage::from_pixel(2, 2, Rgba([30, 30, 30, 255]));
        let mut image = original.clone();
        let mut blurred = original.clone();
        limit_brightness(&mut image, &mut blurred, false);
        assert_eq!(image, original);
        assert_eq!(blurred, original);
    }

    #[test]
    fn decode_limits_a_uniform_picture_for_the_theme() {
        let mut bytes = std::io::Cursor::new(Vec::<u8>::new());
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, Rgba([128, 128, 128, 255])))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("the test picture encodes");
        let layer = crate::BackgroundImageLayerSettings {
            path: std::path::PathBuf::from("background.png"),
            opacity: 100,
            fill: settings::BackgroundImageFill::Plain,
            anchor: settings::BackgroundImageAnchor::Center,
            flip_horizontal: false,
            flip_vertical: false,
        };
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));

        let dark = super::super::decode_background_image_in_theme(
            bytes.get_ref(),
            &layer,
            None,
            &renderer,
            false,
        )
        .expect("the dark picture decodes");
        let light = super::super::decode_background_image_in_theme(
            bytes.get_ref(),
            &layer,
            None,
            &renderer,
            true,
        )
        .expect("the light picture decodes");

        let dark_bytes = dark.blurred.as_bytes(0).expect("one frame");
        assert!(f32::from(dark_bytes[0]) / 255. <= DARK_BRIGHTNESS_LIMIT + 1. / 255.);
        let light_bytes = light.blurred.as_bytes(0).expect("one frame");
        assert!(f32::from(light_bytes[0]) / 255. >= LIGHT_BRIGHTNESS_LIMIT - 1. / 255.);
    }
}
