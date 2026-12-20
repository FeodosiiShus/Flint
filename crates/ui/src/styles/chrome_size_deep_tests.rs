use super::*;
use crate::{ButtonMetrics, ButtonSize, IconSize};
use gpui::rems;

macro_rules! icon_scale_case {
    ($name:ident, $pixels:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let actual = icon_scale(px($pixels));
            assert!(
                (actual - $expected).abs() < 1e-6,
                "{actual} != {}",
                $expected
            );
        }
    };
}

icon_scale_case!(icon_scale_zero, 0., 0.);
icon_scale_case!(icon_scale_one, 1., 1. / 14.);
icon_scale_case!(icon_scale_seven, 7., 0.5);
icon_scale_case!(icon_scale_ten, 10., 10. / 14.);
icon_scale_case!(icon_scale_twelve, 12., 12. / 14.);
icon_scale_case!(icon_scale_fourteen, 14., 1.);
icon_scale_case!(icon_scale_sixteen, 16., 16. / 14.);
icon_scale_case!(icon_scale_seventeen, 17., 17. / 14.);
icon_scale_case!(icon_scale_eighteen, 18., 18. / 14.);
icon_scale_case!(icon_scale_twenty, 20., 20. / 14.);
icon_scale_case!(icon_scale_twenty_one, 21., 1.5);
icon_scale_case!(icon_scale_twenty_four, 24., 24. / 14.);
icon_scale_case!(icon_scale_twenty_eight, 28., 2.);
icon_scale_case!(icon_scale_thirty_two, 32., 32. / 14.);
icon_scale_case!(icon_scale_fractional, 17.5, 1.25);
icon_scale_case!(icon_scale_negative, -14., -1.);

macro_rules! scaled_icon_px_case {
    ($name:ident, $default:expr, $configured:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(scaled_icon_px($default, px($configured)), px($expected));
        }
    };
}

scaled_icon_px_case!(
    scaled_indicator_at_ten,
    IconSize::Indicator,
    10.,
    10. * 10. / 14.
);
scaled_icon_px_case!(scaled_indicator_at_fourteen, IconSize::Indicator, 14., 10.);
scaled_icon_px_case!(
    scaled_indicator_at_twenty,
    IconSize::Indicator,
    20.,
    20. * 10. / 14.
);
scaled_icon_px_case!(scaled_xsmall_at_ten, IconSize::XSmall, 10., 12. * 10. / 14.);
scaled_icon_px_case!(
    scaled_xsmall_at_twelve,
    IconSize::XSmall,
    12.,
    12. * 12. / 14.
);
scaled_icon_px_case!(
    scaled_xsmall_at_sixteen,
    IconSize::XSmall,
    16.,
    16. * 12. / 14.
);
scaled_icon_px_case!(scaled_small_at_ten, IconSize::Small, 10., 10.);
scaled_icon_px_case!(scaled_small_at_fourteen, IconSize::Small, 14., 14.);
scaled_icon_px_case!(scaled_small_at_eighteen, IconSize::Small, 18., 18.);
scaled_icon_px_case!(scaled_small_at_twenty, IconSize::Small, 20., 20.);
scaled_icon_px_case!(scaled_medium_at_ten, IconSize::Medium, 10., 16. * 10. / 14.);
scaled_icon_px_case!(scaled_medium_at_fourteen, IconSize::Medium, 14., 16.);
scaled_icon_px_case!(
    scaled_medium_at_sixteen,
    IconSize::Medium,
    16.,
    16. * 16. / 14.
);
scaled_icon_px_case!(
    scaled_medium_at_twenty,
    IconSize::Medium,
    20.,
    20. * 16. / 14.
);
scaled_icon_px_case!(
    scaled_xlarge_at_twelve,
    IconSize::XLarge,
    12.,
    12. * 48. / 14.
);
scaled_icon_px_case!(
    scaled_custom_one_at_fourteen,
    IconSize::Custom(rems(1.)),
    14.,
    15.
);
scaled_icon_px_case!(
    scaled_custom_one_at_twenty_eight,
    IconSize::Custom(rems(1.)),
    28.,
    30.
);
scaled_icon_px_case!(
    scaled_custom_half_at_fourteen,
    IconSize::Custom(rems(0.5)),
    14.,
    7.5
);
scaled_icon_px_case!(
    scaled_custom_quarter_at_ten,
    IconSize::Custom(rems(0.25)),
    10.,
    0.25 * 15. * 10. / 14.
);

macro_rules! scaled_icon_size_case {
    ($name:ident, $default:expr, $configured:expr, $font:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let icon = scaled_icon_size($default, px($configured), px($font));
            let rendered = f32::from(icon.rems().0) * $font;
            assert!(
                (rendered - $expected).abs() < 1e-4,
                "{rendered} != {}",
                $expected
            );
        }
    };
}

scaled_icon_size_case!(scaled_size_small_at_12_font, IconSize::Small, 12., 12., 12.);
scaled_icon_size_case!(scaled_size_small_at_15_font, IconSize::Small, 12., 15., 12.);
scaled_icon_size_case!(scaled_size_small_at_20_font, IconSize::Small, 12., 20., 12.);
scaled_icon_size_case!(
    scaled_size_small_at_15_font_configured_20,
    IconSize::Small,
    20.,
    15.,
    20.
);
scaled_icon_size_case!(
    scaled_size_small_at_24_font_configured_32,
    IconSize::Small,
    32.,
    24.,
    32.
);
scaled_icon_size_case!(
    scaled_size_medium_at_12_font,
    IconSize::Medium,
    14.,
    12.,
    16.
);
scaled_icon_size_case!(
    scaled_size_medium_at_15_font,
    IconSize::Medium,
    14.,
    15.,
    16.
);
scaled_icon_size_case!(
    scaled_size_medium_at_20_font,
    IconSize::Medium,
    21.,
    20.,
    24.
);
scaled_icon_size_case!(
    scaled_size_indicator_at_13_font,
    IconSize::Indicator,
    14.,
    13.,
    10.
);
scaled_icon_size_case!(
    scaled_size_indicator_at_15_font_configured_20,
    IconSize::Indicator,
    20.,
    15.,
    20. * 10. / 14.
);
scaled_icon_size_case!(
    scaled_size_xsmall_at_15_font,
    IconSize::XSmall,
    18.,
    15.,
    18. * 12. / 14.
);
scaled_icon_size_case!(
    scaled_size_custom_at_20_font,
    IconSize::Custom(rems(1.)),
    14.,
    20.,
    15.
);

macro_rules! icon_size_from_px_case {
    ($name:ident, $size:expr, $font:expr, $expected_rem:expr) => {
        #[test]
        fn $name() {
            let icon = icon_size_from_px(px($size), px($font));
            assert!((f32::from(icon.rems().0) - $expected_rem).abs() < 1e-6);
            let rendered = f32::from(icon.rems().0) * $font;
            assert!((rendered - $size).abs() < 1e-4);
        }
    };
}

icon_size_from_px_case!(size_from_px_zero, 0., 15., 0.);
icon_size_from_px_case!(size_from_px_one, 1., 15., 1. / 15.);
icon_size_from_px_case!(size_from_px_ten, 10., 15., 10. / 15.);
icon_size_from_px_case!(size_from_px_fourteen_at_font_fourteen, 14., 14., 1.);
icon_size_from_px_case!(size_from_px_fifteen_at_font_fifteen, 15., 15., 1.);
icon_size_from_px_case!(size_from_px_twenty_at_font_fifteen, 20., 15., 20. / 15.);
icon_size_from_px_case!(size_from_px_twenty_at_font_twenty, 20., 20., 1.);
icon_size_from_px_case!(size_from_px_thirty_two_at_font_sixteen, 32., 16., 2.);

macro_rules! button_height_case {
    ($name:ident, $size:expr, $density:expr, $icon:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(button_height($size, px($icon), $density), px($expected));
        }
    };
}

button_height_case!(
    default_button_keeps_22_for_small_icon,
    ButtonSize::Default,
    UiDensity::Default,
    10.,
    22.
);
button_height_case!(
    default_button_keeps_22_for_14_icon,
    ButtonSize::Default,
    UiDensity::Default,
    14.,
    22.
);
button_height_case!(
    default_button_grows_for_16_icon,
    ButtonSize::Default,
    UiDensity::Default,
    16.,
    24.
);
button_height_case!(
    default_button_grows_for_20_icon,
    ButtonSize::Default,
    UiDensity::Default,
    20.,
    28.
);
button_height_case!(
    default_button_grows_for_32_icon,
    ButtonSize::Default,
    UiDensity::Default,
    32.,
    40.
);
button_height_case!(
    compact_button_keeps_18_for_small_icon,
    ButtonSize::Compact,
    UiDensity::Default,
    8.,
    18.
);
button_height_case!(
    compact_button_grows_for_20_icon,
    ButtonSize::Compact,
    UiDensity::Default,
    20.,
    28.
);
button_height_case!(
    medium_button_default_is_28,
    ButtonSize::Medium,
    UiDensity::Default,
    16.,
    28.
);
button_height_case!(
    medium_button_default_grows_for_24_icon,
    ButtonSize::Medium,
    UiDensity::Default,
    24.,
    32.
);
button_height_case!(
    medium_button_compact_is_24,
    ButtonSize::Medium,
    UiDensity::Compact,
    16.,
    24.
);
button_height_case!(
    medium_button_compact_grows_for_20_icon,
    ButtonSize::Medium,
    UiDensity::Compact,
    20.,
    28.
);
button_height_case!(
    large_button_is_32_for_small_icon,
    ButtonSize::Large,
    UiDensity::Default,
    16.,
    32.
);
button_height_case!(
    large_button_grows_for_24_icon,
    ButtonSize::Large,
    UiDensity::Default,
    24.,
    32.
);
button_height_case!(
    large_button_grows_for_26_icon,
    ButtonSize::Large,
    UiDensity::Default,
    26.,
    34.
);
button_height_case!(
    none_size_button_keeps_16_for_small_icon,
    ButtonSize::None,
    UiDensity::Default,
    4.,
    16.
);
button_height_case!(
    none_size_button_grows_for_10_icon,
    ButtonSize::None,
    UiDensity::Default,
    10.,
    18.
);
button_height_case!(
    compact_medium_follows_density,
    ButtonSize::Medium,
    UiDensity::Compact,
    4.,
    24.
);
button_height_case!(
    comfortable_medium_follows_default_height,
    ButtonSize::Medium,
    UiDensity::Comfortable,
    4.,
    28.
);

macro_rules! square_side_case {
    ($name:ident, $icon_size:expr, $icon_px:expr, $padding:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                square_side(px($icon_size), px($icon_px), px($padding)),
                px($expected)
            );
        }
    };
}

square_side_case!(square_side_icon_minimum_wins, 16., 14., 2., 24.);
square_side_case!(square_side_equal_minimums, 16., 20., 2., 24.);
square_side_case!(square_side_pixel_minimum_wins, 10., 22., 2., 26.);
square_side_case!(square_side_zero_padding_uses_icon, 20., 24., 0., 28.);
square_side_case!(square_side_grows_with_icon, 12., 30., 2., 34.);
square_side_case!(square_side_fractional_padding, 16., 20., 2.5, 25.);
square_side_case!(square_side_large_icon, 24., 40., 4., 48.);
square_side_case!(square_side_zero_icon, 16., 0., 2., 24.);
square_side_case!(square_side_negative_icon_px, 16., -100., 1., 24.);
square_side_case!(square_side_string_padding, 16., 30., 6., 42.);

macro_rules! header_height_case {
    ($name:ident, $height:expr, $fallback:expr, $button:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                header_height($height, px($fallback), px($button)),
                px($expected)
            );
        }
    };
}

header_height_case!(header_height_uses_tab_bar_fallback, None, 30., 20., 30.);
header_height_case!(
    header_height_keeps_explicit_height,
    Some(px(40.)),
    30.,
    20.,
    40.
);
header_height_case!(header_height_grows_for_button, Some(px(24.)), 30., 30., 31.);
header_height_case!(header_height_fallback_grows_for_button, None, 24., 30., 31.);
header_height_case!(
    header_height_border_is_one_pixel,
    Some(px(30.)),
    30.,
    29.,
    30.
);
header_height_case!(
    header_height_button_30_makes_31,
    Some(px(31.)),
    30.,
    30.,
    31.
);
header_height_case!(
    header_height_zero_button_keeps_height,
    Some(px(0.)),
    30.,
    0.,
    1.
);
header_height_case!(
    header_height_fractional_height_kept,
    Some(px(40.5)),
    30.,
    20.,
    40.5
);

#[test]
fn chrome_constants_match_the_intellij_chrome_metrics() {
    assert_eq!(DEFAULT_ICON_PX, 14.);
    assert_eq!(BUTTON_ICON_PADDING, px(8.));
    assert_eq!(PANEL_HEADER_BORDER, px(1.));
}

#[test]
fn chrome_regions_are_distinct() {
    let regions = [
        ChromeRegion::TitleBar,
        ChromeRegion::TabBar,
        ChromeRegion::Toolbar,
        ChromeRegion::Panel,
    ];
    for (ix, region) in regions.iter().enumerate() {
        for other in &regions[ix + 1..] {
            assert_ne!(region, other);
        }
    }
}

#[test]
fn chrome_button_height_grows_for_icons_taller_than_the_default_button() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        for size in [
            ButtonSize::Default,
            ButtonSize::Compact,
            ButtonSize::Medium,
            ButtonSize::Large,
            ButtonSize::None,
        ] {
            let baseline = ButtonMetrics::for_size(size, density).height;
            assert_eq!(button_height(size, px(0.), density), baseline.max(px(8.)));
            assert_eq!(button_height(size, px(16.), density), baseline.max(px(24.)));
        }
    }
}

#[test]
fn panel_header_has_a_one_pixel_border_below_its_content() {
    assert_eq!(PANEL_HEADER_BORDER, px(1.));
    let with_border = header_height(Some(px(25.)), px(30.), px(24.));
    assert_eq!(with_border, px(25.));
}
