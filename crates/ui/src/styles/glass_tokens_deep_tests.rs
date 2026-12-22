use super::*;
use gpui::point;
use std::time::Duration;

macro_rules! motion_case {
    ($name:ident, $millis:expr, $reduce:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let duration = Duration::from_millis($millis);
            assert_eq!(
                glass_motion_duration(duration, $reduce),
                Duration::from_millis($expected)
            );
        }
    };
}

motion_case!(motion_zero_normal, 0, false, 0);
motion_case!(motion_zero_reduced, 0, true, 0);
motion_case!(motion_one_ms_normal, 1, false, 1);
motion_case!(motion_one_ms_reduced, 1, true, 0);
motion_case!(motion_short_normal, 120, false, 120);
motion_case!(motion_short_reduced, 120, true, 0);
motion_case!(motion_long_normal, 220, false, 220);
motion_case!(motion_long_reduced, 220, true, 0);
motion_case!(motion_hour_normal, 3_600_000, false, 3_600_000);
motion_case!(motion_hour_reduced, 3_600_000, true, 0);

#[test]
fn glass_highlight_is_an_eight_percent_white_inset() {
    let highlight = glass_highlight();
    assert_eq!(highlight, hsla(0., 0., 1., 0.08));
    assert_eq!(highlight.s, 0.);
    assert_eq!(highlight.l, 1.);
    assert_eq!(highlight.a, GLASS_HIGHLIGHT_OPACITY);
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
glass_radius_case!(glass_bar_blur_is_twenty, GLASS_BLUR_RADIUS, 20.);
glass_radius_case!(
    glass_composer_blur_is_twenty_four,
    GLASS_COMPOSER_BLUR_RADIUS,
    24.
);
glass_radius_case!(glass_text_size_is_fifteen, GLASS_TEXT_SIZE, 15.);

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
fn glass_composer_blurs_four_pixels_more_than_a_bar() {
    assert_eq!(GLASS_COMPOSER_BLUR_RADIUS - GLASS_BLUR_RADIUS, px(4.));
}

#[test]
fn glass_motion_short_is_120_ms() {
    assert_eq!(GLASS_MOTION_SHORT, Duration::from_millis(120));
}

#[test]
fn glass_motion_long_is_220_ms() {
    assert_eq!(GLASS_MOTION_LONG, Duration::from_millis(220));
}

#[test]
fn glass_motion_long_is_slower_than_short() {
    assert!(GLASS_MOTION_LONG > GLASS_MOTION_SHORT);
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
fn hero_glass_floating_shadow_has_two_non_inset_layers() {
    let shadows = glass_floating_shadow();
    assert_eq!(shadows.len(), 2);
    assert!(shadows.iter().all(|shadow| !shadow.inset));
    assert_eq!(shadows[0].offset, point(px(0.), px(8.)));
    assert_eq!(shadows[0].blur_radius, px(24.));
    assert_eq!(shadows[0].spread_radius, px(-4.));
    assert_eq!(shadows[0].color.a, 0.18);
    assert_eq!(shadows[1].offset, point(px(0.), px(2.)));
    assert_eq!(shadows[1].blur_radius, px(6.));
    assert_eq!(shadows[1].spread_radius, px(-2.));
    assert_eq!(shadows[1].color.a, 0.12);
}

#[test]
fn glass_floating_shadow_contact_layer_is_tighter_than_the_drop() {
    let shadows = glass_floating_shadow();
    assert!(shadows[0].offset.y > shadows[1].offset.y);
    assert!(shadows[0].blur_radius > shadows[1].blur_radius);
    assert!(shadows[0].color.a > shadows[1].color.a);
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
