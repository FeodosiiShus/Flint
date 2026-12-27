#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1588 lines")
)]
use super::*;
use gpui::{Bounds, DevicePixels, Pixels, point, px, size};

const ALL_ALIGNMENTS: [BackgroundImageAlignment; 9] = [
    BackgroundImageAlignment::TopLeft,
    BackgroundImageAlignment::TopCenter,
    BackgroundImageAlignment::TopRight,
    BackgroundImageAlignment::CenterLeft,
    BackgroundImageAlignment::Center,
    BackgroundImageAlignment::CenterRight,
    BackgroundImageAlignment::BottomLeft,
    BackgroundImageAlignment::BottomCenter,
    BackgroundImageAlignment::BottomRight,
];

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

fn image(width: i32, height: i32) -> Size<DevicePixels> {
    size(DevicePixels(width), DevicePixels(height))
}

fn rects_for(
    area: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    image_size: Size<DevicePixels>,
    scale_factor: f32,
    mode: BackgroundImageMode,
    alignment: BackgroundImageAlignment,
) -> SmallVec<[Bounds<Pixels>; 4]> {
    background_image_rects(area, visible, image_size, scale_factor, mode, alignment)
}

fn only_rect(
    area: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    image_size: Size<DevicePixels>,
    scale_factor: f32,
    mode: BackgroundImageMode,
    alignment: BackgroundImageAlignment,
) -> Bounds<Pixels> {
    let rects = rects_for(area, visible, image_size, scale_factor, mode, alignment);
    assert_eq!(rects.len(), 1, "expected one rect, got {rects:?}");
    rects[0]
}

macro_rules! plain_rect_case {
    ($name:ident, $ax:expr, $ay:expr, $aw:expr, $ah:expr, $iw:expr, $ih:expr, $sf:expr, $alignment:expr, $ex:expr, $ey:expr) => {
        #[test]
        fn $name() {
            let area = bounds($ax, $ay, $aw, $ah);
            let actual = only_rect(
                area,
                area,
                image($iw, $ih),
                $sf,
                BackgroundImageMode::Plain,
                $alignment,
            );
            assert_eq!(actual, bounds($ex, $ey, $iw as f32, $ih as f32));
        }
    };
}

plain_rect_case!(
    plain_origin_top_left,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::TopLeft,
    0.,
    0.
);
plain_rect_case!(
    plain_origin_top_center,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::TopCenter,
    400.,
    0.
);
plain_rect_case!(
    plain_origin_top_right,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::TopRight,
    800.,
    0.
);
plain_rect_case!(
    plain_origin_center_left,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::CenterLeft,
    0.,
    350.
);
plain_rect_case!(
    plain_origin_center,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::Center,
    400.,
    350.
);
plain_rect_case!(
    plain_origin_center_right,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::CenterRight,
    800.,
    350.
);
plain_rect_case!(
    plain_origin_bottom_left,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::BottomLeft,
    0.,
    700.
);
plain_rect_case!(
    plain_origin_bottom_center,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::BottomCenter,
    400.,
    700.
);
plain_rect_case!(
    plain_origin_bottom_right,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::BottomRight,
    800.,
    700.
);

plain_rect_case!(
    plain_offset_top_left,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::TopLeft,
    50.,
    60.
);
plain_rect_case!(
    plain_offset_top_center,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::TopCenter,
    310.,
    60.
);
plain_rect_case!(
    plain_offset_top_right,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::TopRight,
    570.,
    60.
);
plain_rect_case!(
    plain_offset_center_left,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::CenterLeft,
    50.,
    260.
);
plain_rect_case!(
    plain_offset_center,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::Center,
    310.,
    260.
);
plain_rect_case!(
    plain_offset_center_right,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::CenterRight,
    570.,
    260.
);
plain_rect_case!(
    plain_offset_bottom_left,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomLeft,
    50.,
    460.
);
plain_rect_case!(
    plain_offset_bottom_center,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomCenter,
    310.,
    460.
);
plain_rect_case!(
    plain_offset_bottom_right,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomRight,
    570.,
    460.
);

plain_rect_case!(
    plain_large_top_left,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::TopLeft,
    100.,
    50.
);
plain_rect_case!(
    plain_large_top_center,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::TopCenter,
    -200.,
    50.
);
plain_rect_case!(
    plain_large_top_right,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::TopRight,
    -500.,
    50.
);
plain_rect_case!(
    plain_large_center_left,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::CenterLeft,
    100.,
    -150.
);
plain_rect_case!(
    plain_large_center,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::Center,
    -200.,
    -150.
);
plain_rect_case!(
    plain_large_center_right,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::CenterRight,
    -500.,
    -150.
);
plain_rect_case!(
    plain_large_bottom_left,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::BottomLeft,
    100.,
    -350.
);
plain_rect_case!(
    plain_large_bottom_center,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::BottomCenter,
    -200.,
    -350.
);
plain_rect_case!(
    plain_large_bottom_right,
    100.,
    50.,
    400.,
    300.,
    1000,
    700,
    1.,
    BackgroundImageAlignment::BottomRight,
    -500.,
    -350.
);

plain_rect_case!(
    plain_retina_top_left,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::TopLeft,
    10.,
    20.
);
plain_rect_case!(
    plain_retina_top_center,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::TopCenter,
    260.,
    20.
);
plain_rect_case!(
    plain_retina_top_right,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::TopRight,
    510.,
    20.
);
plain_rect_case!(
    plain_retina_center_left,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::CenterLeft,
    10.,
    220.
);
plain_rect_case!(
    plain_retina_center,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::Center,
    260.,
    220.
);
plain_rect_case!(
    plain_retina_center_right,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::CenterRight,
    510.,
    220.
);
plain_rect_case!(
    plain_retina_bottom_left,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::BottomLeft,
    10.,
    420.
);
plain_rect_case!(
    plain_retina_bottom_center,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::BottomCenter,
    260.,
    420.
);
plain_rect_case!(
    plain_retina_bottom_right,
    10.,
    20.,
    800.,
    600.,
    300,
    200,
    2.,
    BackgroundImageAlignment::BottomRight,
    510.,
    420.
);

#[test]
fn plain_odd_image_and_area_still_center_on_integer_pixels() {
    let area = bounds(0., 0., 1001., 801.);
    let actual = only_rect(
        area,
        area,
        image(201, 101),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::Center,
    );
    assert_eq!(actual, bounds(400., 350., 201., 101.));
}

#[test]
fn plain_snaps_centered_origin_at_retina_scale() {
    let area = bounds(0., 0., 101., 81.);
    let actual = only_rect(
        area,
        area,
        image(200, 100),
        2.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::Center,
    );
    let x = (f32::from(actual.origin.x) * 2.).round() / 2.;
    let y = (f32::from(actual.origin.y) * 2.).round() / 2.;
    assert_eq!(f32::from(actual.origin.x), x);
    assert_eq!(f32::from(actual.origin.y), y);
}

#[test]
fn plain_snaps_centered_origin_at_one_and_a_half_scale() {
    let area = bounds(0., 0., 101., 81.);
    let actual = only_rect(
        area,
        area,
        image(200, 100),
        1.5,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::Center,
    );
    let x = (f32::from(actual.origin.x) * 1.5).round() / 1.5;
    let y = (f32::from(actual.origin.y) * 1.5).round() / 1.5;
    assert!((f32::from(actual.origin.x) - x).abs() < 1e-4);
    assert!((f32::from(actual.origin.y) - y).abs() < 1e-4);
}

#[test]
fn plain_visible_crop_excludes_offscreen_image() {
    let area = bounds(0., 0., 1000., 800.);
    let visible = bounds(900., 700., 50., 50.);
    let rects = rects_for(
        area,
        visible,
        image(100, 100),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::TopLeft,
    );
    assert!(rects.is_empty());
}

#[test]
fn plain_visible_crop_includes_overlapping_image() {
    let area = bounds(0., 0., 1000., 800.);
    let visible = bounds(900., 700., 50., 50.);
    let rects = rects_for(
        area,
        visible,
        image(100, 100),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::BottomRight,
    );
    assert_eq!(rects.as_slice(), &[bounds(900., 700., 100., 100.)]);
}

#[test]
fn plain_visible_bounds_are_intersected_with_the_area_before_culling() {
    let area = bounds(0., 0., 500., 500.);
    let visible = bounds(-500., -500., 1000., 1000.);
    let rects = rects_for(
        area,
        visible,
        image(100, 100),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::TopLeft,
    );
    assert_eq!(rects.as_slice(), &[bounds(0., 0., 100., 100.)]);
}

macro_rules! scale_rect_case {
    ($name:ident, $iw:expr, $ih:expr, $alignment:expr, $ew:expr, $eh:expr, $ex:expr, $ey:expr) => {
        #[test]
        fn $name() {
            let area = bounds(0., 0., 1000., 800.);
            let actual = only_rect(
                area,
                area,
                image($iw, $ih),
                1.,
                BackgroundImageMode::Scale,
                $alignment,
            );
            assert_eq!(actual, bounds($ex, $ey, $ew, $eh));
        }
    };
}

scale_rect_case!(
    scale_wide_top_left,
    400,
    100,
    BackgroundImageAlignment::TopLeft,
    3200.,
    800.,
    0.,
    0.
);
scale_rect_case!(
    scale_wide_top_center,
    400,
    100,
    BackgroundImageAlignment::TopCenter,
    3200.,
    800.,
    -1100.,
    0.
);
scale_rect_case!(
    scale_wide_top_right,
    400,
    100,
    BackgroundImageAlignment::TopRight,
    3200.,
    800.,
    -2200.,
    0.
);
scale_rect_case!(
    scale_wide_center_left,
    400,
    100,
    BackgroundImageAlignment::CenterLeft,
    3200.,
    800.,
    0.,
    0.
);
scale_rect_case!(
    scale_wide_center,
    400,
    100,
    BackgroundImageAlignment::Center,
    3200.,
    800.,
    -1100.,
    0.
);
scale_rect_case!(
    scale_wide_center_right,
    400,
    100,
    BackgroundImageAlignment::CenterRight,
    3200.,
    800.,
    -2200.,
    0.
);
scale_rect_case!(
    scale_wide_bottom_left,
    400,
    100,
    BackgroundImageAlignment::BottomLeft,
    3200.,
    800.,
    0.,
    0.
);
scale_rect_case!(
    scale_wide_bottom_center,
    400,
    100,
    BackgroundImageAlignment::BottomCenter,
    3200.,
    800.,
    -1100.,
    0.
);
scale_rect_case!(
    scale_wide_bottom_right,
    400,
    100,
    BackgroundImageAlignment::BottomRight,
    3200.,
    800.,
    -2200.,
    0.
);

scale_rect_case!(
    scale_tall_top_left,
    100,
    400,
    BackgroundImageAlignment::TopLeft,
    1000.,
    4000.,
    0.,
    0.
);
scale_rect_case!(
    scale_tall_top_center,
    100,
    400,
    BackgroundImageAlignment::TopCenter,
    1000.,
    4000.,
    0.,
    0.
);
scale_rect_case!(
    scale_tall_top_right,
    100,
    400,
    BackgroundImageAlignment::TopRight,
    1000.,
    4000.,
    0.,
    0.
);
scale_rect_case!(
    scale_tall_center_left,
    100,
    400,
    BackgroundImageAlignment::CenterLeft,
    1000.,
    4000.,
    0.,
    -1600.
);
scale_rect_case!(
    scale_tall_center,
    100,
    400,
    BackgroundImageAlignment::Center,
    1000.,
    4000.,
    0.,
    -1600.
);
scale_rect_case!(
    scale_tall_center_right,
    100,
    400,
    BackgroundImageAlignment::CenterRight,
    1000.,
    4000.,
    0.,
    -1600.
);
scale_rect_case!(
    scale_tall_bottom_left,
    100,
    400,
    BackgroundImageAlignment::BottomLeft,
    1000.,
    4000.,
    0.,
    -3200.
);
scale_rect_case!(
    scale_tall_bottom_center,
    100,
    400,
    BackgroundImageAlignment::BottomCenter,
    1000.,
    4000.,
    0.,
    -3200.
);
scale_rect_case!(
    scale_tall_bottom_right,
    100,
    400,
    BackgroundImageAlignment::BottomRight,
    1000.,
    4000.,
    0.,
    -3200.
);

#[test]
fn scale_offset_tall_image_top_left() {
    let area = bounds(60., 40., 300., 500.);
    assert_eq!(
        only_rect(
            area,
            area,
            image(100, 400),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::TopLeft
        ),
        bounds(60., 40., 300., 1200.)
    );
}

#[test]
fn scale_offset_tall_image_center() {
    let area = bounds(60., 40., 300., 500.);
    assert_eq!(
        only_rect(
            area,
            area,
            image(100, 400),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::Center
        ),
        bounds(60., -310., 300., 1200.)
    );
}

#[test]
fn scale_offset_tall_image_bottom_right() {
    let area = bounds(60., 40., 300., 500.);
    assert_eq!(
        only_rect(
            area,
            area,
            image(100, 400),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::BottomRight
        ),
        bounds(60., -660., 300., 1200.)
    );
}

#[test]
fn scale_uses_the_larger_axis_for_a_square_image() {
    let area = bounds(0., 0., 300., 500.);
    assert_eq!(
        only_rect(
            area,
            area,
            image(100, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::Center
        ),
        bounds(-100., 0., 500., 500.)
    );
}

#[test]
fn scale_image_larger_than_area_still_covers() {
    let area = bounds(10., 20., 100., 100.);
    assert_eq!(
        only_rect(
            area,
            area,
            image(200, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::TopLeft
        ),
        bounds(10., 20., 200., 100.)
    );
    assert_eq!(
        only_rect(
            area,
            area,
            image(200, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::TopRight
        ),
        bounds(-90., 20., 200., 100.)
    );
}

#[test]
fn scale_visible_crop_excludes_offscreen_cover() {
    let area = bounds(0., 0., 1000., 800.);
    let visible = bounds(-2000., -2000., 100., 100.);
    assert!(
        rects_for(
            area,
            visible,
            image(400, 100),
            1.,
            BackgroundImageMode::Scale,
            BackgroundImageAlignment::Center
        )
        .is_empty()
    );
}

#[test]
fn scale_snaps_a_fractional_cover_origin() {
    let area = bounds(0., 0., 100., 100.);
    let actual = only_rect(
        area,
        area,
        image(300, 100),
        2.,
        BackgroundImageMode::Scale,
        BackgroundImageAlignment::Center,
    );
    assert_eq!(actual.size, size(px(300.), px(100.)));
    assert_eq!((f32::from(actual.origin.x) * 2.).fract(), 0.);
}

macro_rules! tile_case {
    ($name:ident, $ax:expr, $ay:expr, $aw:expr, $ah:expr, $iw:expr, $ih:expr, $sf:expr, $alignment:expr, $len:expr, $first_x:expr, $first_y:expr, $last_x:expr, $last_y:expr) => {
        #[test]
        fn $name() {
            let area = bounds($ax, $ay, $aw, $ah);
            let rects = rects_for(
                area,
                area,
                image($iw, $ih),
                $sf,
                BackgroundImageMode::Tile,
                $alignment,
            );
            assert_eq!(rects.len(), $len);
            assert_eq!(
                rects.first().copied(),
                Some(bounds($first_x, $first_y, $iw as f32, $ih as f32))
            );
            assert_eq!(
                rects.last().copied(),
                Some(bounds($last_x, $last_y, $iw as f32, $ih as f32))
            );
        }
    };
}

tile_case!(
    tile_top_left_200x100,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    1.,
    BackgroundImageAlignment::TopLeft,
    40,
    0.,
    0.,
    800.,
    700.
);
tile_case!(
    tile_top_left_200x100_retina,
    0.,
    0.,
    1000.,
    800.,
    200,
    100,
    2.,
    BackgroundImageAlignment::TopLeft,
    40,
    0.,
    0.,
    800.,
    700.
);
tile_case!(
    tile_top_left_300x300,
    0.,
    0.,
    1000.,
    800.,
    300,
    300,
    1.,
    BackgroundImageAlignment::TopLeft,
    12,
    0.,
    0.,
    900.,
    600.
);
tile_case!(
    tile_center_300x300,
    0.,
    0.,
    1000.,
    800.,
    300,
    300,
    1.,
    BackgroundImageAlignment::Center,
    15,
    -250.,
    -50.,
    950.,
    550.
);
tile_case!(
    tile_bottom_right_300x300,
    0.,
    0.,
    1000.,
    800.,
    300,
    300,
    1.,
    BackgroundImageAlignment::BottomRight,
    12,
    -200.,
    -100.,
    700.,
    500.
);
tile_case!(
    tile_top_center_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::TopCenter,
    42,
    -50.,
    60.,
    670.,
    460.
);
tile_case!(
    tile_offset_top_left,
    100.,
    50.,
    400.,
    300.,
    100,
    100,
    1.,
    BackgroundImageAlignment::TopLeft,
    12,
    100.,
    50.,
    400.,
    250.
);
tile_case!(
    tile_center_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::Center,
    49,
    -50.,
    20.,
    670.,
    500.
);
tile_case!(
    tile_bottom_left_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomLeft,
    36,
    50.,
    60.,
    650.,
    460.
);
tile_case!(
    tile_bottom_center_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomCenter,
    42,
    -50.,
    60.,
    670.,
    460.
);
tile_case!(
    tile_bottom_right_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::BottomRight,
    36,
    -30.,
    60.,
    570.,
    460.
);
tile_case!(
    tile_center_left_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::CenterLeft,
    42,
    50.,
    20.,
    650.,
    500.
);
tile_case!(
    tile_center_right_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::CenterRight,
    42,
    -30.,
    20.,
    570.,
    500.
);
tile_case!(
    tile_top_right_offset,
    50.,
    60.,
    640.,
    480.,
    120,
    80,
    1.,
    BackgroundImageAlignment::TopRight,
    36,
    -30.,
    60.,
    570.,
    460.
);
tile_case!(
    tile_image_larger_than_area,
    0.,
    0.,
    1000.,
    800.,
    1200,
    900,
    1.,
    BackgroundImageAlignment::TopLeft,
    1,
    0.,
    0.,
    0.,
    0.
);
tile_case!(
    tile_small_image,
    0.,
    0.,
    200.,
    100.,
    50,
    50,
    1.,
    BackgroundImageAlignment::TopLeft,
    8,
    0.,
    0.,
    150.,
    50.
);
tile_case!(
    tile_square_tiny_area,
    0.,
    0.,
    10.,
    10.,
    10,
    10,
    1.,
    BackgroundImageAlignment::TopLeft,
    1,
    0.,
    0.,
    0.,
    0.
);

#[test]
fn tile_visible_crop_returns_only_touching_tiles() {
    let area = bounds(0., 0., 1000., 800.);
    let visible = bounds(350., 0., 300., 100.);
    let rects = rects_for(
        area,
        visible,
        image(300, 300),
        1.,
        BackgroundImageMode::Tile,
        BackgroundImageAlignment::TopLeft,
    );
    assert_eq!(
        rects.as_slice(),
        &[bounds(300., 0., 300., 300.), bounds(600., 0., 300., 300.)]
    );
}

#[test]
fn tile_offset_visible_crop_returns_only_touching_tiles() {
    let area = bounds(100., 100., 600., 600.);
    let visible = bounds(300., 300., 200., 200.);
    let rects = rects_for(
        area,
        visible,
        image(100, 100),
        1.,
        BackgroundImageMode::Tile,
        BackgroundImageAlignment::TopLeft,
    );
    assert_eq!(
        rects.as_slice(),
        &[
            bounds(300., 300., 100., 100.),
            bounds(400., 300., 100., 100.),
            bounds(300., 400., 100., 100.),
            bounds(400., 400., 100., 100.),
        ]
    );
}

#[test]
fn tile_visible_crop_outside_area_is_empty() {
    let area = bounds(0., 0., 1000., 800.);
    let visible = bounds(2000., 2000., 100., 100.);
    assert!(
        rects_for(
            area,
            visible,
            image(100, 100),
            1.,
            BackgroundImageMode::Tile,
            BackgroundImageAlignment::Center
        )
        .is_empty()
    );
}

#[test]
fn tile_grid_origins_are_spaced_by_the_image_size() {
    let area = bounds(0., 0., 1000., 800.);
    let rects = rects_for(
        area,
        area,
        image(300, 300),
        2.,
        BackgroundImageMode::Tile,
        BackgroundImageAlignment::Center,
    );
    for rect in &rects {
        let dx = (f32::from(rect.origin.x) + 250.) / 300.;
        let dy = (f32::from(rect.origin.y) + 50.) / 300.;
        assert!((dx - dx.round()).abs() < 1e-4);
        assert!((dy - dy.round()).abs() < 1e-4);
    }
}

#[test]
fn tile_covers_every_visible_point() {
    let area = bounds(0., 0., 500., 400.);
    let rects = rects_for(
        area,
        area,
        image(200, 150),
        1.,
        BackgroundImageMode::Tile,
        BackgroundImageAlignment::Center,
    );
    for point_x in [0., 99., 100., 250., 499.] {
        for point_y in [0., 74., 75., 200., 399.] {
            let point = point(px(point_x), px(point_y));
            assert!(
                rects.iter().any(|rect| rect.contains(&point)),
                "missing tile coverage at {point:?}"
            );
        }
    }
}

macro_rules! empty_rects_case {
    ($name:ident, $area:expr, $visible:expr, $iw:expr, $ih:expr, $sf:expr, $mode:expr, $alignment:expr) => {
        #[test]
        fn $name() {
            assert!(
                background_image_rects($area, $visible, image($iw, $ih), $sf, $mode, $alignment)
                    .is_empty()
            );
        }
    };
}

empty_rects_case!(
    empty_image_width_zero,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    0,
    100,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_image_height_zero,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    100,
    0,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_image_negative_width,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    -100,
    100,
    1.,
    BackgroundImageMode::Scale,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_image_negative_height,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    100,
    -100,
    1.,
    BackgroundImageMode::Tile,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_scale_factor_zero,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    0.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_scale_factor_negative,
    bounds(0., 0., 100., 100.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    -2.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_area_width_zero,
    bounds(0., 0., 0., 100.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_area_zero_width,
    bounds(0., 0., 0., 100.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    1.,
    BackgroundImageMode::Scale,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_area_zero_height,
    bounds(0., 0., 100., 0.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    1.,
    BackgroundImageMode::Tile,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_area_negative_width,
    bounds(0., 0., -10., 100.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_area_negative_height,
    bounds(0., 0., 100., -10.),
    bounds(0., 0., 100., 100.),
    100,
    100,
    1.,
    BackgroundImageMode::Scale,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_visible_zero_width,
    bounds(0., 0., 100., 100.),
    bounds(10., 10., 0., 10.),
    100,
    100,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_visible_zero_height,
    bounds(0., 0., 100., 100.),
    bounds(10., 10., 10., 0.),
    100,
    100,
    1.,
    BackgroundImageMode::Plain,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_visible_before_area,
    bounds(0., 0., 100., 100.),
    bounds(-50., -50., 20., 20.),
    100,
    100,
    1.,
    BackgroundImageMode::Scale,
    BackgroundImageAlignment::Center
);
empty_rects_case!(
    empty_visible_after_area,
    bounds(0., 0., 100., 100.),
    bounds(150., 150., 20., 20.),
    100,
    100,
    1.,
    BackgroundImageMode::Tile,
    BackgroundImageAlignment::Center
);

#[test]
fn every_alignment_yields_at_most_one_rect_in_plain_and_scale_modes() {
    for alignment in ALL_ALIGNMENTS {
        for mode in [BackgroundImageMode::Plain, BackgroundImageMode::Scale] {
            let rects = rects_for(
                bounds(0., 0., 640., 480.),
                bounds(0., 0., 640., 480.),
                image(200, 150),
                1.,
                mode,
                alignment,
            );
            assert_eq!(rects.len(), 1, "{mode:?} {alignment:?}");
        }
    }
}

#[test]
fn every_alignment_tiles_with_positive_image_size() {
    for alignment in ALL_ALIGNMENTS {
        let rects = rects_for(
            bounds(0., 0., 640., 480.),
            bounds(0., 0., 640., 480.),
            image(120, 80),
            1.,
            BackgroundImageMode::Tile,
            alignment,
        );
        assert!(!rects.is_empty(), "{alignment:?}");
        assert!(
            rects
                .iter()
                .all(|rect| rect.size == size(px(120.), px(80.))),
            "{alignment:?}"
        );
    }
}

#[test]
fn tile_and_plain_use_the_same_natural_image_size_at_every_scale() {
    for scale in [1., 1.25, 1.5, 2., 3.] {
        for image_size in [image(120, 80), image(201, 101), image(333, 222)] {
            let area = bounds(0., 0., 1000., 800.);
            let plain = rects_for(
                area,
                area,
                image_size,
                scale,
                BackgroundImageMode::Plain,
                BackgroundImageAlignment::TopLeft,
            );
            let tile = rects_for(
                area,
                area,
                image_size,
                scale,
                BackgroundImageMode::Tile,
                BackgroundImageAlignment::TopLeft,
            );
            assert_eq!(plain[0].size, tile[0].size);
            assert_eq!(
                tile[0].size,
                size(
                    px(image_size.width.0 as f32),
                    px(image_size.height.0 as f32)
                )
            );
        }
    }
}
