#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::{collections::HashMap, sync::Arc};

use gpui::{
    App, Bounds, ContentMask, Corners, DevicePixels, Global, Hsla, IntoElement, ObjectFit, Pixels,
    RenderImage, Size, Styled, Window, WindowId, canvas, fill, point, px, size,
};
use gpui_util::ResultExt;
use smallvec::SmallVec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundImageMode {
    Plain,
    Scale,
    Tile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundImageAlignment {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundImageTarget {
    EditorAndTools,
    EmptyFrame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundImageArea {
    Window,
    Element,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundImagePaintLayer {
    pub image: Arc<RenderImage>,
    pub blurred: Arc<RenderImage>,
    pub opacity: f32,
    pub mode: BackgroundImageMode,
    pub alignment: BackgroundImageAlignment,
}

pub struct PictureFrame {
    pub bounds: Bounds<Pixels>,
    pub area: Bounds<Pixels>,
    pub corner_radii: Corners<Pixels>,
}

impl BackgroundImagePaintLayer {
    pub fn paint_picture(
        &self,
        picture: &Arc<RenderImage>,
        opacity: f32,
        frame: PictureFrame,
        window: &mut Window,
    ) {
        paint_layer_picture(
            self,
            picture,
            opacity,
            frame.bounds,
            frame.area,
            frame.corner_radii,
            window,
        );
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowBackgroundImages {
    pub editor_and_tools: Option<BackgroundImagePaintLayer>,
    pub empty_frame: Option<BackgroundImagePaintLayer>,
}

impl WindowBackgroundImages {
    pub fn layer(&self, target: BackgroundImageTarget) -> Option<&BackgroundImagePaintLayer> {
        match target {
            BackgroundImageTarget::EditorAndTools => self.editor_and_tools.as_ref(),
            BackgroundImageTarget::EmptyFrame => self.empty_frame.as_ref(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.editor_and_tools.is_none() && self.empty_frame.is_none()
    }
}

#[derive(Default)]
pub struct BackgroundImageLayers {
    windows: HashMap<WindowId, WindowBackgroundImages>,
}

impl Global for BackgroundImageLayers {}

impl BackgroundImageLayers {
    pub fn window(window_id: WindowId, cx: &App) -> Option<&WindowBackgroundImages> {
        cx.try_global::<Self>()?.windows.get(&window_id)
    }

    pub fn layer(
        window_id: WindowId,
        target: BackgroundImageTarget,
        cx: &App,
    ) -> Option<&BackgroundImagePaintLayer> {
        Self::window(window_id, cx)?.layer(target)
    }

    pub fn set_window(window_id: WindowId, images: WindowBackgroundImages, cx: &mut App) {
        if images.is_empty() {
            Self::remove_window(window_id, cx);
        } else {
            let layers = cx.default_global::<Self>();
            layers.windows.insert(window_id, images);
        }
    }

    pub fn remove_window(window_id: WindowId, cx: &mut App) -> Option<WindowBackgroundImages> {
        if !cx.has_global::<Self>() {
            return None;
        }
        cx.global_mut::<Self>().windows.remove(&window_id)
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static GEOMETRY_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often this thread has worked out where a background image goes.
#[cfg(any(test, feature = "test-support"))]
pub fn background_image_geometry_count() -> usize {
    GEOMETRY_COUNT.with(std::cell::Cell::get)
}

/// Gives the window a picture, for tests of crates that don't depend on `image`.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_background_image(window: &Window, cx: &mut App) {
    let pixels = ::image::RgbaImage::from_fn(64, 32, |x, y| {
        ::image::Rgba([(x * 4) as u8, (y * 8) as u8, 128, 255])
    });
    let picture = Arc::new(RenderImage::new(vec![::image::Frame::new(pixels)]));
    let layer = BackgroundImagePaintLayer {
        image: picture.clone(),
        blurred: picture,
        opacity: 0.5,
        mode: BackgroundImageMode::Tile,
        alignment: BackgroundImageAlignment::Center,
    };
    let images = WindowBackgroundImages {
        editor_and_tools: Some(layer),
        empty_frame: None,
    };
    BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
}

pub fn has_background_image(target: BackgroundImageTarget, window: &Window, cx: &App) -> bool {
    BackgroundImageLayers::layer(window.window_handle().window_id(), target, cx).is_some()
}

pub fn has_any_background_image(window: &Window, cx: &App) -> bool {
    BackgroundImageLayers::window(window.window_handle().window_id(), cx)
        .is_some_and(|images| !images.is_empty())
}

pub fn background_image_rects(
    area: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    image_size: Size<DevicePixels>,
    scale_factor: f32,
    mode: BackgroundImageMode,
    alignment: BackgroundImageAlignment,
) -> SmallVec<[Bounds<Pixels>; 4]> {
    #[cfg(any(test, feature = "test-support"))]
    GEOMETRY_COUNT.with(|count| count.set(count.get() + 1));
    let mut rects = SmallVec::new();
    if image_size.width.0 <= 0
        || image_size.height.0 <= 0
        || scale_factor <= 0.
        || area.size.width <= Pixels::ZERO
        || area.size.height <= Pixels::ZERO
    {
        return rects;
    }
    let visible = visible.intersect(&area);
    if visible.size.width <= Pixels::ZERO || visible.size.height <= Pixels::ZERO {
        return rects;
    }

    // WebStorm sizes plain and tiled images in logical pixels, so on a Retina display one
    // image pixel covers 2x2 screen pixels.
    let natural_size = size(
        px(image_size.width.0 as f32),
        px(image_size.height.0 as f32),
    );
    match mode {
        BackgroundImageMode::Plain => {
            let rect = aligned_bounds(area, natural_size, alignment, scale_factor);
            if rect.intersects(&visible) {
                rects.push(rect);
            }
        }
        BackgroundImageMode::Scale => {
            let cover = ObjectFit::Cover.get_bounds(area, image_size);
            let rect = aligned_bounds(area, cover.size, alignment, scale_factor);
            if rect.intersects(&visible) {
                rects.push(rect);
            }
        }
        BackgroundImageMode::Tile => {
            // Repeating one tile placed at the anchor gives the same grid as WebStorm's
            // odd-count tile block aligned to the anchor: a centred anchor centres one tile.
            let origin = aligned_bounds(area, natural_size, alignment, scale_factor).origin;
            let first_column = ((visible.left() - origin.x) / natural_size.width).floor() as i32;
            let last_column = ((visible.right() - origin.x) / natural_size.width).ceil() as i32;
            let first_row = ((visible.top() - origin.y) / natural_size.height).floor() as i32;
            let last_row = ((visible.bottom() - origin.y) / natural_size.height).ceil() as i32;
            for row in first_row..last_row {
                for column in first_column..last_column {
                    rects.push(Bounds::new(
                        point(
                            origin.x + natural_size.width * column as f32,
                            origin.y + natural_size.height * row as f32,
                        ),
                        natural_size,
                    ));
                }
            }
        }
    }
    rects
}

fn aligned_bounds(
    area: Bounds<Pixels>,
    image_size: Size<Pixels>,
    alignment: BackgroundImageAlignment,
    scale_factor: f32,
) -> Bounds<Pixels> {
    let free_width = area.size.width - image_size.width;
    let free_height = area.size.height - image_size.height;
    let x = match alignment {
        BackgroundImageAlignment::TopLeft
        | BackgroundImageAlignment::CenterLeft
        | BackgroundImageAlignment::BottomLeft => area.left(),
        BackgroundImageAlignment::TopCenter
        | BackgroundImageAlignment::Center
        | BackgroundImageAlignment::BottomCenter => area.left() + free_width / 2.,
        BackgroundImageAlignment::TopRight
        | BackgroundImageAlignment::CenterRight
        | BackgroundImageAlignment::BottomRight => area.left() + free_width,
    };
    let y = match alignment {
        BackgroundImageAlignment::TopLeft
        | BackgroundImageAlignment::TopCenter
        | BackgroundImageAlignment::TopRight => area.top(),
        BackgroundImageAlignment::CenterLeft
        | BackgroundImageAlignment::Center
        | BackgroundImageAlignment::CenterRight => area.top() + free_height / 2.,
        BackgroundImageAlignment::BottomLeft
        | BackgroundImageAlignment::BottomCenter
        | BackgroundImageAlignment::BottomRight => area.top() + free_height,
    };
    Bounds::new(
        point(
            snap_to_device_pixel(x, scale_factor),
            snap_to_device_pixel(y, scale_factor),
        ),
        image_size,
    )
}

fn snap_to_device_pixel(value: Pixels, scale_factor: f32) -> Pixels {
    px((f32::from(value) * scale_factor).round() / scale_factor)
}

pub fn window_background_image_area(window: &Window) -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), window.viewport_size())
}

pub fn paint_background_image(
    bounds: Bounds<Pixels>,
    area: Bounds<Pixels>,
    target: BackgroundImageTarget,
    surface_background: Hsla,
    require_opaque: bool,
    corner_radii: Corners<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    // An image painted over glass would cover the blur the glass is made of, whatever colour the
    // surface under it has, so no panel has to know that it lies on glass.
    if window.on_glass_surface() || (require_opaque && !surface_background.is_opaque()) {
        return;
    }
    let window_id = window.window_handle().window_id();
    let Some(layer) = BackgroundImageLayers::layer(window_id, target, cx) else {
        return;
    };
    paint_layer_picture(
        layer,
        &layer.image,
        layer.opacity,
        bounds,
        area,
        corner_radii,
        window,
    );
}

pub(crate) fn paint_layer_picture(
    layer: &BackgroundImagePaintLayer,
    picture: &Arc<RenderImage>,
    opacity: f32,
    bounds: Bounds<Pixels>,
    area: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    window: &mut Window,
) {
    let rects = layer_rects(layer, area, bounds, window);
    paint_picture_rects(
        layer.mode,
        picture,
        opacity,
        bounds,
        &rects,
        corner_radii,
        window,
    );
}

fn layer_rects(
    layer: &BackgroundImagePaintLayer,
    area: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    window: &Window,
) -> SmallVec<[Bounds<Pixels>; 4]> {
    background_image_rects(
        area,
        visible,
        layer.image.size(0),
        window.scale_factor(),
        layer.mode,
        layer.alignment,
    )
}

fn paint_picture_rects(
    mode: BackgroundImageMode,
    picture: &Arc<RenderImage>,
    opacity: f32,
    bounds: Bounds<Pixels>,
    rects: &[Bounds<Pixels>],
    corner_radii: Corners<Pixels>,
    window: &mut Window,
) {
    let surface_mask = ContentMask {
        bounds,
        corner_radii: corner_radii.clamp_radii_for_quad_size(bounds.size),
    };
    window.with_content_mask(Some(surface_mask), |window| {
        // The rects may be those of a larger surface that `bounds` is a part of.
        for &rect in rects.iter().filter(|rect| rect.intersects(&bounds)) {
            let (painted_bounds, image_bounds) = if mode == BackgroundImageMode::Scale {
                (rect, rect)
            } else {
                (bounds, rect)
            };
            window
                .paint_image_with_opacity(
                    painted_bounds,
                    image_bounds,
                    Corners::default(),
                    picture.clone(),
                    0,
                    false,
                    opacity,
                )
                .log_err();
        }
    });
}

/// Paints strips of the frame, its fill and the picture over it, each with its own opacity.
/// It looks like an element per strip with [`frame_image_layer`] in it, but works out the
/// place of the picture once. All strips lie in `bounds`.
pub fn paint_frame_image_strips(
    bounds: Bounds<Pixels>,
    strips: impl IntoIterator<Item = (Bounds<Pixels>, f32)>,
    background: Hsla,
    window: &mut Window,
    cx: &App,
) {
    let window_id = window.window_handle().window_id();
    let layer = BackgroundImageLayers::layer(window_id, BackgroundImageTarget::EditorAndTools, cx);
    let picture = layer.map(|layer| {
        let area = window_background_image_area(window);
        (layer, layer_rects(layer, area, bounds, window))
    });
    for (strip, opacity) in strips {
        window.paint_quad(fill(strip, background.opacity(opacity)));
        if let Some((layer, rects)) = &picture {
            paint_picture_rects(
                layer.mode,
                &layer.blurred,
                frame_image_opacity(layer.opacity) * opacity,
                strip,
                rects,
                Corners::default(),
                window,
            );
        }
    }
}

pub fn frame_image_opacity(opacity: f32) -> f32 {
    1. - (1. - opacity).powi(2)
}

pub fn frame_image_layer(corner_radii: Corners<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let window_id = window.window_handle().window_id();
            let Some(layer) =
                BackgroundImageLayers::layer(window_id, BackgroundImageTarget::EditorAndTools, cx)
            else {
                return;
            };
            let area = window_background_image_area(window);
            paint_layer_picture(
                layer,
                &layer.blurred,
                frame_image_opacity(layer.opacity),
                bounds,
                area,
                corner_radii,
                window,
            );
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn background_image_layer(
    target: BackgroundImageTarget,
    area: BackgroundImageArea,
    surface_background: Hsla,
    require_opaque: bool,
    corner_radii: Corners<Pixels>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let area = match area {
                BackgroundImageArea::Window => window_background_image_area(window),
                BackgroundImageArea::Element => bounds,
            };
            paint_background_image(
                bounds,
                area,
                target,
                surface_background,
                require_opaque,
                corner_radii,
                window,
                cx,
            );
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(800.)))
    }

    fn image(width: i32, height: i32) -> Size<DevicePixels> {
        size(DevicePixels(width), DevicePixels(height))
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn plain(
        image_size: Size<DevicePixels>,
        scale_factor: f32,
        alignment: BackgroundImageAlignment,
    ) -> SmallVec<[Bounds<Pixels>; 4]> {
        background_image_rects(
            area(),
            area(),
            image_size,
            scale_factor,
            BackgroundImageMode::Plain,
            alignment,
        )
    }

    #[test]
    fn plain_mode_places_a_smaller_image_at_each_of_the_nine_anchor_points() {
        let cases = [
            (BackgroundImageAlignment::TopLeft, 0., 0.),
            (BackgroundImageAlignment::TopCenter, 400., 0.),
            (BackgroundImageAlignment::TopRight, 800., 0.),
            (BackgroundImageAlignment::CenterLeft, 0., 350.),
            (BackgroundImageAlignment::Center, 400., 350.),
            (BackgroundImageAlignment::CenterRight, 800., 350.),
            (BackgroundImageAlignment::BottomLeft, 0., 700.),
            (BackgroundImageAlignment::BottomCenter, 400., 700.),
            (BackgroundImageAlignment::BottomRight, 800., 700.),
        ];
        for (alignment, x, y) in cases {
            let rects = plain(image(200, 100), 1., alignment);
            let expected = rect(x, y, 200., 100.);
            assert_eq!(rects.as_slice(), &[expected], "{alignment:?}");
        }
    }

    #[test]
    fn plain_mode_keeps_natural_size_and_crops_an_image_larger_than_the_area() {
        let large = image(2000, 1600);
        let centered = plain(large, 1., BackgroundImageAlignment::Center);
        assert_eq!(centered.as_slice(), &[rect(-500., -400., 2000., 1600.)]);

        let corner = plain(large, 1., BackgroundImageAlignment::BottomRight);
        assert_eq!(corner.as_slice(), &[rect(-1000., -800., 2000., 1600.)]);
    }

    #[test]
    fn plain_mode_maps_one_image_pixel_to_one_logical_pixel() {
        let rects = plain(image(200, 100), 2., BackgroundImageAlignment::TopLeft);
        assert_eq!(rects.as_slice(), &[rect(0., 0., 200., 100.)]);

        let rects = plain(image(200, 100), 2., BackgroundImageAlignment::BottomRight);
        assert_eq!(rects.as_slice(), &[rect(800., 700., 200., 100.)]);
    }

    #[test]
    fn plain_mode_snaps_the_origin_to_whole_device_pixels() {
        let rects = plain(image(201, 101), 1., BackgroundImageAlignment::Center);
        assert_eq!(rects.len(), 1);
        let origin = rects[0].origin;
        assert_eq!(f32::from(origin.x).fract(), 0.);
        assert_eq!(f32::from(origin.y).fract(), 0.);
    }

    #[test]
    fn scale_mode_covers_the_area_and_keeps_the_aspect_ratio() {
        let rects = background_image_rects(
            area(),
            area(),
            image(400, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::TopLeft,
        );
        assert_eq!(rects.as_slice(), &[rect(0., 0., 3200., 800.)]);

        let rects = background_image_rects(
            area(),
            area(),
            image(100, 400),
            2.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::Center,
        );
        assert_eq!(rects.as_slice(), &[rect(0., -1600., 1000., 4000.)]);
    }

    #[test]
    fn scale_mode_crops_the_side_away_from_the_anchor() {
        let scaled = |alignment| {
            background_image_rects(
                area(),
                area(),
                image(400, 100),
                1.,
                BackgroundImageMode::Scale,
                alignment,
            )
        };
        assert_eq!(
            scaled(BackgroundImageAlignment::Center).as_slice(),
            &[rect(-1100., 0., 3200., 800.)]
        );
        assert_eq!(
            scaled(BackgroundImageAlignment::BottomRight).as_slice(),
            &[rect(-2200., 0., 3200., 800.)],
            "a right anchor keeps the right part of the image"
        );
    }

    #[test]
    fn tile_mode_aligns_the_grid_to_the_anchor_and_lets_edge_tiles_overflow() {
        let rects = background_image_rects(
            area(),
            area(),
            image(300, 300),
            1.,
            BackgroundImageMode::Tile,
            BackgroundImageAlignment::Center,
        );
        assert_eq!(rects.len(), 15);
        assert_eq!(rects[0], rect(-250., -50., 300., 300.));
        assert_eq!(rects[14], rect(950., 550., 300., 300.));
        assert!(
            rects.contains(&rect(350., 250., 300., 300.)),
            "a centred anchor centres one tile, like WebStorm"
        );
        assert!(rects[0].left() < area().left());
        assert!(rects[0].top() < area().top());
        assert!(rects[14].right() > area().right());
        assert!(rects[14].bottom() > area().bottom());

        let bottom_right = background_image_rects(
            area(),
            area(),
            image(300, 300),
            1.,
            BackgroundImageMode::Tile,
            BackgroundImageAlignment::BottomRight,
        );
        assert!(
            bottom_right.contains(&rect(700., 500., 300., 300.)),
            "a bottom right anchor ends the grid at the bottom right corner"
        );
    }

    #[test]
    fn tile_mode_only_returns_tiles_that_touch_the_visible_bounds() {
        let rects = background_image_rects(
            area(),
            rect(350., 0., 300., 100.),
            image(300, 300),
            1.,
            BackgroundImageMode::Tile,
            BackgroundImageAlignment::TopLeft,
        );
        assert_eq!(
            rects.as_slice(),
            &[rect(300., 0., 300., 300.), rect(600., 0., 300., 300.)]
        );
    }

    #[test]
    fn tile_mode_uses_logical_pixel_tile_size_on_high_density_displays() {
        let rects = background_image_rects(
            area(),
            area(),
            image(500, 400),
            2.,
            BackgroundImageMode::Tile,
            BackgroundImageAlignment::TopLeft,
        );
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[3], rect(500., 400., 500., 400.));
    }

    #[gpui::test]
    fn any_background_image_counts_both_images_of_the_window(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        let picture = Arc::new(RenderImage::new(vec![::image::Frame::new(
            ::image::RgbaImage::new(1, 1),
        )]));
        let layer = BackgroundImagePaintLayer {
            image: picture.clone(),
            blurred: picture,
            opacity: 1.,
            mode: BackgroundImageMode::Scale,
            alignment: BackgroundImageAlignment::Center,
        };
        cx.update(|window, cx| {
            let window_id = window.window_handle().window_id();
            assert!(!has_any_background_image(window, cx));

            let editor_only = WindowBackgroundImages {
                editor_and_tools: Some(layer.clone()),
                empty_frame: None,
            };
            BackgroundImageLayers::set_window(window_id, editor_only, cx);
            assert!(has_any_background_image(window, cx));

            let empty_frame_only = WindowBackgroundImages {
                editor_and_tools: None,
                empty_frame: Some(layer.clone()),
            };
            BackgroundImageLayers::set_window(window_id, empty_frame_only, cx);
            assert!(has_any_background_image(window, cx));

            BackgroundImageLayers::set_window(window_id, WindowBackgroundImages::default(), cx);
            assert!(!has_any_background_image(window, cx));
        });
    }

    #[test]
    fn nothing_is_painted_outside_the_area_or_for_an_empty_image() {
        let outside = background_image_rects(
            area(),
            rect(2000., 2000., 10., 10.),
            image(100, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::Center,
        );
        assert!(outside.is_empty());

        let empty = plain(image(0, 100), 1., BackgroundImageAlignment::Center);
        assert!(empty.is_empty());
    }

    #[test]
    fn every_mode_places_the_image_relative_to_an_area_away_from_the_origin() {
        let offset = rect(60., 40., 300., 500.);
        for (mode, alignment, image_size, first) in [
            (
                BackgroundImageMode::Plain,
                BackgroundImageAlignment::BottomRight,
                image(100, 100),
                rect(260., 440., 100., 100.),
            ),
            (
                BackgroundImageMode::Scale,
                BackgroundImageAlignment::Center,
                image(100, 400),
                rect(60., -310., 300., 1200.),
            ),
            (
                BackgroundImageMode::Scale,
                BackgroundImageAlignment::BottomRight,
                image(100, 400),
                rect(60., -660., 300., 1200.),
            ),
            (
                BackgroundImageMode::Tile,
                BackgroundImageAlignment::TopLeft,
                image(100, 100),
                rect(60., 40., 100., 100.),
            ),
        ] {
            let rects = background_image_rects(offset, offset, image_size, 1., mode, alignment);
            assert_eq!(rects.first(), Some(&first), "{mode:?} {alignment:?}");
        }
    }

    #[test]
    fn nothing_is_painted_for_an_invalid_image_scale_or_area() {
        let empty = rect(0., 0., 0., 0.);
        for (target, image_size, scale_factor) in [
            (area(), image(100, 0), 1.),
            (area(), image(100, -1), 1.),
            (area(), image(100, 100), 0.),
            (area(), image(100, 100), -1.),
            (empty, image(100, 100), 1.),
        ] {
            let rects = background_image_rects(
                target,
                area(),
                image_size,
                scale_factor,
                BackgroundImageMode::Plain,
                BackgroundImageAlignment::Center,
            );
            assert!(
                rects.is_empty(),
                "{target:?}, {image_size:?}, scale {scale_factor}"
            );
        }
    }
}
