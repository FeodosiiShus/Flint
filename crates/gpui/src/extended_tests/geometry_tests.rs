#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2180 lines")
)]
use crate::{
    AbsoluteLength, Along, Anchor, Axis, Bounds, Corners, DefiniteLength, DevicePixels, Edges,
    Half, IsZero, Length, Percentage, Pixels, Point, Radians, Rems, ScaledPixels, Size, auto,
    bounds, percentage, phi, point, px, radians, relative, rems, size,
};

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected {expected}, got {actual}"
    );
}

fn close_f64(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

fn rect_px(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

macro_rules! point_add_tests {
    ($($name:ident: ($ax:expr, $ay:expr) + ($bx:expr, $by:expr) = ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            let b = point(px($bx), px($by));
            assert_eq!(a + b, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_sub_tests {
    ($($name:ident: ($ax:expr, $ay:expr) - ($bx:expr, $by:expr) = ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            let b = point(px($bx), px($by));
            assert_eq!(a - b, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_mul_tests {
    ($($name:ident: ($ax:expr, $ay:expr) * $factor:expr => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            assert_eq!(a * $factor, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_div_tests {
    ($($name:ident: ($ax:expr, $ay:expr) / $factor:expr => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            assert_eq!(a / $factor, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_neg_tests {
    ($($name:ident: ($ax:expr, $ay:expr) => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            assert_eq!(-a, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_map_tests {
    ($($name:ident: ($ax:expr, $ay:expr) * $factor:expr => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point($ax, $ay);
            assert_eq!(a.map(|v| v * $factor), point($ex, $ey));
        })*
    };
}

macro_rules! point_relative_tests {
    ($($name:ident: ($ax:expr, $ay:expr) - ($ox:expr, $oy:expr) = ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            let o = point(px($ox), px($oy));
            assert_eq!(a.relative_to(&o), point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_clamp_tests {
    ($($name:ident: $ax:expr, $ay:expr => ($minx:expr, $miny:expr)..($maxx:expr, $maxy:expr) = ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let p = point(px($ax), px($ay));
            let min = point(px($minx), px($miny));
            let max = point(px($maxx), px($maxy));
            assert_eq!(p.clamp(&min, &max), point(px($ex), px($ey)));
        })*
    };
}

macro_rules! point_max_min_tests {
    ($($name:ident: $ax:expr, $ay:expr => $bx:expr, $by:expr => max ($mxx:expr, $mxy:expr), min ($mnx:expr, $mny:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = point(px($ax), px($ay));
            let b = point(px($bx), px($by));
            assert_eq!(a.max(&b), point(px($mxx), px($mxy)));
            assert_eq!(a.min(&b), point(px($mnx), px($mny)));
        })*
    };
}

macro_rules! point_magnitude_tests {
    ($($name:ident: ($x:expr, $y:expr) => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let p = point(px($x), px($y));
            close_f64(p.magnitude(), $expected);
        })*
    };
}

macro_rules! point_scale_tests {
    ($($name:ident: ($x:expr, $y:expr) * $factor:expr => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let p = point(px($x), px($y)).scale($factor);
            assert_eq!(p, point(ScaledPixels::from($ex), ScaledPixels::from($ey)));
        })*
    };
}

macro_rules! point_display_tests {
    ($($name:ident: $x:expr, $y:expr => $expected:literal;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(format!("{}", point(px($x), px($y))), $expected);
        })*
    };
}

point_add_tests! {
    point_add_positive: (1.0, 2.0) + (3.0, 4.0) = (4.0, 6.0);
    point_add_negative: (-1.5, -2.5) + (0.5, 1.0) = (-1.0, -1.5);
    point_add_zero: (7.25, 8.75) + (0.0, 0.0) = (7.25, 8.75);
    point_add_binary_fractions: (0.125, 0.25) + (0.25, 0.5) = (0.375, 0.75);
    point_add_large: (100000.0, 200000.0) + (1.0, 2.0) = (100001.0, 200002.0);
    point_add_fractional: (0.25, 0.5) + (0.125, 0.125) = (0.375, 0.625);
    point_add_mixed_sign: (-10.0, 5.0) + (10.0, -5.0) = (0.0, 0.0);
}

point_sub_tests! {
    point_sub_positive: (5.0, 7.0) - (2.0, 3.0) = (3.0, 4.0);
    point_sub_negative: (-1.5, -2.5) - (-0.5, -1.0) = (-1.0, -1.5);
    point_sub_to_zero: (7.25, 8.75) - (7.25, 8.75) = (0.0, 0.0);
    point_sub_floor_exact: (10.0, 10.0) - (15.0, 4.0) = (-5.0, 6.0);
    point_sub_large: (100000.0, 200000.0) - (99999.0, 199998.0) = (1.0, 2.0);
    point_sub_fractional: (0.75, 0.5) - (0.25, 0.125) = (0.5, 0.375);
}

point_mul_tests! {
    point_mul_by_two: (3.0, 4.0) * 2.0 => (6.0, 8.0);
    point_mul_by_zero: (3.0, 4.0) * 0.0 => (0.0, 0.0);
    point_mul_by_negative: (3.0, -4.0) * -1.5 => (-4.5, 6.0);
    point_mul_by_fraction: (10.0, 20.0) * 0.25 => (2.5, 5.0);
    point_mul_by_one: (-7.5, 8.25) * 1.0 => (-7.5, 8.25);
    point_mul_large: (1000.0, 2000.0) * 1000.0 => (1000000.0, 2000000.0);
}

point_div_tests! {
    point_div_by_two: (6.0, 8.0) / 2.0 => (3.0, 4.0);
    point_div_by_negative: (6.0, -8.0) / -2.0 => (-3.0, 4.0);
    point_div_by_fraction: (10.0, 20.0) / 0.5 => (20.0, 40.0);
    point_div_by_one: (-7.5, 8.25) / 1.0 => (-7.5, 8.25);
    point_div_by_four: (1.0, 3.0) / 4.0 => (0.25, 0.75);
}

point_neg_tests! {
    point_neg_positive: (3.0, 4.0) => (-3.0, -4.0);
    point_neg_negative: (-3.0, -4.0) => (3.0, 4.0);
    point_neg_zero: (0.0, 0.0) => (0.0, 0.0);
    point_neg_mixed: (2.5, -7.25) => (-2.5, 7.25);
}

point_map_tests! {
    point_map_double: (3, 4) * 2 => (6, 8);
    point_map_triple: (-5, 6) * 3 => (-15, 18);
    point_map_identity: (11, 12) * 1 => (11, 12);
    point_map_zero: (11, 12) * 0 => (0, 0);
    point_map_negative: (4, -9) * -4 => (-16, 36);
}

point_relative_tests! {
    point_relative_positive: (10.0, 20.0) - (3.0, 4.0) = (7.0, 16.0);
    point_relative_negative: (3.0, 4.0) - (10.0, 20.0) = (-7.0, -16.0);
    point_relative_same: (5.5, 6.5) - (5.5, 6.5) = (0.0, 0.0);
    point_relative_origin: (-1.0, 2.0) - (0.0, 0.0) = (-1.0, 2.0);
    point_relative_fractional: (0.75, 0.25) - (0.5, 0.125) = (0.25, 0.125);
}

point_clamp_tests! {
    point_clamp_inside: 5.0, 6.0 => (0.0, 0.0)..(10.0, 10.0) = (5.0, 6.0);
    point_clamp_low: -5.0, -6.0 => (0.0, 0.0)..(10.0, 10.0) = (0.0, 0.0);
    point_clamp_high: 15.0, 16.0 => (0.0, 0.0)..(10.0, 10.0) = (10.0, 10.0);
    point_clamp_mixed: 15.0, -2.0 => (0.0, 0.0)..(10.0, 10.0) = (10.0, 0.0);
    point_clamp_negative_range: -20.0, 20.0 => (-10.0, -10.0)..(-1.0, 1.0) = (-10.0, 1.0);
    point_clamp_on_boundary: 0.0, 10.0 => (0.0, 0.0)..(10.0, 10.0) = (0.0, 10.0);
}

point_max_min_tests! {
    point_max_min_cross: 3.0, 7.0 => 5.0, 2.0 => max (5.0, 7.0), min (3.0, 2.0);
    point_max_min_equal: 4.0, 4.0 => 4.0, 4.0 => max (4.0, 4.0), min (4.0, 4.0);
    point_max_min_negative: -1.0, -5.0 => -3.0, -2.0 => max (-1.0, -2.0), min (-3.0, -5.0);
    point_max_min_nested: 1.0, 10.0 => 10.0, 1.0 => max (10.0, 10.0), min (1.0, 1.0);
    point_max_min_zero: 0.0, 0.0 => 1.0, -1.0 => max (1.0, 0.0), min (0.0, -1.0);
}

point_magnitude_tests! {
    point_magnitude_3_4: (3.0, 4.0) => 5.0;
    point_magnitude_origin: (0.0, 0.0) => 0.0;
    point_magnitude_5_12: (5.0, 12.0) => 13.0;
    point_magnitude_negative: (-3.0, -4.0) => 5.0;
    point_magnitude_axis: (7.0, 0.0) => 7.0;
    point_magnitude_unit: (1.0, 1.0) => std::f64::consts::SQRT_2;
}

point_scale_tests! {
    point_scale_positive: (10.0, 20.0) * 2.0 => (20.0, 40.0);
    point_scale_zero: (10.0, 20.0) * 0.0 => (0.0, 0.0);
    point_scale_fraction: (10.0, 20.0) * 0.5 => (5.0, 10.0);
    point_scale_negative: (10.0, -20.0) * -2.0 => (-20.0, 40.0);
    point_scale_one: (-3.5, 4.5) * 1.0 => (-3.5, 4.5);
}

point_display_tests! {
    point_display_integers: 10.0, 20.0 => "(10px, 20px)";
    point_display_negative: -1.0, -2.0 => "(-1px, -2px)";
    point_display_zero: 0.0, 0.0 => "(0px, 0px)";
    point_display_fractional: 1.5, 2.25 => "(1.5px, 2.25px)";
}

#[test]
fn point_constructors_and_fields_are_consistent() {
    let by_function = point(3, 4);
    let by_new = Point::new(3, 4);
    let by_literal = Point { x: 3, y: 4 };
    assert_eq!(by_function, by_new);
    assert_eq!(by_new, by_literal);
    assert_eq!(by_function.x, 3);
    assert_eq!(by_function.y, 4);
}

#[test]
fn point_default_is_origin() {
    assert_eq!(Point::<i32>::default(), point(0, 0));
    assert_eq!(Point::<Pixels>::default(), point(px(0.), px(0.)));
}

#[test]
fn point_along_horizontal_returns_x() {
    let p = point(px(1.), px(2.));
    assert_eq!(p.along(Axis::Horizontal), px(1.));
}

#[test]
fn point_along_vertical_returns_y() {
    let p = point(px(1.), px(2.));
    assert_eq!(p.along(Axis::Vertical), px(2.));
}

#[test]
fn point_apply_along_horizontal_only_changes_x() {
    let p = point(px(1.), px(2.)).apply_along(Axis::Horizontal, |x| x + px(10.));
    assert_eq!(p, point(px(11.), px(2.)));
}

#[test]
fn point_apply_along_vertical_only_changes_y() {
    let p = point(px(1.), px(2.)).apply_along(Axis::Vertical, |y| y * 3.);
    assert_eq!(p, point(px(1.), px(6.)));
}

#[test]
fn point_apply_along_horizontal_receives_matching_value() {
    let mut seen = None;
    let mut p = point(9, 10);
    p = p.apply_along(Axis::Horizontal, |x| {
        seen = Some(x);
        x
    });
    assert_eq!(seen, Some(9));
    assert_eq!(p, point(9, 10));
}

#[test]
fn point_apply_along_vertical_receives_matching_value() {
    let mut seen = None;
    let mut p = point(9, 10);
    p = p.apply_along(Axis::Vertical, |y| {
        seen = Some(y);
        y
    });
    assert_eq!(seen, Some(10));
    assert_eq!(p, point(9, 10));
}

#[test]
fn point_mul_assign_scales_both_coordinates() {
    let mut p = point(px(3.), px(5.));
    p *= 2.0;
    assert_eq!(p, point(px(6.), px(10.)));
}

#[test]
fn point_add_assign_updates_both_coordinates() {
    let mut p = point(px(3.), px(5.));
    p += point(px(1.), px(2.));
    assert_eq!(p, point(px(4.), px(7.)));
}

#[test]
fn point_sub_assign_updates_both_coordinates() {
    let mut p = point(px(3.), px(5.));
    p -= point(px(1.), px(2.));
    assert_eq!(p, point(px(2.), px(3.)));
}

macro_rules! size_binary_tests {
    ($($name:ident: ($aw:expr, $ah:expr) $op:tt ($bw:expr, $bh:expr) = ($ew:expr, $eh:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = size($aw, $ah);
            let b = size($bw, $bh);
            assert_eq!(a $op b, size($ew, $eh));
        })*
    };
}

macro_rules! size_mul_scalar_tests {
    ($($name:ident: ($w:expr, $h:expr) * $factor:expr => ($ew:expr, $eh:expr);)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(size($w, $h) * $factor, size($ew, $eh));
        })*
    };
}

macro_rules! size_scale_tests {
    ($($name:ident: ($w:expr, $h:expr) * $factor:expr => ($ew:expr, $eh:expr);)*) => {
        $(#[test]
        fn $name() {
            let scaled = size(px($w), px($h)).scale($factor);
            assert_eq!(scaled, size(ScaledPixels::from($ew), ScaledPixels::from($eh)));
        })*
    };
}

macro_rules! size_max_min_tests {
    ($($name:ident: ($aw:expr, $ah:expr) vs ($bw:expr, $bh:expr) => max ($mxw:expr, $mxh:expr), min ($mnw:expr, $mnh:expr);)*) => {
        $(#[test]
        fn $name() {
            let a = size($aw, $ah);
            let b = size($bw, $bh);
            assert_eq!(a.max(&b), size($mxw, $mxh));
            assert_eq!(a.min(&b), size($mnw, $mnh));
        })*
    };
}

macro_rules! size_map_tests {
    ($($name:ident: ($w:expr, $h:expr) * $factor:expr => ($ew:expr, $eh:expr);)*) => {
        $(#[test]
        fn $name() {
            let s = size($w, $h).map(|v| v * $factor);
            assert_eq!(s, size($ew, $eh));
        })*
    };
}

macro_rules! size_center_tests {
    ($($name:ident: $w:expr, $h:expr => ($x:expr, $y:expr);)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(size($w, $h).center(), point($x, $y));
        })*
    };
}

size_binary_tests! {
    size_add_positive: (10, 20) + (5, 6) = (15, 26);
    size_add_negative: (-10, -20) + (10, 20) = (0, 0);
    size_sub_positive: (10, 20) - (5, 6) = (5, 14);
    size_sub_negative: (5, 6) - (10, 20) = (-5, -14);
    size_add_large: (1000, 2000) + (3000, 4000) = (4000, 6000);
}

size_mul_scalar_tests! {
    size_mul_two: (10, 20) * 2 => (20, 40);
    size_mul_zero: (10, 20) * 0 => (0, 0);
    size_mul_negative: (10, -20) * -2 => (-20, 40);
    size_mul_one: (7, 8) * 1 => (7, 8);
}

size_scale_tests! {
    size_scale_two: (10.0, 20.0) * 2.0 => (20.0, 40.0);
    size_scale_half: (10.0, 20.0) * 0.5 => (5.0, 10.0);
    size_scale_negative: (10.0, -20.0) * -1.5 => (-15.0, 30.0);
    size_scale_zero: (10.0, 20.0) * 0.0 => (0.0, 0.0);
}

size_max_min_tests! {
    size_max_min_cross: (30, 40) vs (50, 20) => max (50, 40), min (30, 20);
    size_max_min_equal: (10, 10) vs (10, 10) => max (10, 10), min (10, 10);
    size_max_min_negative: (-10, -20) vs (-30, -5) => max (-10, -5), min (-30, -20);
}

size_map_tests! {
    size_map_double: (3, 4) * 2 => (6, 8);
    size_map_scale: (5, 6) * 10 => (50, 60);
    size_map_zero: (5, 6) * 0 => (0, 0);
    size_map_negative: (5, -6) * -3 => (-15, 18);
}

size_center_tests! {
    size_center_even: 10, 20 => (5, 10);
    size_center_zero: 0, 0 => (0, 0);
    size_center_odd_truncates: 5, 7 => (2, 3);
    size_center_negative: -10, -20 => (-5, -10);
}

#[test]
fn size_constructor_matches_free_function() {
    assert_eq!(Size::new(12, 34), size(12, 34));
    assert_eq!(size(12, 34).width, 12);
    assert_eq!(size(12, 34).height, 34);
}

#[test]
fn size_default_is_zero() {
    assert_eq!(Size::<i32>::default(), size(0, 0));
    assert_eq!(Size::<Pixels>::default(), size(px(0.), px(0.)));
}

#[test]
fn size_along_horizontal_returns_width() {
    assert_eq!(size(px(5.), px(6.)).along(Axis::Horizontal), px(5.));
}

#[test]
fn size_along_vertical_returns_height() {
    assert_eq!(size(px(5.), px(6.)).along(Axis::Vertical), px(6.));
}

#[test]
fn size_apply_along_horizontal_changes_only_width() {
    let s = size(px(5.), px(6.)).apply_along(Axis::Horizontal, |w| w * 2.);
    assert_eq!(s, size(px(10.), px(6.)));
}

#[test]
fn size_apply_along_vertical_changes_only_height() {
    let s = size(px(5.), px(6.)).apply_along(Axis::Vertical, |h| h + px(4.));
    assert_eq!(s, size(px(5.), px(10.)));
}

#[test]
fn size_mul_assign_scales_both_dimensions() {
    let mut s = size(3, 4);
    s *= 5;
    assert_eq!(s, size(15, 20));
}

#[test]
fn size_display_format() {
    assert_eq!(format!("{}", size(10, 20)), "10 × 20");
}

#[test]
fn size_debug_format() {
    assert_eq!(format!("{:?}", size(10, 20)), "Size { 10 × 20 }");
}

#[test]
fn size_from_point_moves_x_to_width_and_y_to_height() {
    assert_eq!(Size::from(point(3, 4)), size(3, 4));
}

#[test]
fn point_from_size_moves_width_to_x_and_height_to_y() {
    assert_eq!(Point::from(size(3, 4)), point(3, 4));
}

#[test]
fn size_length_full_is_fraction_one() {
    let full = Size::<Length>::full();
    assert_eq!(full.width, Length::Definite(relative(1.0)));
    assert_eq!(full.height, Length::Definite(relative(1.0)));
}

#[test]
fn size_length_auto_is_auto() {
    let auto_size = Size::<Length>::auto();
    assert_eq!(auto_size.width, Length::Auto);
    assert_eq!(auto_size.height, Length::Auto);
}

#[test]
fn size_pixels_convert_to_definite_length() {
    let converted: Size<DefiniteLength> = size(px(10.), px(20.)).into();
    assert_eq!(
        converted,
        size(
            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(10.))),
            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(20.))),
        )
    );
}

#[test]
fn size_pixels_convert_to_absolute_length() {
    let converted: Size<AbsoluteLength> = size(px(10.), px(20.)).into();
    assert_eq!(
        converted,
        size(
            AbsoluteLength::Pixels(px(10.)),
            AbsoluteLength::Pixels(px(20.)),
        )
    );
}

#[test]
fn size_neg_negates_both_dimensions() {
    assert_eq!(-size(3, 4), size(-3, -4));
}

macro_rules! bounds_from_corners_tests {
    ($($name:ident: ($x1:expr, $y1:expr), ($x2:expr, $y2:expr) => ($x:expr, $y:expr), ($w:expr, $h:expr);)*) => {
        $(#[test]
        fn $name() {
            let b = Bounds::from_corners(point(px($x1), px($y1)), point(px($x2), px($y2)));
            assert_eq!(b, rect_px($x, $y, $w, $h));
        })*
    };
}

macro_rules! bounds_corner_tests {
    ($($name:ident: Anchor::$anchor:ident => ($x:expr, $y:expr);)*) => {
        $(#[test]
        fn $name() {
            let b = rect_px(10.0, 20.0, 100.0, 50.0);
            assert_eq!(b.corner(Anchor::$anchor), point(px($x), px($y)));
        })*
    };
}

macro_rules! bounds_anchor_size_tests {
    ($($name:ident: Anchor::$anchor:ident => ($x:expr, $y:expr);)*) => {
        $(#[test]
        fn $name() {
            let b = Bounds::from_anchor_and_size(
                Anchor::$anchor,
                point(px(100.0), px(200.0)),
                size(px(40.0), px(20.0)),
            );
            assert_eq!(b.origin, point(px($x), px($y)));
            assert_eq!(b.size, size(px(40.0), px(20.0)));
        })*
    };
}

macro_rules! bounds_contains_tests {
    ($($name:ident: $x:expr, $y:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let b = rect_px(10.0, 20.0, 100.0, 50.0);
            assert_eq!(b.contains(&point(px($x), px($y))), $expected);
        })*
    };
}

macro_rules! bounds_intersects_tests {
    ($($name:ident: ($ax:expr, $ay:expr, $aw:expr, $ah:expr) and ($bx:expr, $by:expr, $bw:expr, $bh:expr) => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let a = rect_px($ax, $ay, $aw, $ah);
            let b = rect_px($bx, $by, $bw, $bh);
            assert_eq!(a.intersects(&b), $expected);
            assert_eq!(b.intersects(&a), $expected);
        })*
    };
}

macro_rules! bounds_localize_tests {
    ($($name:ident: $x:expr, $y:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let b = rect_px(10.0, 20.0, 100.0, 50.0);
            assert_eq!(b.localize(&point(px($x), px($y))), $expected);
        })*
    };
}

bounds_from_corners_tests! {
    bounds_from_corners_origin: (0.0, 0.0), (10.0, 10.0) => (0.0, 0.0), (10.0, 10.0);
    bounds_from_corners_offset: (5.0, 7.0), (15.0, 27.0) => (5.0, 7.0), (10.0, 20.0);
    bounds_from_corners_negative: (-5.0, -7.0), (-1.0, -2.0) => (-5.0, -7.0), (4.0, 5.0);
    bounds_from_corners_inverted_x: (10.0, 0.0), (5.0, 10.0) => (10.0, 0.0), (-5.0, 10.0);
    bounds_from_corners_fractional: (0.25, 0.5), (0.75, 1.25) => (0.25, 0.5), (0.5, 0.75);
}

bounds_corner_tests! {
    bounds_corner_top_left: Anchor::TopLeft => (10.0, 20.0);
    bounds_corner_top_right: Anchor::TopRight => (110.0, 20.0);
    bounds_corner_bottom_left: Anchor::BottomLeft => (10.0, 70.0);
    bounds_corner_bottom_right: Anchor::BottomRight => (110.0, 70.0);
    bounds_corner_top_center: Anchor::TopCenter => (60.0, 20.0);
    bounds_corner_bottom_center: Anchor::BottomCenter => (60.0, 70.0);
    bounds_corner_left_center: Anchor::LeftCenter => (10.0, 45.0);
    bounds_corner_right_center: Anchor::RightCenter => (110.0, 45.0);
}

bounds_anchor_size_tests! {
    bounds_anchor_top_left: Anchor::TopLeft => (100.0, 200.0);
    bounds_anchor_top_right: Anchor::TopRight => (60.0, 200.0);
    bounds_anchor_bottom_left: Anchor::BottomLeft => (100.0, 180.0);
    bounds_anchor_bottom_right: Anchor::BottomRight => (60.0, 180.0);
    bounds_anchor_top_center: Anchor::TopCenter => (80.0, 200.0);
    bounds_anchor_bottom_center: Anchor::BottomCenter => (80.0, 180.0);
    bounds_anchor_left_center: Anchor::LeftCenter => (100.0, 190.0);
    bounds_anchor_right_center: Anchor::RightCenter => (60.0, 190.0);
}

bounds_contains_tests! {
    bounds_contains_origin: 10.0, 20.0 => true;
    bounds_contains_interior: 50.0, 40.0 => true;
    bounds_contains_near_right: 109.99, 40.0 => true;
    bounds_contains_near_bottom: 50.0, 69.99 => true;
    bounds_contains_right_exclusive: 110.0, 40.0 => false;
    bounds_contains_bottom_exclusive: 50.0, 70.0 => false;
    bounds_contains_left_outside: 9.99, 40.0 => false;
    bounds_contains_top_outside: 50.0, 19.99 => false;
    bounds_contains_far_outside: 1000.0, 1000.0 => false;
    bounds_contains_negative: -1.0, 0.0 => false;
}

bounds_intersects_tests! {
    bounds_intersects_overlap: (0.0, 0.0, 10.0, 10.0) and (5.0, 5.0, 10.0, 10.0) => true;
    bounds_intersects_contained: (0.0, 0.0, 100.0, 100.0) and (10.0, 10.0, 5.0, 5.0) => true;
    bounds_intersects_disjoint_x: (0.0, 0.0, 10.0, 10.0) and (20.0, 0.0, 10.0, 10.0) => false;
    bounds_intersects_disjoint_y: (0.0, 0.0, 10.0, 10.0) and (0.0, 20.0, 10.0, 10.0) => false;
    bounds_intersects_touching_x: (0.0, 0.0, 10.0, 10.0) and (10.0, 0.0, 10.0, 10.0) => false;
    bounds_intersects_touching_y: (0.0, 0.0, 10.0, 10.0) and (0.0, 10.0, 10.0, 10.0) => false;
    bounds_intersects_corner_touch: (0.0, 0.0, 10.0, 10.0) and (10.0, 10.0, 10.0, 10.0) => false;
    bounds_intersects_identical: (3.0, 4.0, 10.0, 10.0) and (3.0, 4.0, 10.0, 10.0) => true;
    bounds_intersects_negative: (-10.0, -10.0, 15.0, 15.0) and (-5.0, -5.0, 2.0, 2.0) => true;
}

bounds_localize_tests! {
    bounds_localize_origin: 10.0, 20.0 => Some(point(px(0.0), px(0.0)));
    bounds_localize_interior: 35.0, 55.0 => Some(point(px(25.0), px(35.0)));
    bounds_localize_near_edge: 109.5, 69.5 => Some(point(px(99.5), px(49.5)));
    bounds_localize_right_outside: 110.0, 20.0 => None;
    bounds_localize_bottom_outside: 10.0, 70.0 => None;
    bounds_localize_far_outside: 0.0, 0.0 => None;
}

#[test]
fn bounds_new_and_free_function_are_equal() {
    let b = Bounds::new(point(px(1.), px(2.)), size(px(3.), px(4.)));
    assert_eq!(b, bounds(point(px(1.), px(2.)), size(px(3.), px(4.))));
    assert_eq!(b.origin, point(px(1.), px(2.)));
    assert_eq!(b.size, size(px(3.), px(4.)));
}

#[test]
fn bounds_centered_at_uses_half_size() {
    let b = Bounds::centered_at(point(px(100.), px(50.)), size(px(20.), px(10.)));
    assert_eq!(b, rect_px(90.0, 45.0, 20.0, 10.0));
}

#[test]
fn bounds_center_is_half_width_and_height_from_origin() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).center(),
        point(px(60.), px(45.))
    );
}

#[test]
fn bounds_top_center_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).top_center(),
        point(px(60.), px(20.))
    );
}

#[test]
fn bounds_bottom_center_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).bottom_center(),
        point(px(60.), px(70.))
    );
}

#[test]
fn bounds_left_center_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).left_center(),
        point(px(10.), px(45.))
    );
}

#[test]
fn bounds_right_center_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).right_center(),
        point(px(110.), px(45.))
    );
}

#[test]
fn bounds_top_right_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).top_right(),
        point(px(110.), px(20.))
    );
}

#[test]
fn bounds_bottom_right_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).bottom_right(),
        point(px(110.), px(70.))
    );
}

#[test]
fn bounds_bottom_left_point() {
    assert_eq!(
        rect_px(10.0, 20.0, 100.0, 50.0).bottom_left(),
        point(px(10.), px(70.))
    );
}

#[test]
fn bounds_edge_accessors_match_origin_and_size() {
    let b = rect_px(10.0, 20.0, 100.0, 50.0);
    assert_eq!(b.top(), px(20.0));
    assert_eq!(b.bottom(), px(70.0));
    assert_eq!(b.left(), px(10.0));
    assert_eq!(b.right(), px(110.0));
}

#[test]
fn bounds_half_perimeter_is_width_plus_height() {
    assert_eq!(rect_px(10.0, 20.0, 100.0, 50.0).half_perimeter(), px(150.0));
}

#[test]
fn bounds_dilate_expands_origin_and_size() {
    let expanded = rect_px(10.0, 10.0, 10.0, 10.0).dilate(px(5.0));
    assert_eq!(expanded, rect_px(5.0, 5.0, 20.0, 20.0));
}

#[test]
fn bounds_inset_is_negated_dilation() {
    let shrunk = rect_px(10.0, 10.0, 20.0, 20.0).inset(px(5.0));
    assert_eq!(shrunk, rect_px(15.0, 15.0, 10.0, 10.0));
}

#[test]
fn bounds_extend_with_independent_edges() {
    let edges = Edges {
        top: px(1.0),
        right: px(2.0),
        bottom: px(3.0),
        left: px(4.0),
    };
    let extended = rect_px(10.0, 20.0, 30.0, 40.0).extend(edges);
    assert_eq!(extended, rect_px(6.0, 19.0, 36.0, 44.0));
}

#[test]
fn bounds_space_within_reports_all_four_insets() {
    let inner = rect_px(10.0, 20.0, 100.0, 50.0);
    let outer = rect_px(0.0, 5.0, 200.0, 200.0);
    assert_eq!(
        inner.space_within(&outer),
        Edges {
            top: px(15.0),
            right: px(90.0),
            bottom: px(135.0),
            left: px(10.0),
        }
    );
}

#[test]
fn bounds_intersect_overlapping_returns_overlap() {
    let a = rect_px(0.0, 0.0, 10.0, 10.0);
    let b = rect_px(5.0, 5.0, 10.0, 10.0);
    assert_eq!(a.intersect(&b), rect_px(5.0, 5.0, 5.0, 5.0));
}

#[test]
fn bounds_intersect_contained_returns_inner() {
    let outer = rect_px(0.0, 0.0, 100.0, 100.0);
    let inner = rect_px(10.0, 20.0, 30.0, 40.0);
    assert_eq!(outer.intersect(&inner), inner);
}

#[test]
fn bounds_intersect_disjoint_has_zero_size_at_max_origin() {
    let a = rect_px(0.0, 0.0, 10.0, 10.0);
    let b = rect_px(20.0, 30.0, 5.0, 5.0);
    assert_eq!(a.intersect(&b), rect_px(20.0, 30.0, 0.0, 0.0));
}

#[test]
fn bounds_union_overlapping_encloses_both() {
    let a = rect_px(0.0, 0.0, 10.0, 10.0);
    let b = rect_px(5.0, 5.0, 15.0, 15.0);
    assert_eq!(a.union(&b), rect_px(0.0, 0.0, 20.0, 20.0));
}

#[test]
fn bounds_union_disjoint_encloses_both() {
    let a = rect_px(-5.0, 2.0, 10.0, 10.0);
    let b = rect_px(20.0, 30.0, 5.0, 5.0);
    assert_eq!(a.union(&b), rect_px(-5.0, 2.0, 30.0, 33.0));
}

#[test]
fn bounds_is_contained_within_strictly_inside() {
    let outer = rect_px(0.0, 0.0, 100.0, 100.0);
    let inner = rect_px(10.0, 10.0, 20.0, 20.0);
    assert!(inner.is_contained_within(&outer));
}

#[test]
fn bounds_is_contained_within_rejects_partial_overlap() {
    let outer = rect_px(0.0, 0.0, 100.0, 100.0);
    let overlapping = rect_px(90.0, 90.0, 20.0, 20.0);
    assert!(!overlapping.is_contained_within(&outer));
}

#[test]
fn bounds_is_contained_within_rejects_larger() {
    let outer = rect_px(0.0, 0.0, 100.0, 100.0);
    let larger = rect_px(-1.0, -1.0, 102.0, 102.0);
    assert!(!larger.is_contained_within(&outer));
}

#[test]
fn bounds_is_empty_for_zero_width() {
    assert!(rect_px(0.0, 0.0, 0.0, 10.0).is_empty());
}

#[test]
fn bounds_is_empty_for_zero_height() {
    assert!(rect_px(0.0, 0.0, 10.0, 0.0).is_empty());
}

#[test]
fn bounds_is_empty_for_negative_size() {
    assert!(rect_px(0.0, 0.0, -1.0, 10.0).is_empty());
}

#[test]
fn bounds_is_not_empty_for_positive_size() {
    assert!(!rect_px(0.0, 0.0, 0.5, 0.5).is_empty());
}

#[test]
fn bounds_map_transforms_origin_and_size() {
    let mapped = rect_px(1.0, 2.0, 3.0, 4.0).map(|v| v + px(10.0));
    assert_eq!(mapped, rect_px(11.0, 12.0, 13.0, 14.0));
}

#[test]
fn bounds_map_origin_preserves_size() {
    let mapped = rect_px(1.0, 2.0, 3.0, 4.0).map_origin(|v| v * 2.0);
    assert_eq!(mapped, rect_px(2.0, 4.0, 3.0, 4.0));
}

#[test]
fn bounds_map_size_preserves_origin() {
    let mapped = rect_px(1.0, 2.0, 3.0, 4.0).map_size(|v| v + px(1.0));
    assert_eq!(mapped, rect_px(1.0, 2.0, 4.0, 5.0));
}

#[test]
fn bounds_display_format() {
    assert_eq!(
        format!("{}", rect_px(0.0, 0.0, 10.0, 20.0)),
        "(0px, 0px) - (10px, 20px) (size 10px × 20px)"
    );
}

#[test]
fn bounds_scale_scales_origin_and_size() {
    let scaled = rect_px(10.0, 20.0, 30.0, 40.0).scale(2.0);
    assert_eq!(
        scaled,
        Bounds::new(
            point(ScaledPixels::from(20.0), ScaledPixels::from(40.0)),
            size(ScaledPixels::from(60.0), ScaledPixels::from(80.0)),
        )
    );
}

#[test]
fn bounds_to_device_pixels_rounds_origin_and_size() {
    let device = rect_px(1.0, 2.0, 3.0, 4.0).to_device_pixels(1.5);
    assert_eq!(device.origin, point(DevicePixels(2), DevicePixels(3)));
    assert_eq!(device.size, size(DevicePixels(5), DevicePixels(6)));
}

#[test]
fn device_bounds_to_pixels_divides_by_scale_factor() {
    let device = Bounds::new(
        point(DevicePixels(20), DevicePixels(40)),
        size(DevicePixels(60), DevicePixels(80)),
    );
    assert_eq!(device.to_pixels(2.0), rect_px(10.0, 20.0, 30.0, 40.0));
}

#[test]
fn size_device_pixels_to_pixels_uses_scale_factor() {
    let logical = size(DevicePixels(20), DevicePixels(40)).to_pixels(2.0);
    assert_eq!(logical, size(px(10.0), px(20.0)));
}

#[test]
fn size_pixels_to_device_pixels_rounds() {
    let device = size(px(10.4), px(20.6)).to_device_pixels(1.0);
    assert_eq!(device, size(DevicePixels(10), DevicePixels(21)));
}

#[test]
fn bounds_addition_moves_origin_only() {
    let moved = rect_px(10.0, 20.0, 30.0, 40.0) + point(px(5.0), px(-5.0));
    assert_eq!(moved, rect_px(15.0, 15.0, 30.0, 40.0));
}

#[test]
fn bounds_subtraction_moves_origin_only() {
    let moved = rect_px(10.0, 20.0, 30.0, 40.0) - point(px(5.0), px(-5.0));
    assert_eq!(moved, rect_px(5.0, 25.0, 30.0, 40.0));
}

#[test]
fn bounds_mul_assign_scales_origin_and_size() {
    let mut b = rect_px(1.0, 2.0, 3.0, 4.0);
    b *= 2.0;
    assert_eq!(b, rect_px(2.0, 4.0, 6.0, 8.0));
}

#[test]
fn bounds_div_scales_origin_and_size() {
    let b = Bounds::new(point(10.0, 20.0), size(30.0, 40.0)) / 10.0;
    assert_eq!(b, Bounds::new(point(1.0, 2.0), size(3.0, 4.0)));
}

macro_rules! edges_map_tests {
    ($($name:ident: ($t:expr, $r:expr, $b:expr, $l:expr) * $factor:expr => ($et:expr, $er:expr, $eb:expr, $el:expr);)*) => {
        $(#[test]
        fn $name() {
            let edges = Edges { top: $t, right: $r, bottom: $b, left: $l };
            assert_eq!(edges.map(|v| *v * $factor), Edges { top: $et, right: $er, bottom: $eb, left: $el });
        })*
    };
}

macro_rules! corners_map_tests {
    ($($name:ident: ($tl:expr, $tr:expr, $br:expr, $bl:expr) * $factor:expr => ($etl:expr, $etr:expr, $ebr:expr, $ebl:expr);)*) => {
        $(#[test]
        fn $name() {
            let corners = Corners { top_left: $tl, top_right: $tr, bottom_right: $br, bottom_left: $bl };
            let mapped = corners.map(|v| *v * $factor);
            assert_eq!(mapped, Corners { top_left: $etl, top_right: $etr, bottom_right: $ebr, bottom_left: $ebl });
        })*
    };
}

edges_map_tests! {
    edges_map_double: (1, 2, 3, 4) * 2 => (2, 4, 6, 8);
    edges_map_zero: (1, 2, 3, 4) * 0 => (0, 0, 0, 0);
    edges_map_negative: (1, -2, 3, -4) * -3 => (-3, 6, -9, 12);
}

corners_map_tests! {
    corners_map_double: (1, 2, 3, 4) * 2 => (2, 4, 6, 8);
    corners_map_zero: (1, 2, 3, 4) * 0 => (0, 0, 0, 0);
    corners_map_negative: (1, -2, 3, -4) * -2 => (-2, 4, -6, 8);
}

#[test]
fn edges_all_sets_every_side() {
    assert_eq!(
        Edges::all(7),
        Edges {
            top: 7,
            right: 7,
            bottom: 7,
            left: 7,
        }
    );
}

#[test]
fn edges_any_detects_zero() {
    let edges = Edges {
        top: 10,
        right: 0,
        bottom: 5,
        left: 0,
    };
    assert!(edges.any(|v| *v == 0));
}

#[test]
fn edges_any_returns_false_when_no_side_matches() {
    let edges = Edges {
        top: 10,
        right: 1,
        bottom: 5,
        left: 2,
    };
    assert!(!edges.any(|v| *v == 0));
}

#[test]
fn edges_mul_multiplies_componentwise() {
    let a = Edges {
        top: 1,
        right: 2,
        bottom: 3,
        left: 4,
    };
    let b = Edges {
        top: 5,
        right: 6,
        bottom: 7,
        left: 8,
    };
    assert_eq!(
        a * b,
        Edges {
            top: 5,
            right: 12,
            bottom: 21,
            left: 32,
        }
    );
}

#[test]
fn edges_mul_assign_scales_every_side() {
    let mut edges = Edges {
        top: 1,
        right: 2,
        bottom: 3,
        left: 4,
    };
    edges *= 3;
    assert_eq!(
        edges,
        Edges {
            top: 3,
            right: 6,
            bottom: 9,
            left: 12,
        }
    );
}

#[test]
fn edges_pixels_max_returns_maximum_side_value() {
    let edges = Edges {
        top: px(-10.0),
        right: px(20.0),
        bottom: px(5.0),
        left: px(15.0),
    };
    assert_eq!(edges.max(), px(20.0));
}

#[test]
fn edges_pixels_scale_scales_every_side() {
    let edges = Edges {
        top: px(1.0),
        right: px(2.0),
        bottom: px(3.0),
        left: px(4.0),
    }
    .scale(2.0);
    assert_eq!(
        edges,
        Edges {
            top: ScaledPixels::from(2.0),
            right: ScaledPixels::from(4.0),
            bottom: ScaledPixels::from(6.0),
            left: ScaledPixels::from(8.0),
        }
    );
}

#[test]
fn edges_length_auto_sets_auto_everywhere() {
    assert_eq!(
        Edges::<Length>::auto(),
        Edges {
            top: Length::Auto,
            right: Length::Auto,
            bottom: Length::Auto,
            left: Length::Auto,
        }
    );
}

#[test]
fn edges_length_zero_sets_zero_pixels_everywhere() {
    let zero = Edges::<Length>::zero();
    assert_eq!(zero.top, Length::Definite(DefiniteLength::from(px(0.0))));
    assert_eq!(zero.right, Length::Definite(DefiniteLength::from(px(0.0))));
    assert_eq!(zero.bottom, Length::Definite(DefiniteLength::from(px(0.0))));
    assert_eq!(zero.left, Length::Definite(DefiniteLength::from(px(0.0))));
}

#[test]
fn edges_definite_length_zero_is_zero() {
    let zero = Edges::<DefiniteLength>::zero();
    assert_eq!(zero, Edges::all(DefiniteLength::from(px(0.0))));
}

#[test]
fn edges_absolute_length_zero_is_zero() {
    let zero = Edges::<AbsoluteLength>::zero();
    assert_eq!(zero, Edges::all(AbsoluteLength::Pixels(px(0.0))));
}

#[test]
fn edges_absolute_length_to_pixels_converts_rems() {
    let edges = Edges {
        top: AbsoluteLength::Pixels(px(10.0)),
        right: AbsoluteLength::Rems(rems(1.0)),
        bottom: AbsoluteLength::Pixels(px(20.0)),
        left: AbsoluteLength::Rems(rems(2.0)),
    }
    .to_pixels(px(16.0));
    assert_eq!(
        edges,
        Edges {
            top: px(10.0),
            right: px(16.0),
            bottom: px(20.0),
            left: px(32.0),
        }
    );
}

#[test]
fn edges_definite_length_to_pixels_uses_parent_dimensions() {
    let edges = Edges {
        top: DefiniteLength::Absolute(AbsoluteLength::Pixels(px(10.0))),
        right: DefiniteLength::Fraction(0.5),
        bottom: DefiniteLength::Absolute(AbsoluteLength::Rems(rems(2.0))),
        left: DefiniteLength::Fraction(0.25),
    };
    let parent = size(
        AbsoluteLength::Pixels(px(200.0)),
        AbsoluteLength::Pixels(px(100.0)),
    );
    let pixels = edges.to_pixels(parent, px(16.0));
    assert_eq!(
        pixels,
        Edges {
            top: px(10.0),
            right: px(100.0),
            bottom: px(32.0),
            left: px(50.0),
        }
    );
}

#[test]
fn edges_from_pixels_broadcasts_to_all_sides() {
    let edges: Edges<Pixels> = Edges::from(px(12.0));
    assert_eq!(edges, Edges::all(px(12.0)));
}

#[test]
fn edges_from_f32_broadcasts_to_all_sides() {
    let edges: Edges<Pixels> = Edges::from(12.0f32);
    assert_eq!(edges, Edges::all(px(12.0)));
}

#[test]
fn corners_all_sets_every_corner() {
    assert_eq!(
        Corners::all(7),
        Corners {
            top_left: 7,
            top_right: 7,
            bottom_right: 7,
            bottom_left: 7,
        }
    );
}

#[test]
fn corners_corner_top_left_returns_field() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::TopLeft), 10);
}

#[test]
fn corners_corner_top_right_returns_field() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::TopRight), 20);
}

#[test]
fn corners_corner_bottom_right_returns_field() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::BottomRight), 40);
}

#[test]
fn corners_corner_bottom_left_returns_field() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::BottomLeft), 30);
}

#[test]
fn corners_corner_top_center_averages_top_corners() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::TopCenter), 15);
}

#[test]
fn corners_corner_bottom_center_averages_bottom_corners() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::BottomCenter), 35);
}

#[test]
fn corners_corner_left_center_averages_left_corners() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::LeftCenter), 20);
}

#[test]
fn corners_corner_right_center_averages_right_corners() {
    let c = Corners {
        top_left: 10,
        top_right: 20,
        bottom_right: 40,
        bottom_left: 30,
    };
    assert_eq!(c.corner(Anchor::RightCenter), 30);
}

#[test]
fn corners_mul_multiplies_componentwise() {
    let a = Corners {
        top_left: 1,
        top_right: 2,
        bottom_right: 3,
        bottom_left: 4,
    };
    let b = Corners {
        top_left: 5,
        top_right: 6,
        bottom_right: 7,
        bottom_left: 8,
    };
    assert_eq!(
        a * b,
        Corners {
            top_left: 5,
            top_right: 12,
            bottom_right: 21,
            bottom_left: 32,
        }
    );
}

#[test]
fn corners_mul_assign_scales_every_corner() {
    let mut corners = Corners {
        top_left: 1,
        top_right: 2,
        bottom_right: 3,
        bottom_left: 4,
    };
    corners *= 3;
    assert_eq!(
        corners,
        Corners {
            top_left: 3,
            top_right: 6,
            bottom_right: 9,
            bottom_left: 12,
        }
    );
}

#[test]
fn corners_absolute_length_to_pixels_converts_rems() {
    let corners = Corners {
        top_left: AbsoluteLength::Pixels(px(15.0)),
        top_right: AbsoluteLength::Rems(rems(1.0)),
        bottom_right: AbsoluteLength::Pixels(px(30.0)),
        bottom_left: AbsoluteLength::Rems(rems(2.0)),
    }
    .to_pixels(px(16.0));
    assert_eq!(
        corners,
        Corners {
            top_left: px(15.0),
            top_right: px(16.0),
            bottom_right: px(30.0),
            bottom_left: px(32.0),
        }
    );
}

#[test]
fn corners_pixels_scale_and_max() {
    let corners = Corners {
        top_left: px(1.0),
        top_right: px(2.0),
        bottom_right: px(3.0),
        bottom_left: px(4.0),
    };
    let scaled = corners.scale(2.0);
    assert_eq!(
        scaled,
        Corners {
            top_left: ScaledPixels::from(2.0),
            top_right: ScaledPixels::from(4.0),
            bottom_right: ScaledPixels::from(6.0),
            bottom_left: ScaledPixels::from(8.0),
        }
    );
    assert_eq!(corners.max(), px(4.0));
}

#[test]
fn corners_clamp_radii_for_quad_size_limits_to_half_shorter_side() {
    let corners = Corners {
        top_left: px(10.0),
        top_right: px(50.0),
        bottom_right: px(100.0),
        bottom_left: px(20.0),
    }
    .clamp_radii_for_quad_size(size(px(100.0), px(60.0)));
    assert_eq!(
        corners,
        Corners {
            top_left: px(10.0),
            top_right: px(30.0),
            bottom_right: px(30.0),
            bottom_left: px(20.0),
        }
    );
}

#[test]
fn corners_clamp_radii_uses_width_when_width_is_shorter() {
    let corners = Corners::all(px(100.0)).clamp_radii_for_quad_size(size(px(40.0), px(100.0)));
    assert_eq!(corners, Corners::all(px(20.0)));
}

#[test]
fn corners_from_pixels_broadcasts() {
    let corners: Corners<Pixels> = Corners::from(px(9.0));
    assert_eq!(corners, Corners::all(px(9.0)));
}

#[test]
fn corners_from_f32_broadcasts() {
    let corners: Corners<Pixels> = Corners::from(9.0f32);
    assert_eq!(corners, Corners::all(px(9.0)));
}

#[test]
fn anchor_opposite_pairs() {
    use Anchor::*;
    let pairs = [
        (TopLeft, BottomRight),
        (TopRight, BottomLeft),
        (BottomLeft, TopRight),
        (BottomRight, TopLeft),
        (TopCenter, BottomCenter),
        (BottomCenter, TopCenter),
        (LeftCenter, RightCenter),
        (RightCenter, LeftCenter),
    ];
    for (anchor, opposite) in pairs {
        assert_eq!(anchor.opposite(), opposite);
        assert_eq!(opposite.opposite(), anchor);
    }
}

#[test]
fn anchor_other_side_along_vertical_moves_top_bottom() {
    use Anchor::*;
    assert_eq!(TopLeft.other_side_along(Axis::Vertical), BottomLeft);
    assert_eq!(TopRight.other_side_along(Axis::Vertical), BottomRight);
    assert_eq!(BottomLeft.other_side_along(Axis::Vertical), TopLeft);
    assert_eq!(BottomRight.other_side_along(Axis::Vertical), TopRight);
    assert_eq!(TopCenter.other_side_along(Axis::Vertical), BottomCenter);
    assert_eq!(BottomCenter.other_side_along(Axis::Vertical), TopCenter);
    assert_eq!(LeftCenter.other_side_along(Axis::Vertical), LeftCenter);
    assert_eq!(RightCenter.other_side_along(Axis::Vertical), RightCenter);
}

#[test]
fn anchor_other_side_along_horizontal_moves_left_right() {
    use Anchor::*;
    assert_eq!(TopLeft.other_side_along(Axis::Horizontal), TopRight);
    assert_eq!(TopRight.other_side_along(Axis::Horizontal), TopLeft);
    assert_eq!(BottomLeft.other_side_along(Axis::Horizontal), BottomRight);
    assert_eq!(BottomRight.other_side_along(Axis::Horizontal), BottomLeft);
    assert_eq!(TopCenter.other_side_along(Axis::Horizontal), TopCenter);
    assert_eq!(
        BottomCenter.other_side_along(Axis::Horizontal),
        BottomCenter
    );
    assert_eq!(LeftCenter.other_side_along(Axis::Horizontal), RightCenter);
    assert_eq!(RightCenter.other_side_along(Axis::Horizontal), LeftCenter);
}

#[test]
fn anchor_is_center_matches_center_variants() {
    use Anchor::*;
    assert!(TopCenter.is_center());
    assert!(BottomCenter.is_center());
    assert!(LeftCenter.is_center());
    assert!(RightCenter.is_center());
    assert!(!TopLeft.is_center());
    assert!(!TopRight.is_center());
    assert!(!BottomLeft.is_center());
    assert!(!BottomRight.is_center());
}

#[test]
fn anchor_is_bottom_matches_bottom_variants() {
    use Anchor::*;
    assert!(BottomLeft.is_bottom());
    assert!(BottomCenter.is_bottom());
    assert!(BottomRight.is_bottom());
    assert!(!TopLeft.is_bottom());
    assert!(!TopRight.is_bottom());
    assert!(!TopCenter.is_bottom());
    assert!(!LeftCenter.is_bottom());
    assert!(!RightCenter.is_bottom());
}

#[test]
fn axis_invert_swaps_axes() {
    assert_eq!(Axis::Vertical.invert(), Axis::Horizontal);
    assert_eq!(Axis::Horizontal.invert(), Axis::Vertical);
    assert_eq!(Axis::Vertical.invert().invert(), Axis::Vertical);
    assert_eq!(Axis::Horizontal.invert().invert(), Axis::Horizontal);
}

macro_rules! pixels_parse_ok_tests {
    ($($name:ident: $input:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(Pixels::try_from($input).unwrap(), px($expected));
        })*
    };
}

macro_rules! pixels_parse_err_tests {
    ($($name:ident: $input:literal;)*) => {
        $(#[test]
        fn $name() {
            assert!(Pixels::try_from($input).is_err());
        })*
    };
}

macro_rules! rems_parse_ok_tests {
    ($($name:ident: $input:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(Rems::try_from($input).unwrap(), rems($expected));
        })*
    };
}

pixels_parse_ok_tests! {
    pixels_parse_zero: "0px" => 0.0;
    pixels_parse_integer: "42px" => 42.0;
    pixels_parse_decimal: "12.5px" => 12.5;
    pixels_parse_negative: "-3.25px" => -3.25;
    pixels_parse_leading_decimal: "0.5px" => 0.5;
}

pixels_parse_err_tests! {
    pixels_parse_missing_suffix: "42";
    pixels_parse_wrong_suffix: "42pt";
    pixels_parse_empty: "";
    pixels_parse_suffix_only: "px";
    pixels_parse_space_before_suffix: "42 px";
    pixels_parse_rem_suffix: "2rem";
}

rems_parse_ok_tests! {
    rems_parse_zero: "0rem" => 0.0;
    rems_parse_integer: "2rem" => 2.0;
    rems_parse_decimal: "1.5rem" => 1.5;
    rems_parse_negative: "-0.25rem" => -0.25;
}

macro_rules! absolute_parse_ok_tests {
    ($($name:ident: $input:literal => $variant:ident($value:expr);)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(
                AbsoluteLength::try_from($input).unwrap(),
                AbsoluteLength::$variant($value)
            );
        })*
    };
}

absolute_parse_ok_tests! {
    absolute_parse_px: "42px" => Pixels(px(42.0));
    absolute_parse_px_decimal: "1.25px" => Pixels(px(1.25));
    absolute_parse_px_negative: "-8px" => Pixels(px(-8.0));
    absolute_parse_rem: "2rem" => Rems(rems(2.0));
    absolute_parse_rem_decimal: "0.5rem" => Rems(rems(0.5));
    absolute_parse_rem_negative: "-1.5rem" => Rems(rems(-1.5));
}

#[test]
fn absolute_length_parse_rejects_invalid_suffix_and_empty() {
    assert!(AbsoluteLength::try_from("42").is_err());
    assert!(AbsoluteLength::try_from("").is_err());
    assert!(AbsoluteLength::try_from("auto").is_err());
    assert!(AbsoluteLength::try_from("10%").is_err());
    assert!(AbsoluteLength::try_from("px").is_err());
    assert!(AbsoluteLength::try_from("rem").is_err());
}

macro_rules! definite_parse_ok_tests {
    ($($name:ident: $input:literal => $variant:ident($value:expr);)*) => {
        $(#[test]
        fn $name() {
            let parsed = DefiniteLength::try_from($input).unwrap();
            assert_eq!(parsed, DefiniteLength::$variant($value));
        })*
    };
}

definite_parse_ok_tests! {
    definite_parse_percent_half: "50%" => Fraction(0.5);
    definite_parse_percent_full: "100%" => Fraction(1.0);
    definite_parse_percent_quarter: "25%" => Fraction(0.25);
    definite_parse_percent_negative: "-25%" => Fraction(-0.25);
    definite_parse_percent_decimal: "12.5%" => Fraction(0.125);
    definite_parse_px: "10px" => Absolute(AbsoluteLength::Pixels(px(10.0)));
    definite_parse_rem: "2rem" => Absolute(AbsoluteLength::Rems(rems(2.0)));
}

#[test]
fn definite_length_parse_rejects_auto_and_unsuffixed() {
    assert!(DefiniteLength::try_from("auto").is_err());
    assert!(DefiniteLength::try_from("10").is_err());
    assert!(DefiniteLength::try_from("").is_err());
    assert!(DefiniteLength::try_from("%").is_err());
    assert!(DefiniteLength::try_from("10%%").is_err());
}

macro_rules! length_parse_ok_tests {
    ($($name:ident: $input:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(Length::try_from($input).unwrap(), $expected);
        })*
    };
}

length_parse_ok_tests! {
    length_parse_auto: "auto" => Length::Auto;
    length_parse_px: "10px" => Length::Definite(DefiniteLength::from(px(10.0)));
    length_parse_rem: "2rem" => Length::Definite(DefiniteLength::from(rems(2.0)));
    length_parse_percent: "50%" => Length::Definite(relative(0.5));
}

#[test]
fn length_parse_rejects_case_sensitive_auto_and_invalid_strings() {
    assert!(Length::try_from("AUTO").is_err());
    assert!(Length::try_from("Auto").is_err());
    assert!(Length::try_from("10").is_err());
    assert!(Length::try_from("").is_err());
    assert!(Length::try_from("flex").is_err());
}

#[test]
fn pixels_as_f32_and_conversions() {
    assert_eq!(px(12.5).as_f32(), 12.5);
    assert_eq!(Pixels::from(3.5f32), px(3.5));
    assert_eq!(Pixels::from(3.5f64), px(3.5));
    assert_eq!(Pixels::from(7u32), px(7.0));
    assert_eq!(Pixels::from(9usize), px(9.0));
    assert_eq!(f32::from(px(4.5)), 4.5);
    assert_eq!(f32::from(&px(4.5)), 4.5);
    assert_eq!(f64::from(px(4.5)), 4.5);
    assert_eq!(u32::from(px(4.9)), 4);
    assert_eq!(u32::from(&px(4.9)), 4);
    assert_eq!(usize::from(px(9.9)), 9);
    assert_eq!(px(4.5).to_f64(), 4.5);
}

#[test]
fn pixels_constants_have_expected_values() {
    assert_eq!(Pixels::ZERO, px(0.0));
    assert_eq!(Pixels::MAX.as_f32(), f32::MAX);
    assert_eq!(Pixels::MIN.as_f32(), f32::MIN);
}

#[test]
fn pixels_floor_round_ceil() {
    assert_eq!(px(10.9).floor(), px(10.0));
    assert_eq!(px(10.1).ceil(), px(11.0));
    assert_eq!(px(10.4).round(), px(10.0));
    assert_eq!(px(10.6).round(), px(11.0));
    assert_eq!(px(-10.4).round(), px(-10.0));
    assert_eq!(px(-10.6).round(), px(-11.0));
}

#[test]
fn pixels_pow_abs_signum() {
    close(px(3.0).pow(2.0).as_f32(), 9.0);
    close(px(2.0).pow(3.0).as_f32(), 8.0);
    assert_eq!(px(-4.0).abs(), px(4.0));
    assert_eq!(px(4.0).abs(), px(4.0));
    assert_eq!(px(5.0).signum(), 1.0);
    assert_eq!(px(-5.0).signum(), -1.0);
    assert_eq!(px(0.0).signum(), 1.0);
}

#[test]
fn pixels_arithmetic_and_assignment_operators() {
    let mut p = px(10.0);
    p += px(5.0);
    assert_eq!(p, px(15.0));
    p -= px(3.0);
    assert_eq!(p, px(12.0));
    p *= 2.0;
    assert_eq!(p, px(24.0));
    assert_eq!(px(20.0) / px(4.0), 5.0);
    assert_eq!(px(20.0) % px(6.0), px(2.0));
    let mut q = px(20.0);
    q /= px(5.0);
    assert_eq!(q, px(4.0));
    q %= px(3.0);
    assert_eq!(q, px(1.0));
}

#[test]
fn pixels_multiplication_supports_both_operand_orders_and_usize() {
    assert_eq!(px(3.0) * 4.0, px(12.0));
    assert_eq!(4.0 * px(3.0), px(12.0));
    assert_eq!(px(3.0) * 4usize, px(12.0));
    assert_eq!(4usize * px(3.0), px(12.0));
}

#[test]
fn pixels_sum_iterator() {
    let total: Pixels = [px(1.0), px(2.0), px(3.0)].into_iter().sum();
    assert_eq!(total, px(6.0));
    let values = [px(4.0), px(5.0)];
    let borrowed_total: Pixels = values.iter().sum();
    assert_eq!(borrowed_total, px(9.0));
}

#[test]
fn pixels_ordering_and_hash() {
    assert!(px(-1.0) < px(0.0));
    assert!(px(1.0) < px(2.0));
    assert_eq!(px(1.0).cmp(&px(2.0)), std::cmp::Ordering::Less);
    assert_eq!(px(2.0).cmp(&px(2.0)), std::cmp::Ordering::Equal);
    use std::collections::HashMap;
    let mut map = HashMap::new();
    map.insert(px(3.5), "found");
    assert_eq!(map.get(&px(3.5)), Some(&"found"));
}

#[test]
fn pixels_display_and_debug_include_px_suffix() {
    assert_eq!(format!("{}", px(12.5)), "12.5px");
    assert_eq!(format!("{:?}", px(12.5)), "12.5px");
}

#[test]
fn pixels_default_is_zero() {
    assert_eq!(Pixels::default(), px(0.0));
}

#[test]
fn pixels_scale_produces_scaled_pixels() {
    assert_eq!(px(10.0).scale(1.5), ScaledPixels::from(15.0));
}

#[test]
fn scaled_pixels_as_f32_and_rounding() {
    assert_eq!(ScaledPixels::from(1.6).as_f32(), 1.6);
    assert_eq!(ScaledPixels::from(1.9).floor(), ScaledPixels::from(1.0));
    assert_eq!(ScaledPixels::from(1.4).ceil(), ScaledPixels::from(2.0));
    assert_eq!(ScaledPixels::from(1.6).round(), ScaledPixels::from(2.0));
    assert_eq!(ScaledPixels::from(-1.6).round(), ScaledPixels::from(-2.0));
}

#[test]
fn scaled_pixels_to_device_pixels_rounds_up() {
    assert_eq!(DevicePixels::from(ScaledPixels::from(1.2)), DevicePixels(2));
    assert_eq!(DevicePixels::from(ScaledPixels::from(2.0)), DevicePixels(2));
    assert_eq!(
        DevicePixels::from(ScaledPixels::from(-1.2)),
        DevicePixels(-1)
    );
    assert_eq!(DevicePixels::from(ScaledPixels::from(0.0)), DevicePixels(0));
}

#[test]
fn device_pixels_to_scaled_pixels_preserves_value() {
    assert_eq!(ScaledPixels::from(DevicePixels(7)), ScaledPixels::from(7.0));
}

#[test]
fn scaled_pixels_to_numeric_types() {
    assert_eq!(f64::from(ScaledPixels::from(4.5)), 4.5);
    assert_eq!(u32::from(ScaledPixels::from(4.9)), 4);
}

#[test]
fn scaled_pixels_arithmetic_operators() {
    assert_eq!(
        ScaledPixels::from(2.0) + ScaledPixels::from(3.0),
        ScaledPixels::from(5.0)
    );
    assert_eq!(
        ScaledPixels::from(5.0) - ScaledPixels::from(3.0),
        ScaledPixels::from(2.0)
    );
    assert_eq!(ScaledPixels::from(3.0) * 2.0, ScaledPixels::from(6.0));
    assert_eq!(2.0 * ScaledPixels::from(3.0), ScaledPixels::from(6.0));
    assert_eq!(ScaledPixels::from(3.0) * 2usize, ScaledPixels::from(6.0));
    assert_eq!(2usize * ScaledPixels::from(3.0), ScaledPixels::from(6.0));
    assert_eq!(ScaledPixels::from(8.0) / ScaledPixels::from(4.0), 2.0);
    assert_eq!(
        ScaledPixels::from(9.0) % ScaledPixels::from(5.0),
        ScaledPixels::from(4.0)
    );
}

#[test]
fn scaled_pixels_assign_operators() {
    let mut p = ScaledPixels::from(10.0);
    p += ScaledPixels::from(5.0);
    assert_eq!(p, ScaledPixels::from(15.0));
    p -= ScaledPixels::from(3.0);
    assert_eq!(p, ScaledPixels::from(12.0));
    p *= 2.0;
    assert_eq!(p, ScaledPixels::from(24.0));
    p /= ScaledPixels::from(6.0);
    assert_eq!(p, ScaledPixels::from(4.0));
    p %= ScaledPixels::from(3.0);
    assert_eq!(p, ScaledPixels::from(1.0));
}

#[test]
fn scaled_pixels_debug_and_ordering() {
    assert_eq!(format!("{:?}", ScaledPixels::from(1.5)), "1.5px (scaled)");
    assert!(ScaledPixels::from(1.0) < ScaledPixels::from(2.0));
    assert_eq!(
        ScaledPixels::from(2.0).cmp(&ScaledPixels::from(2.0)),
        std::cmp::Ordering::Equal
    );
}

#[test]
fn device_pixels_to_bytes_multiplies_by_bytes_per_pixel() {
    assert_eq!(DevicePixels(10).to_bytes(4), 40);
    assert_eq!(DevicePixels(0).to_bytes(4), 0);
    assert_eq!(DevicePixels(16).to_bytes(3), 48);
    assert_eq!(DevicePixels(1).to_bytes(1), 1);
}

#[test]
fn device_pixels_conversions() {
    assert_eq!(i32::from(DevicePixels(-5)), -5);
    assert_eq!(DevicePixels::from(-5i32), DevicePixels(-5));
    assert_eq!(DevicePixels::from(9u32), DevicePixels(9));
    assert_eq!(u32::from(DevicePixels(9)), 9);
    assert_eq!(u64::from(DevicePixels(9)), 9);
    assert_eq!(DevicePixels::from(9u64), DevicePixels(9));
    assert_eq!(usize::from(DevicePixels(9)), 9);
    assert_eq!(DevicePixels::from(9usize), DevicePixels(9));
}

#[test]
fn device_pixels_debug_format() {
    assert_eq!(format!("{:?}", DevicePixels(12)), "12 px (device)");
    assert_eq!(format!("{:?}", DevicePixels(-3)), "-3 px (device)");
}

#[test]
fn device_pixels_arithmetic_and_ordering() {
    assert_eq!(DevicePixels(2) + DevicePixels(3), DevicePixels(5));
    assert_eq!(DevicePixels(5) - DevicePixels(3), DevicePixels(2));
    assert!(DevicePixels(1) < DevicePixels(2));
    let mut p = DevicePixels(1);
    p += DevicePixels(4);
    assert_eq!(p, DevicePixels(5));
    p -= DevicePixels(2);
    assert_eq!(p, DevicePixels(3));
}

#[test]
fn rems_to_pixels_multiplies_by_rem_size() {
    assert_eq!(rems(2.0).to_pixels(px(8.0)), px(16.0));
    assert_eq!(Rems::ZERO.to_pixels(px(16.0)), px(0.0));
    assert_eq!(rems(-1.5).to_pixels(px(10.0)), px(-15.0));
}

#[test]
fn rems_multiplication_by_pixels() {
    assert_eq!(rems(2.0) * px(8.0), px(16.0));
}

#[test]
fn rems_arithmetic_and_display() {
    assert_eq!(rems(1.0) + rems(2.5), rems(3.5));
    assert_eq!(rems(5.0) - rems(2.0), rems(3.0));
    assert_eq!(-rems(2.0), rems(-2.0));
    assert_eq!(format!("{}", rems(2.0)), "2rem");
    assert_eq!(format!("{:?}", rems(2.5)), "2.5rem");
}

#[test]
fn rems_add_assign() {
    let mut r = rems(1.5);
    r += rems(2.5);
    assert_eq!(r, rems(4.0));
}

#[test]
fn rems_from_pixels_divides_by_window_rem_unused_here() {
    assert_eq!(rems(0.5).to_pixels(px(16.0)), px(8.0));
}

#[test]
fn absolute_length_to_pixels_for_pixels_and_rems() {
    assert_eq!(
        AbsoluteLength::Pixels(px(42.0)).to_pixels(px(16.0)),
        px(42.0)
    );
    assert_eq!(
        AbsoluteLength::Rems(rems(2.0)).to_pixels(px(16.0)),
        px(32.0)
    );
}

#[test]
fn absolute_length_to_rems_for_pixels_and_rems() {
    assert_eq!(
        AbsoluteLength::Pixels(px(32.0)).to_rems(px(16.0)),
        rems(2.0)
    );
    assert_eq!(AbsoluteLength::Rems(rems(2.0)).to_rems(px(16.0)), rems(2.0));
}

#[test]
fn absolute_length_is_zero_covers_both_variants() {
    assert!(AbsoluteLength::Pixels(px(0.0)).is_zero());
    assert!(!AbsoluteLength::Pixels(px(1.0)).is_zero());
    assert!(AbsoluteLength::Rems(rems(0.0)).is_zero());
    assert!(!AbsoluteLength::Rems(rems(1.0)).is_zero());
}

#[test]
fn absolute_length_display_and_debug() {
    assert_eq!(format!("{}", AbsoluteLength::Pixels(px(42.0))), "42px");
    assert_eq!(format!("{:?}", AbsoluteLength::Pixels(px(42.0))), "42px");
    assert_eq!(format!("{}", AbsoluteLength::Rems(rems(2.0))), "2rem");
    assert_eq!(format!("{:?}", AbsoluteLength::Rems(rems(2.0))), "2rem");
}

#[test]
fn absolute_length_conversions_and_default() {
    assert_eq!(
        AbsoluteLength::from(px(5.0)),
        AbsoluteLength::Pixels(px(5.0))
    );
    assert_eq!(
        AbsoluteLength::from(rems(5.0)),
        AbsoluteLength::Rems(rems(5.0))
    );
    assert_eq!(AbsoluteLength::default(), AbsoluteLength::Pixels(px(0.0)));
}

#[test]
fn definite_length_to_pixels_handles_absolute_and_fraction() {
    let fraction = DefiniteLength::Fraction(0.5);
    assert_eq!(
        fraction.to_pixels(AbsoluteLength::Pixels(px(100.0)), px(16.0)),
        px(50.0)
    );
    assert_eq!(
        fraction.to_pixels(AbsoluteLength::Rems(rems(2.0)), px(10.0)),
        px(10.0)
    );
    assert_eq!(
        DefiniteLength::Absolute(AbsoluteLength::Pixels(px(42.0)))
            .to_pixels(AbsoluteLength::Pixels(px(100.0)), px(16.0)),
        px(42.0)
    );
    assert_eq!(
        DefiniteLength::Absolute(AbsoluteLength::Rems(rems(2.0)))
            .to_pixels(AbsoluteLength::Pixels(px(100.0)), px(16.0)),
        px(32.0)
    );
}

#[test]
fn definite_length_display() {
    assert_eq!(
        format!(
            "{}",
            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(42.0)))
        ),
        "42px"
    );
    assert_eq!(
        format!(
            "{}",
            DefiniteLength::Absolute(AbsoluteLength::Rems(rems(2.0)))
        ),
        "2rem"
    );
    assert_eq!(format!("{}", DefiniteLength::Fraction(0.5)), "50%");
    assert_eq!(format!("{}", DefiniteLength::Fraction(0.255)), "25%");
}

#[test]
fn definite_length_conversions_and_default() {
    assert_eq!(
        DefiniteLength::from(px(5.0)),
        DefiniteLength::Absolute(AbsoluteLength::Pixels(px(5.0)))
    );
    assert_eq!(
        DefiniteLength::from(rems(2.0)),
        DefiniteLength::Absolute(AbsoluteLength::Rems(rems(2.0)))
    );
    assert_eq!(
        DefiniteLength::from(AbsoluteLength::Pixels(px(3.0))),
        DefiniteLength::Absolute(AbsoluteLength::Pixels(px(3.0)))
    );
    assert_eq!(
        DefiniteLength::default(),
        DefiniteLength::Absolute(AbsoluteLength::default())
    );
}

#[test]
fn length_display() {
    assert_eq!(format!("{}", Length::Auto), "auto");
    assert_eq!(format!("{}", Length::from(px(10.0))), "10px");
    assert_eq!(format!("{}", Length::from(rems(2.0))), "2rem");
    assert_eq!(format!("{}", Length::from(relative(0.5))), "50%");
}

#[test]
fn length_conversions_and_default() {
    assert_eq!(
        Length::from(px(5.0)),
        Length::Definite(DefiniteLength::from(px(5.0)))
    );
    assert_eq!(
        Length::from(rems(2.0)),
        Length::Definite(DefiniteLength::from(rems(2.0)))
    );
    assert_eq!(
        Length::from(AbsoluteLength::Pixels(px(3.0))),
        Length::Definite(DefiniteLength::from(px(3.0)))
    );
    assert_eq!(
        Length::from(DefiniteLength::Fraction(0.5)),
        Length::Definite(DefiniteLength::Fraction(0.5))
    );
    assert_eq!(
        Length::from(()),
        Length::Definite(DefiniteLength::default())
    );
    assert_eq!(
        Length::default(),
        Length::Definite(DefiniteLength::default())
    );
}

#[test]
fn relative_phi_and_auto_constructors() {
    assert_eq!(relative(0.25), DefiniteLength::Fraction(0.25));
    assert_eq!(
        phi(),
        DefiniteLength::Fraction(std::f32::consts::GOLDEN_RATIO)
    );
    assert_eq!(auto(), Length::Auto);
}

#[test]
fn radians_and_percentage_conversion() {
    assert_eq!(radians(1.5), Radians(1.5));
    assert_eq!(percentage(0.5), Percentage(0.5));
    close(radians(0.0).0, 0.0);
    close(
        Radians::from(percentage(0.25)).0,
        std::f32::consts::PI / 2.0,
    );
    close(Radians::from(percentage(1.0)).0, std::f32::consts::PI * 2.0);
    close(Radians::from(percentage(0.0)).0, 0.0);
}

#[test]
fn radians_and_percentage_arithmetic() {
    assert_eq!(radians(1.0) + radians(2.0), radians(3.0));
    assert_eq!(radians(3.0) - radians(2.0), radians(1.0));
    assert_eq!(-radians(2.0), radians(-2.0));
    assert_eq!(percentage(0.25) + percentage(0.5), percentage(0.75));
    assert_eq!(percentage(0.75) - percentage(0.25), percentage(0.5));
    assert_eq!(-percentage(0.5), Percentage(-0.5));
}

macro_rules! half_tests {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!($value.half(), $expected);
        })*
    };
}

half_tests! {
    half_i32_even: 10i32 => 5i32;
    half_i32_odd_truncates: 5i32 => 2i32;
    half_i32_negative: -9i32 => -4i32;
    half_f32_positive: 7.5f32 => 3.75f32;
    half_f32_negative: -7.5f32 => -3.75f32;
    half_device_pixels_even: DevicePixels(10) => DevicePixels(5);
    half_device_pixels_odd_truncates: DevicePixels(7) => DevicePixels(3);
    half_scaled_pixels: ScaledPixels::from(5.0) => ScaledPixels::from(2.5);
    half_pixels: px(9.0) => px(4.5);
    half_rems: rems(5.0) => rems(2.5);
}

macro_rules! is_zero_tests {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!($value.is_zero(), $expected);
        })*
    };
}

is_zero_tests! {
    is_zero_device_pixels_zero: DevicePixels(0) => true;
    is_zero_device_pixels_nonzero: DevicePixels(1) => false;
    is_zero_scaled_pixels_zero: ScaledPixels::from(0.0) => true;
    is_zero_scaled_pixels_nonzero: ScaledPixels::from(0.5) => false;
    is_zero_pixels_zero: px(0.0) => true;
    is_zero_pixels_nonzero: px(0.5) => false;
    is_zero_rems_zero: rems(0.0) => true;
    is_zero_rems_nonzero: rems(-1.0) => false;
    is_zero_absolute_pixels_zero: AbsoluteLength::Pixels(px(0.0)) => true;
    is_zero_absolute_rems_zero: AbsoluteLength::Rems(rems(0.0)) => true;
    is_zero_absolute_pixels_nonzero: AbsoluteLength::Pixels(px(1.0)) => false;
    is_zero_definite_fraction_zero: DefiniteLength::Fraction(0.0) => true;
    is_zero_definite_fraction_nonzero: DefiniteLength::Fraction(0.25) => false;
    is_zero_definite_absolute_zero: DefiniteLength::Absolute(AbsoluteLength::Pixels(px(0.0))) => true;
    is_zero_length_zero: Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(0.0)))) => true;
}

#[test]
fn is_zero_point_requires_both_coordinates_zero() {
    assert!(point(px(0.0), px(0.0)).is_zero());
    assert!(!point(px(1.0), px(0.0)).is_zero());
    assert!(!point(px(0.0), px(1.0)).is_zero());
}

#[test]
fn is_zero_size_requires_either_dimension_zero() {
    assert!(size(px(0.0), px(0.0)).is_zero());
    assert!(size(px(1.0), px(0.0)).is_zero());
    assert!(size(px(0.0), px(1.0)).is_zero());
    assert!(!size(px(1.0), px(1.0)).is_zero());
}

#[test]
fn is_zero_bounds_delegates_to_size() {
    assert!(rect_px(10.0, 10.0, 0.0, 20.0).is_zero());
    assert!(!rect_px(10.0, 10.0, 5.0, 20.0).is_zero());
}

#[test]
fn is_zero_corners_requires_all_corners_zero() {
    assert!(Corners::all(px(0.0)).is_zero());
    assert!(
        !Corners {
            top_left: px(1.0),
            top_right: px(0.0),
            bottom_right: px(0.0),
            bottom_left: px(0.0),
        }
        .is_zero()
    );
}

#[test]
fn is_zero_length_auto_is_false() {
    assert!(!Length::Auto.is_zero());
    assert!(Length::from(px(0.0)).is_zero());
}
