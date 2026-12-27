use super::*;

#[test]
fn glass_highlight_is_sixteen_percent_white_in_dark_and_seventy_percent_in_light() {
    let dark = glass_highlight_for(false);
    assert_eq!(dark, hsla(0., 0., 1., 0.16));
    assert_eq!(dark.a, GLASS_HIGHLIGHT_DARK);
    let light = glass_highlight_for(true);
    assert_eq!(light, hsla(0., 0., 1., 0.7));
    assert_eq!(light.a, GLASS_HIGHLIGHT_LIGHT);
    assert_eq!(dark.s, 0.);
    assert_eq!(dark.l, 1.);
}

macro_rules! glass_radius_case {
    ($name:ident, $constant:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($constant, px($expected));
        }
    };
}

glass_radius_case!(glass_radius_xsmall_is_four, GLASS_RADIUS_XSMALL, 4.);
glass_radius_case!(glass_radius_small_is_six, GLASS_RADIUS_SMALL, 6.);
glass_radius_case!(glass_radius_medium_is_eight, GLASS_RADIUS_MEDIUM, 8.);
glass_radius_case!(glass_radius_large_is_twelve, GLASS_RADIUS_LARGE, 12.);
glass_radius_case!(glass_radius_xlarge_is_sixteen, GLASS_RADIUS_XLARGE, 16.);
glass_radius_case!(glass_blur_is_forty, GLASS_BLUR_RADIUS, 40.);
glass_radius_case!(glass_bar_blur_is_twenty, BAR_BLUR_RADIUS, 20.);
glass_radius_case!(glass_text_size_is_fifteen, GLASS_TEXT_SIZE, 15.);

#[test]
fn glass_tints_follow_the_surface_kind() {
    assert_eq!(POPUP_TINT_DARK, 0.42);
    assert_eq!(POPUP_TINT_LIGHT, 0.5);
    assert_eq!(DIALOG_TINT_DARK, 0.5);
    assert_eq!(DIALOG_TINT_LIGHT, 0.6);
    assert_eq!(BAR_TINT, 0.6);
}

#[test]
fn glass_radii_are_strictly_ordered() {
    let radii = [
        GLASS_RADIUS_XSMALL,
        GLASS_RADIUS_SMALL,
        GLASS_RADIUS_MEDIUM,
        GLASS_RADIUS_LARGE,
        GLASS_RADIUS_XLARGE,
    ];
    for pair in radii.windows(2) {
        assert!(pair[0] < pair[1]);
    }
}

#[test]
fn glass_controls_are_translucent_in_all_states() {
    for is_light in [false, true] {
        let colors = ToolbarWidgetColors::glass(is_light);
        for fill in [colors.rest, colors.hover, colors.open] {
            assert!(fill.a > 0. && fill.a < 1.);
            assert_eq!(fill.s, 0.);
            assert_eq!(fill.l, 1.);
        }
    }
}

#[test]
fn dark_glass_controls_keep_the_alpha_ladder() {
    let colors = ToolbarWidgetColors::glass(false);
    assert_eq!(colors.rest.a, 0.06);
    assert_eq!(colors.hover.a, 0.1);
    assert_eq!(colors.open.a, 0.14);
    assert_eq!(colors.hairline.a, 0.12);
    assert_eq!(colors.border, colors.hairline);
}

#[test]
fn light_glass_controls_keep_the_alpha_ladder() {
    let colors = ToolbarWidgetColors::glass(true);
    assert_eq!(colors.rest.a, 0.5);
    assert_eq!(colors.hover.a, 0.75);
    assert_eq!(colors.open.a, 0.9);
    assert_eq!(colors.hairline.a, 0.1);
    assert_eq!(colors.hairline.h, 0.);
    assert_eq!(colors.border, colors.hairline);
}

#[test]
fn light_glass_hairline_is_black_and_dark_glass_hairline_is_white() {
    assert_eq!(ToolbarWidgetColors::glass(true).hairline.l, 0.);
    assert_eq!(ToolbarWidgetColors::glass(false).hairline.l, 1.);
}

#[test]
fn glass_text_line_height_is_22_and_a_half_pixels() {
    assert_eq!(GLASS_LINE_HEIGHT, 1.5);
    assert_eq!(GLASS_TEXT_SIZE * GLASS_LINE_HEIGHT, px(22.5));
}

#[test]
fn glass_text_line_height_is_larger_than_its_size() {
    assert!(GLASS_LINE_HEIGHT > 1.);
}

#[test]
fn glass_dark_and_light_control_fill_arrays_have_three_states() {
    assert_eq!(DARK_CONTROL_FILLS, [0.06, 0.1, 0.14]);
    assert_eq!(LIGHT_CONTROL_FILLS, [0.5, 0.75, 0.9]);
}

#[test]
fn light_glass_fills_are_more_opaque_than_dark_glass_fills() {
    for (light, dark) in LIGHT_CONTROL_FILLS.into_iter().zip(DARK_CONTROL_FILLS) {
        assert!(light > dark);
    }
}
