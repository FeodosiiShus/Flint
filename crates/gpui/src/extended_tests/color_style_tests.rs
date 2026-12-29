use crate::color::{BackgroundTag, ColorSpace};
use crate::{
    Background, Fill, Font, FontStyle, FontWeight, HighlightStyle, Hsla, ObjectFit, Overflow,
    Pixels, Rgba, StrikethroughStyle, Style, StyleRefinement, Styled, TextAlign, TextStyle,
    UnderlineStyle, WhiteSpace, black, checkerboard, hsla, linear_color_stop, linear_gradient,
    pattern_slash, point, px, red, rgb, rgba, size, solid_background, transparent_black,
    transparent_white,
};
use refineable::Refineable;

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected {expected}, got {actual}"
    );
}

fn rgb_rect(x: f32, y: f32, w: f32, h: f32) -> crate::Bounds<Pixels> {
    crate::Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn absolute_corners(value: crate::AbsoluteLength) -> crate::Corners<crate::AbsoluteLength> {
    crate::Corners {
        top_left: value,
        top_right: value,
        bottom_right: value,
        bottom_left: value,
    }
}

macro_rules! rgba_parse_ok_tests {
    ($($name:ident: $input:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(Rgba::try_from($input).unwrap(), $expected);
        })*
    };
}

macro_rules! rgba_parse_err_tests {
    ($($name:ident: $input:literal;)*) => {
        $(#[test]
        fn $name() {
            assert!(Rgba::try_from($input).is_err());
        })*
    };
}

macro_rules! hsla_to_rgba_tests {
    ($($name:ident: ($h:expr, $s:expr, $l:expr, $a:expr) => ($r:expr, $g:expr, $b:expr, $ea:expr);)*) => {
        $(#[test]
        fn $name() {
            let color = hsla($h, $s, $l, $a);
            let rgba = Rgba::from(color);
            close(rgba.r, $r);
            close(rgba.g, $g);
            close(rgba.b, $b);
            close(rgba.a, $ea);
        })*
    };
}

macro_rules! rgba_to_hsla_tests {
    ($($name:ident: ($r:expr, $g:expr, $b:expr, $a:expr) => ($h:expr, $s:expr, $l:expr, $ea:expr);)*) => {
        $(#[test]
        fn $name() {
            let hsla = Hsla::from(Rgba { r: $r, g: $g, b: $b, a: $a });
            close(hsla.h, $h);
            close(hsla.s, $s);
            close(hsla.l, $l);
            close(hsla.a, $ea);
        })*
    };
}

macro_rules! object_fit_tests {
    ($($name:ident: $fit:expr, ($bx:expr, $by:expr, $bw:expr, $bh:expr), ($iw:expr, $ih:expr) => ($ox:expr, $oy:expr, $ow:expr, $oh:expr);)*) => {
        $(#[test]
        fn $name() {
            let bounds = rgb_rect($bx, $by, $bw, $bh);
            let image_size = size(DevicePixels($iw), DevicePixels($ih));
            let actual = $fit.get_bounds(bounds, image_size);
            assert_eq!(actual, rgb_rect($ox, $oy, $ow, $oh));
        })*
    };
}

use crate::DevicePixels;

rgba_parse_ok_tests! {
    rgba_parse_three_digit: "#f09" => rgba(0xff0099ff);
    rgba_parse_four_digit: "#f09f" => rgba(0xff0099ff);
    rgba_parse_six_digit: "#123456" => rgba(0x123456ff);
    rgba_parse_eight_digit: "#12345678" => rgba(0x12345678);
    rgba_parse_eight_digit_padded: "  #a1b2c3d4  " => rgba(0xa1b2c3d4);
    rgba_parse_eight_digit_mixed_case: "#DeAdBeEf" => rgba(0xdeadbeef);
}

rgba_parse_err_tests! {
    rgba_parse_err_missing_hash: "123456";
    rgba_parse_err_short: "#12";
    rgba_parse_err_five_digits: "#12345";
    rgba_parse_err_non_hex: "#zzzzzz";
    rgba_parse_err_empty: "";
    rgba_parse_err_double_hash: "##ffffff";
    rgba_parse_err_trailing_garbage: "#ffffff extra";
}

hsla_to_rgba_tests! {
    hsla_to_rgba_red: (0.0, 1.0, 0.5, 1.0) => (1.0, 0.0, 0.0, 1.0);
    hsla_to_rgba_green: (1.0 / 3.0, 1.0, 0.5, 1.0) => (0.0, 1.0, 0.0, 1.0);
    hsla_to_rgba_blue: (2.0 / 3.0, 1.0, 0.5, 1.0) => (0.0, 0.0, 1.0, 1.0);
    hsla_to_rgba_violet: (0.75, 1.0, 0.5, 1.0) => (0.5, 0.0, 1.0, 1.0);
    hsla_to_rgba_black: (0.0, 0.0, 0.0, 1.0) => (0.0, 0.0, 0.0, 1.0);
    hsla_to_rgba_gray: (0.0, 0.0, 0.7, 1.0) => (0.7, 0.7, 0.7, 1.0);
    hsla_to_rgba_alpha_preserved: (0.0, 1.0, 0.25, 0.3) => (0.5, 0.0, 0.0, 0.3);
    hsla_to_rgba_partial_saturation: (0.0, 0.5, 0.5, 1.0) => (0.75, 0.25, 0.25, 1.0);
    hsla_to_rgba_hue_one: (1.0, 1.0, 0.5, 1.0) => (1.0, 0.0, 0.0, 1.0);
}

rgba_to_hsla_tests! {
    rgba_to_hsla_red: (1.0, 0.0, 0.0, 1.0) => (0.0, 1.0, 0.5, 1.0);
    rgba_to_hsla_green: (0.0, 1.0, 0.0, 1.0) => (1.0 / 3.0, 1.0, 0.5, 1.0);
    rgba_to_hsla_blue: (0.0, 0.0, 1.0, 1.0) => (2.0 / 3.0, 1.0, 0.5, 1.0);
    rgba_to_hsla_gray: (0.5, 0.5, 0.5, 1.0) => (0.0, 0.0, 0.5, 1.0);
    rgba_to_hsla_magenta: (1.0, 0.0, 1.0, 1.0) => (5.0 / 6.0, 1.0, 0.5, 1.0);
    rgba_to_hsla_blue_dominant: (0.2, 0.4, 0.6, 0.5) => (0.5833333, 0.5, 0.4, 0.5);
    rgba_to_hsla_light_dominant: (0.9, 0.5, 0.5, 1.0) => (0.0, 0.6666667, 0.7, 1.0);
}

object_fit_tests! {
    object_fit_fill: ObjectFit::Fill, (10.0, 20.0, 100.0, 50.0), (100, 100) => (10.0, 20.0, 100.0, 50.0);
    object_fit_contain_wide_bounds: ObjectFit::Contain, (10.0, 20.0, 100.0, 50.0), (100, 100) => (35.0, 20.0, 50.0, 50.0);
    object_fit_contain_tall_bounds: ObjectFit::Contain, (10.0, 20.0, 50.0, 100.0), (100, 100) => (10.0, 45.0, 50.0, 50.0);
    object_fit_contain_matching_ratio: ObjectFit::Contain, (10.0, 20.0, 100.0, 50.0), (200, 100) => (10.0, 20.0, 100.0, 50.0);
    object_fit_contain_tall_image: ObjectFit::Contain, (10.0, 20.0, 100.0, 50.0), (50, 100) => (47.5, 20.0, 25.0, 50.0);
    object_fit_cover_wide_bounds: ObjectFit::Cover, (10.0, 20.0, 100.0, 50.0), (100, 100) => (10.0, -5.0, 100.0, 100.0);
    object_fit_cover_tall_bounds: ObjectFit::Cover, (10.0, 20.0, 50.0, 100.0), (100, 100) => (-15.0, 20.0, 100.0, 100.0);
    object_fit_scale_down_large_image: ObjectFit::ScaleDown, (10.0, 20.0, 100.0, 50.0), (200, 200) => (35.0, 20.0, 50.0, 50.0);
    object_fit_scale_down_small_image: ObjectFit::ScaleDown, (10.0, 20.0, 100.0, 50.0), (20, 20) => (50.0, 35.0, 20.0, 20.0);
    object_fit_scale_down_fits_by_width: ObjectFit::ScaleDown, (10.0, 20.0, 100.0, 50.0), (50, 25) => (35.0, 32.5, 50.0, 25.0);
    object_fit_none_keeps_image_size: ObjectFit::None, (10.0, 20.0, 100.0, 50.0), (30, 40) => (10.0, 20.0, 30.0, 40.0);
}

#[test]
fn rgba_constructor_preserves_alpha() {
    let color = rgba(0x11223344);
    close(color.r, 0x11 as f32 / 255.0);
    close(color.g, 0x22 as f32 / 255.0);
    close(color.b, 0x33 as f32 / 255.0);
    close(color.a, 0x44 as f32 / 255.0);
}

#[test]
fn rgba_into_u32_packs_channels_in_rgba_order() {
    let color = Rgba {
        r: 1.0,
        g: 0.5,
        b: 0.0,
        a: 1.0,
    };
    assert_eq!(u32::from(color), 0xff7f00ff);
}

#[test]
fn rgba_alpha_replaces_and_clamps() {
    let color = rgba(0x112233ff);
    assert_eq!(color.alpha(0.25).a, 0.25);
    assert_eq!(color.alpha(-1.0).a, 0.0);
    assert_eq!(color.alpha(2.0).a, 1.0);
    assert_eq!(color.alpha(0.25).r, color.r);
    assert_eq!(color.alpha(0.25).g, color.g);
    assert_eq!(color.alpha(0.25).b, color.b);
}

#[test]
fn rgba_opacity_multiplies_and_clamps_factor() {
    let color = Rgba {
        r: 0.2,
        g: 0.4,
        b: 0.6,
        a: 0.8,
    };
    close(color.opacity(0.5).a, 0.4);
    close(color.opacity(2.0).a, 0.8);
    close(color.opacity(-1.0).a, 0.0);
    assert_eq!(color.opacity(0.5).r, color.r);
}

#[test]
fn rgba_blend_opaque_other_returns_other() {
    let base = rgb(0x000000);
    let other = rgb(0xffffff);
    assert_eq!(base.blend(other), other);
}

#[test]
fn rgba_blend_transparent_other_returns_self() {
    let base = rgb(0x112233);
    let other = rgba(0xffffff00);
    assert_eq!(base.blend(other), base);
}

#[test]
fn rgba_blend_partial_alpha_weights_rgb_channels() {
    let base = Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let other = Rgba {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 0.25,
    };
    let blended = base.blend(other);
    close(blended.r, 0.75);
    close(blended.g, 0.0);
    close(blended.b, 0.25);
    close(blended.a, 1.0);
}

#[test]
fn rgba_blend_preserves_receiver_alpha_when_partial() {
    let base = Rgba {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.4,
    };
    let other = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.5,
    };
    assert_eq!(base.blend(other).a, 0.4);
}

#[test]
fn swap_rgba_pa_to_bgra_swaps_red_and_blue_at_full_alpha() {
    let mut color = [10u8, 20, 30, 255];
    crate::swap_rgba_pa_to_bgra(&mut color);
    assert_eq!(color, [30, 20, 10, 255]);
}

#[test]
fn swap_rgba_pa_to_bgra_leaves_rgb_when_alpha_zero() {
    let mut color = [10u8, 20, 30, 0];
    crate::swap_rgba_pa_to_bgra(&mut color);
    assert_eq!(color, [30, 20, 10, 0]);
}

#[test]
fn swap_rgba_pa_to_bgra_unpremultiplies_partial_alpha() {
    let mut color = [32u8, 16, 8, 128];
    crate::swap_rgba_pa_to_bgra(&mut color);
    assert_eq!(color, [15, 31, 63, 128]);
}

#[test]
fn hsla_constructor_clamps_all_channels() {
    assert_eq!(hsla(2.0, -1.0, 3.0, 4.0), hsla(1.0, 0.0, 1.0, 1.0));
    assert_eq!(hsla(-0.5, 2.0, -2.0, -3.0), hsla(0.0, 1.0, 0.0, 0.0));
}

#[test]
fn opaque_grey_clamps_lightness_and_opacity() {
    assert_eq!(crate::opaque_grey(0.5, 0.25), hsla(0.0, 0.0, 0.5, 0.25));
    assert_eq!(crate::opaque_grey(-1.0, 2.0), hsla(0.0, 0.0, 0.0, 1.0));
    assert_eq!(crate::opaque_grey(2.0, -1.0), hsla(0.0, 0.0, 1.0, 0.0));
}

#[test]
fn hsla_is_transparent_and_opaque_only_at_exact_alpha_values() {
    assert!(hsla(0.0, 0.0, 0.0, 0.0).is_transparent());
    assert!(!hsla(0.0, 0.0, 0.0, 0.001).is_transparent());
    assert!(!hsla(0.0, 0.0, 0.0, 1.0).is_transparent());
    assert!(hsla(0.0, 0.0, 0.0, 1.0).is_opaque());
    assert!(!hsla(0.0, 0.0, 0.0, 0.999).is_opaque());
    assert!(!hsla(0.0, 0.0, 0.0, 0.0).is_opaque());
}

#[test]
fn hsla_grayscale_preserves_hue_lightness_and_alpha() {
    let color = hsla(0.25, 0.8, 0.4, 0.6);
    assert_eq!(color.grayscale(), hsla(0.25, 0.0, 0.4, 0.6));
}

#[test]
fn hsla_fade_out_reduces_alpha_by_factor() {
    let mut color = hsla(0.2, 0.5, 0.5, 1.0);
    color.fade_out(0.25);
    close(color.a, 0.75);
    color.fade_out(0.5);
    close(color.a, 0.375);
}

#[test]
fn hsla_fade_out_clamps_factor_to_zero_one() {
    let mut unchanged = hsla(0.2, 0.5, 0.5, 0.8);
    unchanged.fade_out(-2.0);
    close(unchanged.a, 0.8);
    let mut transparent = hsla(0.2, 0.5, 0.5, 0.8);
    transparent.fade_out(2.0);
    assert_eq!(transparent.a, 0.0);
}

#[test]
fn hsla_opacity_returns_new_color_with_scaled_alpha() {
    let color = hsla(0.7, 1.0, 0.5, 0.7);
    let faded = color.opacity(0.16);
    close(faded.a, 0.112);
    assert_eq!(faded.h, color.h);
    assert_eq!(faded.s, color.s);
    assert_eq!(faded.l, color.l);
    assert_eq!(color.a, 0.7);
    assert_eq!(color.opacity(2.0).a, 0.7);
    assert_eq!(color.opacity(-1.0).a, 0.0);
}

#[test]
fn hsla_alpha_replaces_and_clamps_alpha() {
    let color = hsla(0.5, 0.5, 0.5, 0.5);
    assert_eq!(color.alpha(0.25), hsla(0.5, 0.5, 0.5, 0.25));
    assert_eq!(color.alpha(4.0), hsla(0.5, 0.5, 0.5, 1.0));
    assert_eq!(color.alpha(-4.0), hsla(0.5, 0.5, 0.5, 0.0));
}

#[test]
fn hsla_blend_opaque_other_returns_other() {
    let base = red();
    let other = crate::blue();
    assert_eq!(base.blend(other), other);
}

#[test]
fn hsla_blend_transparent_other_returns_self() {
    let base = red();
    let other = transparent_black();
    assert_eq!(base.blend(other), base);
}

#[test]
fn hsla_blend_partial_alpha_converts_through_rgba() {
    let base = red();
    let other = crate::blue().alpha(0.5);
    let blended = base.blend(other);
    close(blended.h, 5.0 / 6.0);
    close(blended.s, 1.0);
    close(blended.l, 0.25);
    close(blended.a, 1.0);
}

#[test]
fn hsla_display_format() {
    let color = hsla(0.5, 0.25, 0.75, 0.5);
    assert_eq!(format!("{color}"), "hsla(180.00, 25.00%, 75.00%, 0.50)");
}

#[test]
fn hsla_ordering_compares_hue_then_saturation_then_lightness_then_alpha() {
    let base = hsla(0.2, 0.3, 0.4, 0.5);
    assert!(hsla(0.1, 0.3, 0.4, 0.5) < base);
    assert!(hsla(0.2, 0.2, 0.4, 0.5) < base);
    assert!(hsla(0.2, 0.3, 0.3, 0.5) < base);
    assert!(hsla(0.2, 0.3, 0.4, 0.4) < base);
    assert_eq!(
        base.cmp(&hsla(0.2, 0.3, 0.4, 0.5)),
        std::cmp::Ordering::Equal
    );
}

#[test]
fn rgba_serialize_rounds_to_eight_digit_hex() {
    let color = Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let json = serde_json::to_string(&color).unwrap();
    assert_eq!(json, "\"#ff0000ff\"");
}

#[test]
fn hsla_serializes_as_rgba_hex() {
    let color = hsla(0.0, 1.0, 0.5, 1.0);
    assert_eq!(serde_json::to_string(&color).unwrap(), "\"#ff0000ff\"");
}

#[test]
fn hsla_deserializes_from_rgba_hex() {
    let parsed: Hsla = serde_json::from_str("\"#00ff00\"").unwrap();
    close(parsed.h, 1.0 / 3.0);
    close(parsed.s, 1.0);
    close(parsed.l, 0.5);
    close(parsed.a, 1.0);
}

#[test]
fn solid_background_returns_solid_color_and_not_transparent() {
    let color = hsla(0.5, 0.5, 0.5, 1.0);
    let background = solid_background(color);
    assert_eq!(background.tag, BackgroundTag::Solid);
    assert_eq!(background.as_solid(), Some(color));
    assert!(!background.is_transparent());
}

#[test]
fn transparent_solid_background_is_transparent() {
    let background = solid_background(transparent_black());
    assert!(background.is_transparent());
    assert_eq!(background.as_solid(), Some(transparent_black()));
}

#[test]
fn background_from_hsla_and_rgba_are_solid() {
    let from_hsla = Background::from(red());
    assert_eq!(from_hsla.tag, BackgroundTag::Solid);
    assert_eq!(from_hsla.as_solid(), Some(red()));
    let from_rgba = Background::from(Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    assert_eq!(from_rgba.tag, BackgroundTag::Solid);
    assert_eq!(from_rgba.as_solid(), Some(red()));
}

#[test]
fn linear_gradient_stores_angle_and_stops() {
    let from = linear_color_stop(red(), 0.0);
    let to = linear_color_stop(crate::blue(), 1.0);
    let background = linear_gradient(90.0, from, to);
    assert_eq!(background.tag, BackgroundTag::LinearGradient);
    assert_eq!(background.gradient_angle_or_pattern_height, 90.0);
    assert_eq!(background.colors, [from, to]);
    assert_eq!(background.as_solid(), None);
}

#[test]
fn linear_gradient_is_transparent_only_when_both_stops_transparent() {
    let opaque = linear_gradient(
        0.0,
        linear_color_stop(red(), 0.0),
        linear_color_stop(crate::blue(), 1.0),
    );
    assert!(!opaque.is_transparent());
    let transparent = linear_gradient(
        0.0,
        linear_color_stop(transparent_black(), 0.0),
        linear_color_stop(transparent_white(), 1.0),
    );
    assert!(transparent.is_transparent());
}

#[test]
fn linear_gradient_opacity_scales_both_stop_colors() {
    let background = linear_gradient(
        45.0,
        linear_color_stop(red(), 0.0),
        linear_color_stop(crate::blue(), 1.0),
    );
    let faded = background.opacity(0.5);
    close(faded.colors[0].color.a, 0.5);
    close(faded.colors[1].color.a, 0.5);
    assert_eq!(faded.colors[0].percentage, 0.0);
    assert_eq!(faded.colors[1].percentage, 1.0);
    assert_eq!(faded.gradient_angle_or_pattern_height, 45.0);
}

#[test]
fn background_opacity_changes_solid_alpha() {
    let background = solid_background(hsla(0.2, 0.4, 0.6, 0.8));
    let faded = background.opacity(0.25);
    close(faded.solid.a, 0.2);
    assert_eq!(faded.solid.h, 0.2);
    assert_eq!(faded.solid.s, 0.4);
    assert_eq!(faded.solid.l, 0.6);
}

#[test]
fn background_opacity_clamps_factor() {
    let background = solid_background(hsla(0.2, 0.4, 0.6, 0.8));
    close(background.opacity(2.0).solid.a, 0.8);
    close(background.opacity(-1.0).solid.a, 0.0);
}

#[test]
fn background_color_space_builder_sets_space() {
    let background = solid_background(red()).color_space(ColorSpace::Oklab);
    assert_eq!(background.color_space, ColorSpace::Oklab);
}

#[test]
fn pattern_slash_background_has_tag_solid_and_height() {
    let background = pattern_slash(red(), 1.0, 1.0);
    assert_eq!(background.tag, BackgroundTag::PatternSlash);
    assert_eq!(background.solid, red());
    assert_eq!(background.gradient_angle_or_pattern_height, 16711680.0);
    assert_eq!(background.as_solid(), None);
    assert!(!background.is_transparent());
}

#[test]
fn pattern_slash_transparent_color_is_transparent() {
    let background = pattern_slash(transparent_black(), 0.5, 0.25);
    assert!(background.is_transparent());
}

#[test]
fn checkerboard_background_has_tag_solid_and_size() {
    let background = checkerboard(red(), 10.0);
    assert_eq!(background.tag, BackgroundTag::Checkerboard);
    assert_eq!(background.solid, red());
    assert_eq!(background.gradient_angle_or_pattern_height, 10.0);
    assert_eq!(background.as_solid(), None);
}

#[test]
fn checkerboard_opacity_changes_solid_alpha() {
    let background = checkerboard(hsla(0.0, 0.0, 0.5, 1.0), 4.0).opacity(0.5);
    close(background.solid.a, 0.5);
    assert_eq!(background.gradient_angle_or_pattern_height, 4.0);
}

#[test]
fn fill_from_hsla_rgba_and_background() {
    let from_hsla = Fill::from(red());
    assert_eq!(from_hsla.color().and_then(|b| b.as_solid()), Some(red()));
    let from_rgba = Fill::from(Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    assert_eq!(from_rgba.color().and_then(|b| b.as_solid()), Some(red()));
    let background = solid_background(crate::blue());
    assert_eq!(Fill::from(background), Fill::Color(background));
}

#[test]
fn style_has_opaque_background_false_without_background() {
    assert!(!Style::default().has_opaque_background());
}

#[test]
fn style_has_opaque_background_true_for_opaque_solid_fill() {
    let mut style = Style::default();
    style.background = Some(Fill::from(red()));
    assert!(style.has_opaque_background());
}

#[test]
fn style_has_opaque_background_false_for_transparent_solid_fill() {
    let mut style = Style::default();
    style.background = Some(Fill::from(transparent_black()));
    assert!(!style.has_opaque_background());
}

#[test]
fn style_has_opaque_background_true_for_opaque_gradient() {
    let mut style = Style::default();
    style.background = Some(Fill::from(linear_gradient(
        0.0,
        linear_color_stop(red(), 0.0),
        linear_color_stop(crate::blue(), 1.0),
    )));
    assert!(style.has_opaque_background());
}

#[test]
fn style_overflow_mask_none_when_both_axes_visible() {
    assert!(
        Style::default()
            .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 50.0), px(16.0))
            .is_none()
    );
}

#[test]
fn style_overflow_mask_x_hidden_clips_with_square_corners() {
    let mut style = Style::default();
    style.overflow.x = Overflow::Hidden;
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(0.0, 0.0, 100.0, 60.0));
    assert_eq!(mask.corner_radii, crate::Corners::default());
}

#[test]
fn style_overflow_mask_both_hidden_defaults_to_bounds() {
    let mut style = Style::default();
    style.overflow.x = Overflow::Hidden;
    style.overflow.y = Overflow::Hidden;
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(0.0, 0.0, 100.0, 60.0));
    assert_eq!(mask.corner_radii, crate::Corners::default());
}

#[test]
fn style_overflow_mask_insets_bounds_by_opaque_border_width() {
    let mut style = Style::default();
    style.overflow.x = Overflow::Hidden;
    style.overflow.y = Overflow::Hidden;
    style.border_color = Some(red());
    style.border_widths = crate::Edges::all(crate::AbsoluteLength::Pixels(px(2.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(2.0, 2.0, 96.0, 56.0));
    assert_eq!(mask.corner_radii, crate::Corners::default());
}

#[test]
fn style_overflow_mask_ignores_transparent_border_width() {
    let mut style = Style::default();
    style.overflow.x = Overflow::Hidden;
    style.overflow.y = Overflow::Hidden;
    style.border_color = Some(transparent_black());
    style.border_widths = crate::Edges::all(crate::AbsoluteLength::Pixels(px(2.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(0.0, 0.0, 100.0, 60.0));
}

#[test]
fn style_overflow_mask_rounded_corner_radii_are_preserved_and_clamped() {
    let mut style = Style::default();
    style.overflow = point(Overflow::Hidden, Overflow::Hidden);
    style.corner_radii = absolute_corners(crate::AbsoluteLength::Pixels(px(12.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(0.0, 0.0, 100.0, 60.0));
    assert_eq!(mask.corner_radii, crate::Corners::all(px(12.0)));
}

#[test]
fn style_overflow_mask_rounded_corner_radii_clamp_to_half_height() {
    let mut style = Style::default();
    style.overflow = point(Overflow::Hidden, Overflow::Hidden);
    style.corner_radii = absolute_corners(crate::AbsoluteLength::Pixels(px(100.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.corner_radii, crate::Corners::all(px(30.0)));
}

#[test]
fn style_overflow_mask_rem_corner_radii_use_rem_size() {
    let mut style = Style::default();
    style.overflow = point(Overflow::Hidden, Overflow::Hidden);
    style.corner_radii = absolute_corners(crate::AbsoluteLength::Rems(crate::rems(1.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(8.0))
        .unwrap();
    assert_eq!(mask.corner_radii, crate::Corners::all(px(8.0)));
}

#[test]
fn style_overflow_mask_x_hidden_uses_border_top_bottom_inset() {
    let mut style = Style::default();
    style.overflow.x = Overflow::Hidden;
    style.border_color = Some(red());
    style.border_widths = crate::Edges::all(crate::AbsoluteLength::Pixels(px(5.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(0.0, 5.0, 100.0, 50.0));
}

#[test]
fn style_overflow_mask_y_hidden_uses_border_left_right_inset() {
    let mut style = Style::default();
    style.overflow.y = Overflow::Hidden;
    style.border_color = Some(red());
    style.border_widths = crate::Edges::all(crate::AbsoluteLength::Pixels(px(5.0)));
    let mask = style
        .overflow_mask(rgb_rect(0.0, 0.0, 100.0, 60.0), px(16.0))
        .unwrap();
    assert_eq!(mask.bounds, rgb_rect(5.0, 0.0, 90.0, 60.0));
}

#[test]
fn text_style_line_height_in_pixels_default_rounds_golden_ratio() {
    let style = TextStyle::default();
    assert_eq!(style.line_height_in_pixels(px(16.0)), px(26.0));
}

#[test]
fn text_style_line_height_absolute_ignores_rem_size() {
    let mut style = TextStyle::default();
    style.line_height = crate::DefiniteLength::Absolute(crate::AbsoluteLength::Pixels(px(20.0)));
    assert_eq!(style.line_height_in_pixels(px(8.0)), px(20.0));
    assert_eq!(style.line_height_in_pixels(px(40.0)), px(20.0));
}

#[test]
fn text_style_line_height_fraction_uses_font_size_and_rem() {
    let mut style = TextStyle::default();
    style.font_size = crate::AbsoluteLength::Rems(crate::rems(2.0));
    style.line_height = crate::relative(1.5);
    assert_eq!(style.line_height_in_pixels(px(10.0)), px(30.0));
}

#[test]
fn text_style_font_copies_font_configuration() {
    let mut style = TextStyle::default();
    style.font_family = "Inter".into();
    style.font_weight = FontWeight::BOLD;
    style.font_style = FontStyle::Italic;
    let font = style.font();
    assert_eq!(
        font,
        Font {
            family: "Inter".into(),
            features: style.font_features,
            fallbacks: None,
            weight: FontWeight::BOLD,
            style: FontStyle::Italic,
        }
    );
}

#[test]
fn text_style_to_run_copies_all_run_properties() {
    let underline = UnderlineStyle {
        thickness: px(2.0),
        color: Some(red()),
        wavy: true,
    };
    let strike = StrikethroughStyle {
        thickness: px(1.0),
        color: Some(crate::blue()),
    };
    let mut style = TextStyle::default();
    style.color = crate::green();
    style.background_color = Some(crate::yellow());
    style.underline = Some(underline);
    style.strikethrough = Some(strike);
    style.font_weight = FontWeight::SEMIBOLD;
    let run = style.to_run(42);
    assert_eq!(run.len, 42);
    assert_eq!(run.color, crate::green());
    assert_eq!(run.background_color, Some(crate::yellow()));
    assert_eq!(run.underline, Some(underline));
    assert_eq!(run.strikethrough, Some(strike));
    assert_eq!(run.font, style.font());
}

#[test]
fn text_style_highlight_applies_font_weight_and_style() {
    let style = TextStyle::default().highlight(HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        font_style: Some(FontStyle::Oblique),
        ..Default::default()
    });
    assert_eq!(style.font_weight, FontWeight::BOLD);
    assert_eq!(style.font_style, FontStyle::Oblique);
}

#[test]
fn text_style_highlight_blends_color_with_default_black() {
    let highlight = HighlightStyle::color(red().alpha(0.5));
    let style = TextStyle::default().highlight(highlight);
    assert_eq!(style.color, black().blend(red().alpha(0.5)));
}

#[test]
fn text_style_highlight_sets_decoration_and_background() {
    let underline = UnderlineStyle {
        thickness: px(1.0),
        color: Some(red()),
        wavy: false,
    };
    let strike = StrikethroughStyle {
        thickness: px(2.0),
        color: Some(crate::blue()),
    };
    let style = TextStyle::default().highlight(HighlightStyle {
        background_color: Some(crate::yellow()),
        underline: Some(underline),
        strikethrough: Some(strike),
        ..Default::default()
    });
    assert_eq!(style.background_color, Some(crate::yellow()));
    assert_eq!(style.underline, Some(underline));
    assert_eq!(style.strikethrough, Some(strike));
}

#[test]
fn text_style_highlight_fades_out_color_alpha() {
    let style = TextStyle::default().highlight(HighlightStyle {
        fade_out: Some(0.5),
        ..Default::default()
    });
    close(style.color.a, 0.5);
}

#[test]
fn highlight_style_from_text_style_copies_fields() {
    let mut text_style = TextStyle::default();
    text_style.color = red();
    text_style.font_weight = FontWeight::BOLD;
    text_style.font_style = FontStyle::Italic;
    text_style.background_color = Some(crate::blue());
    let highlight = HighlightStyle::from(&text_style);
    assert_eq!(highlight.color, Some(red()));
    assert_eq!(highlight.font_weight, Some(FontWeight::BOLD));
    assert_eq!(highlight.font_style, Some(FontStyle::Italic));
    assert_eq!(highlight.background_color, Some(crate::blue()));
    assert_eq!(highlight.fade_out, None);
}

#[test]
fn highlight_style_from_hsla_rgba_weight_and_style() {
    assert_eq!(HighlightStyle::from(red()).color, Some(red()));
    assert_eq!(
        HighlightStyle::from(Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0
        })
        .color,
        Some(red())
    );
    assert_eq!(
        HighlightStyle::from(FontWeight::BOLD).font_weight,
        Some(FontWeight::BOLD)
    );
    assert_eq!(
        HighlightStyle::from(FontStyle::Italic).font_style,
        Some(FontStyle::Italic)
    );
}

#[test]
fn highlight_style_highlight_combines_fade_out_factors() {
    let a = HighlightStyle {
        fade_out: Some(0.5),
        ..Default::default()
    };
    let b = HighlightStyle {
        fade_out: Some(0.5),
        ..Default::default()
    };
    let combined = a.highlight(b);
    close(combined.fade_out.unwrap(), 0.75);
}

#[test]
fn highlight_style_highlight_overrides_optional_properties() {
    let a = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        font_style: Some(FontStyle::Italic),
        background_color: Some(red()),
        ..Default::default()
    };
    let b = HighlightStyle {
        font_weight: Some(FontWeight::LIGHT),
        background_color: Some(crate::blue()),
        ..Default::default()
    };
    let combined = a.highlight(b);
    assert_eq!(combined.font_weight, Some(FontWeight::LIGHT));
    assert_eq!(combined.font_style, Some(FontStyle::Italic));
    assert_eq!(combined.background_color, Some(crate::blue()));
}

#[test]
fn highlight_style_highlight_blends_colors() {
    let combined =
        HighlightStyle::color(red()).highlight(HighlightStyle::color(crate::blue().alpha(0.5)));
    assert_eq!(combined.color, Some(red().blend(crate::blue().alpha(0.5))));
}

#[test]
fn font_weight_display_and_arithmetic() {
    assert_eq!(format!("{}", FontWeight(700.0)), "700");
    assert_eq!(FontWeight(500.0) + FontWeight(200.0), FontWeight(700.0));
    assert_eq!(FontWeight(700.0) - FontWeight(200.0), FontWeight(500.0));
    assert_eq!(FontWeight::from(600.0), FontWeight(600.0));
}

#[test]
fn font_helpers_set_bold_and_italic() {
    let font = crate::font("Inter");
    assert_eq!(font.family, "Inter");
    assert_eq!(font.weight, FontWeight::NORMAL);
    assert_eq!(font.style, FontStyle::Normal);
    let bold_italic = font.bold().italic();
    assert_eq!(bold_italic.weight, FontWeight::BOLD);
    assert_eq!(bold_italic.style, FontStyle::Italic);
}

#[test]
fn styled_refinement_sets_layout_and_spacing_values() {
    let refinement = StyleRefinement::default()
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .p(px(8.0))
        .px(px(12.0))
        .w(px(100.0))
        .h(px(50.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(red())
        .bg(crate::blue())
        .opacity(0.5);
    let mut style = Style::default();
    style.refine(&refinement);
    assert_eq!(style.display, crate::Display::Flex);
    assert_eq!(style.flex_direction, crate::FlexDirection::Column);
    assert_eq!(style.align_items, Some(crate::AlignItems::Center));
    assert_eq!(
        style.justify_content,
        Some(crate::JustifyContent::SpaceBetween)
    );
    assert_eq!(
        style.gap,
        size(
            crate::DefiniteLength::from(px(4.0)),
            crate::DefiniteLength::from(px(4.0))
        )
    );
    assert_eq!(style.padding.top, crate::DefiniteLength::from(px(8.0)));
    assert_eq!(style.padding.left, crate::DefiniteLength::from(px(12.0)));
    assert_eq!(style.size.width, crate::Length::from(px(100.0)));
    assert_eq!(style.size.height, crate::Length::from(px(50.0)));
    assert_eq!(
        style.corner_radii,
        absolute_corners(crate::AbsoluteLength::Pixels(px(6.0)))
    );
    assert_eq!(
        style.border_widths.top,
        crate::AbsoluteLength::Pixels(px(1.0))
    );
    assert_eq!(style.border_color, Some(red()));
    assert_eq!(style.background, Some(Fill::from(crate::blue())));
    assert_eq!(style.opacity, Some(0.5));
}

#[test]
fn styled_refinement_sets_text_properties() {
    let refinement = StyleRefinement::default()
        .text_color(crate::green())
        .font_weight(FontWeight::BOLD)
        .text_size(px(18.0))
        .italic()
        .underline()
        .line_height(px(24.0))
        .text_center()
        .whitespace_nowrap();
    let mut style = Style::default();
    style.refine(&refinement);
    let text_refinement = style.text_style().unwrap();
    assert_eq!(text_refinement.color, Some(crate::green()));
    assert_eq!(text_refinement.font_weight, Some(FontWeight::BOLD));
    assert_eq!(
        text_refinement.font_size,
        Some(crate::AbsoluteLength::Pixels(px(18.0)))
    );
    assert_eq!(text_refinement.font_style, Some(FontStyle::Italic));
    assert!(text_refinement.underline.is_some());
    assert_eq!(
        text_refinement.line_height,
        Some(crate::DefiniteLength::Absolute(
            crate::AbsoluteLength::Pixels(px(24.0))
        ))
    );
    assert_eq!(text_refinement.text_align, Some(TextAlign::Center));
    assert_eq!(text_refinement.white_space, Some(WhiteSpace::Nowrap));
}

#[test]
fn style_refine_preserves_existing_values_when_refinement_is_none() {
    let mut style = Style::default();
    style.display = crate::Display::Grid;
    style.opacity = Some(0.25);
    style.refine(&StyleRefinement::default().flex());
    assert_eq!(style.display, crate::Display::Flex);
    assert_eq!(style.opacity, Some(0.25));
}
