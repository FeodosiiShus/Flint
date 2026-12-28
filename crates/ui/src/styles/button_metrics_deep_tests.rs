use super::*;
use crate::{ButtonMetrics, ButtonSize, IconSize};
use gpui::{px, rems};
use theme::UiDensity;

macro_rules! metrics_case {
    ($name:ident, $size:expr, $density:expr, $height:expr, $icon_side:expr, $padding:expr, $gap:expr, $min_width:expr) => {
        #[test]
        fn $name() {
            let metrics = ButtonMetrics::for_size($size, $density);
            assert_eq!(metrics.height, px($height));
            assert_eq!(metrics.icon_button_side, px($icon_side));
            assert_eq!(metrics.horizontal_padding, $padding);
            assert_eq!(metrics.icon_gap, $gap);
            assert_eq!(metrics.minimum_width, $min_width);
        }
    };
}

metrics_case!(
    default_metrics_compact,
    ButtonSize::Default,
    UiDensity::Compact,
    22.,
    22.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    default_metrics_default,
    ButtonSize::Default,
    UiDensity::Default,
    22.,
    22.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    default_metrics_comfortable,
    ButtonSize::Default,
    UiDensity::Comfortable,
    22.,
    22.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    compact_metrics_compact,
    ButtonSize::Compact,
    UiDensity::Compact,
    18.,
    20.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    compact_metrics_default,
    ButtonSize::Compact,
    UiDensity::Default,
    18.,
    20.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    compact_metrics_comfortable,
    ButtonSize::Compact,
    UiDensity::Comfortable,
    18.,
    20.,
    Some(px(6.)),
    Some(px(6.)),
    None
);
metrics_case!(
    medium_metrics_compact,
    ButtonSize::Medium,
    UiDensity::Compact,
    24.,
    24.,
    Some(px(14.)),
    Some(px(6.)),
    Some(px(72.))
);
metrics_case!(
    medium_metrics_default,
    ButtonSize::Medium,
    UiDensity::Default,
    28.,
    28.,
    Some(px(14.)),
    Some(px(6.)),
    Some(px(72.))
);
metrics_case!(
    medium_metrics_comfortable,
    ButtonSize::Medium,
    UiDensity::Comfortable,
    28.,
    28.,
    Some(px(14.)),
    Some(px(6.)),
    Some(px(72.))
);
metrics_case!(
    large_metrics_compact,
    ButtonSize::Large,
    UiDensity::Compact,
    32.,
    32.,
    None,
    None,
    None
);
metrics_case!(
    large_metrics_default,
    ButtonSize::Large,
    UiDensity::Default,
    32.,
    32.,
    None,
    None,
    None
);
metrics_case!(
    large_metrics_comfortable,
    ButtonSize::Large,
    UiDensity::Comfortable,
    32.,
    32.,
    None,
    None,
    None
);
metrics_case!(
    none_metrics_compact,
    ButtonSize::None,
    UiDensity::Compact,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);
metrics_case!(
    none_metrics_default,
    ButtonSize::None,
    UiDensity::Default,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);
metrics_case!(
    none_metrics_comfortable,
    ButtonSize::None,
    UiDensity::Comfortable,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);

macro_rules! icon_button_side_case {
    ($name:ident, $size:expr, $density:expr, $icon:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(icon_button_side($size, $density, px($icon)), px($expected));
        }
    };
}

icon_button_side_case!(
    icon_side_default_small_icon,
    ButtonSize::Default,
    UiDensity::Default,
    10.,
    22.
);
icon_button_side_case!(
    icon_side_default_equal_icon,
    ButtonSize::Default,
    UiDensity::Default,
    22.,
    22.
);
icon_button_side_case!(
    icon_side_default_large_icon,
    ButtonSize::Default,
    UiDensity::Default,
    40.,
    40.
);
icon_button_side_case!(
    icon_side_compact_small_icon,
    ButtonSize::Compact,
    UiDensity::Default,
    10.,
    20.
);
icon_button_side_case!(
    icon_side_compact_equal_icon,
    ButtonSize::Compact,
    UiDensity::Default,
    20.,
    20.
);
icon_button_side_case!(
    icon_side_compact_large_icon,
    ButtonSize::Compact,
    UiDensity::Default,
    40.,
    40.
);
icon_button_side_case!(
    icon_side_medium_small_icon,
    ButtonSize::Medium,
    UiDensity::Default,
    10.,
    28.
);
icon_button_side_case!(
    icon_side_medium_compact_small_icon,
    ButtonSize::Medium,
    UiDensity::Compact,
    10.,
    24.
);
icon_button_side_case!(
    icon_side_medium_compact_large_icon,
    ButtonSize::Medium,
    UiDensity::Compact,
    40.,
    40.
);
icon_button_side_case!(
    icon_side_large_small_icon,
    ButtonSize::Large,
    UiDensity::Default,
    10.,
    32.
);
icon_button_side_case!(
    icon_side_large_large_icon,
    ButtonSize::Large,
    UiDensity::Default,
    48.,
    48.
);
icon_button_side_case!(
    icon_side_none_small_icon,
    ButtonSize::None,
    UiDensity::Default,
    10.,
    16.
);
icon_button_side_case!(
    icon_side_none_large_icon,
    ButtonSize::None,
    UiDensity::Default,
    24.,
    24.
);
icon_button_side_case!(
    icon_side_zero_icon_keeps_box,
    ButtonSize::Default,
    UiDensity::Default,
    0.,
    22.
);

macro_rules! exact_size_case {
    ($name:ident, $side:expr, $rem:expr, $expected_rem:expr) => {
        #[test]
        fn $name() {
            let icon = exact_icon_size(px($side), px($rem));
            let IconSize::Custom(actual) = icon else {
                panic!("exact_icon_size must return a custom rem size");
            };
            assert!((f32::from(actual.0) - $expected_rem).abs() < 1e-6);
            let rendered = f32::from(actual.0) * $rem;
            assert!((rendered - $side).abs() < 1e-4);
        }
    };
}

exact_size_case!(exact_size_16_at_rem_16, 16., 16., 1.);
exact_size_case!(exact_size_16_at_rem_15, 16., 15., 16. / 15.);
exact_size_case!(exact_size_20_at_rem_15, 20., 15., 4. / 3.);
exact_size_case!(exact_size_12_at_rem_13, 12., 13., 12. / 13.);
exact_size_case!(exact_size_32_at_rem_20, 32., 20., 1.6);
exact_size_case!(exact_size_0_at_rem_15, 0., 15., 0.);
exact_size_case!(exact_size_17_5_at_rem_14, 17.5, 14., 1.25);

macro_rules! icon_button_icon_size_case {
    ($name:ident, $requested:expr, $rem:expr, $expected_rem:expr) => {
        #[test]
        fn $name() {
            let icon = icon_button_icon_size($requested, px($rem));
            let IconSize::Custom(actual) = icon else {
                panic!("expected custom 16 px icon");
            };
            assert!((f32::from(actual.0) - $expected_rem).abs() < 1e-6);
        }
    };
}

icon_button_icon_size_case!(small_icon_uses_16_at_rem_16, IconSize::Small, 16., 1.);
icon_button_icon_size_case!(
    small_icon_uses_16_at_rem_15,
    IconSize::Small,
    15.,
    16. / 15.
);
icon_button_icon_size_case!(
    small_icon_uses_16_at_rem_13,
    IconSize::Small,
    13.,
    16. / 13.
);
icon_button_icon_size_case!(small_icon_uses_16_at_rem_20, IconSize::Small, 20., 0.8);
icon_button_icon_size_case!(medium_icon_uses_16_at_rem_16, IconSize::Medium, 16., 1.);
icon_button_icon_size_case!(
    medium_icon_uses_16_at_rem_15,
    IconSize::Medium,
    15.,
    16. / 15.
);
icon_button_icon_size_case!(
    medium_icon_uses_16_at_rem_13,
    IconSize::Medium,
    13.,
    16. / 13.
);
icon_button_icon_size_case!(medium_icon_uses_16_at_rem_20, IconSize::Medium, 20., 0.8);

#[test]
fn indicator_icon_is_not_rewritten_by_icon_button() {
    assert!(matches!(
        icon_button_icon_size(IconSize::Indicator, px(15.)),
        IconSize::Indicator
    ));
}

#[test]
fn xsmall_icon_is_not_rewritten_by_icon_button() {
    assert!(matches!(
        icon_button_icon_size(IconSize::XSmall, px(15.)),
        IconSize::XSmall
    ));
}

#[test]
fn xlarge_icon_is_not_rewritten_by_icon_button() {
    assert!(matches!(
        icon_button_icon_size(IconSize::XLarge, px(15.)),
        IconSize::XLarge
    ));
}

#[test]
fn custom_icon_is_not_rewritten_by_icon_button() {
    let requested = IconSize::Custom(rems(2.));
    let result = icon_button_icon_size(requested, px(15.));
    assert_eq!(result.rems(), requested.rems());
}

macro_rules! icon_button_icon_side_case {
    ($name:ident, $requested:expr, $rem:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(icon_button_icon_side($requested, px($rem)), px($expected));
        }
    };
}

icon_button_icon_side_case!(icon_side_small_at_13, IconSize::Small, 13., 16.);
icon_button_icon_side_case!(icon_side_small_at_15, IconSize::Small, 15., 16.);
icon_button_icon_side_case!(icon_side_small_at_20, IconSize::Small, 20., 16.);
icon_button_icon_side_case!(icon_side_medium_at_13, IconSize::Medium, 13., 16.);
icon_button_icon_side_case!(icon_side_medium_at_15, IconSize::Medium, 15., 16.);
icon_button_icon_side_case!(icon_side_medium_at_20, IconSize::Medium, 20., 16.);
icon_button_icon_side_case!(icon_side_indicator_at_15, IconSize::Indicator, 15., 10.);
icon_button_icon_side_case!(icon_side_xsmall_at_15, IconSize::XSmall, 15., 12.);
icon_button_icon_side_case!(icon_side_xlarge_at_15, IconSize::XLarge, 15., 48.);
icon_button_icon_side_case!(
    icon_side_custom_2_at_15,
    IconSize::Custom(rems(2.)),
    15.,
    30.
);
icon_button_icon_side_case!(
    icon_side_custom_half_at_20,
    IconSize::Custom(rems(0.5)),
    20.,
    10.
);

#[test]
fn default_toolbar_icon_is_sixteen_pixels() {
    assert_eq!(TOOLBAR_ICON_SIDE, px(16.));
}

#[test]
fn medium_button_is_the_only_size_with_a_minimum_width() {
    for size in [
        ButtonSize::Default,
        ButtonSize::Compact,
        ButtonSize::Medium,
        ButtonSize::Large,
        ButtonSize::None,
    ] {
        let metrics = ButtonMetrics::for_size(size, UiDensity::Default);
        assert_eq!(metrics.minimum_width.is_some(), size == ButtonSize::Medium);
    }
}

#[test]
fn only_large_and_none_buttons_have_no_icon_gap() {
    for size in [
        ButtonSize::Default,
        ButtonSize::Compact,
        ButtonSize::Medium,
        ButtonSize::Large,
        ButtonSize::None,
    ] {
        let metrics = ButtonMetrics::for_size(size, UiDensity::Default);
        assert_eq!(
            metrics.icon_gap.is_none(),
            matches!(size, ButtonSize::Large | ButtonSize::None)
        );
    }
}

#[test]
fn toolbar_button_padding_is_smaller_than_form_button_padding() {
    let toolbar = ButtonMetrics::for_size(ButtonSize::Default, UiDensity::Default);
    let form = ButtonMetrics::for_size(ButtonSize::Medium, UiDensity::Default);
    assert_eq!(toolbar.horizontal_padding, Some(px(6.)));
    assert_eq!(form.horizontal_padding, Some(px(14.)));
    assert_eq!(toolbar.icon_gap, Some(px(6.)));
    assert_eq!(form.icon_gap, Some(px(6.)));
}

#[test]
fn button_metrics_never_have_a_smaller_icon_button_than_their_height() {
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
            let metrics = ButtonMetrics::for_size(size, density);
            assert!(
                metrics.icon_button_side >= metrics.height,
                "icon button side {:?} is smaller than height {:?}",
                metrics.icon_button_side,
                metrics.height
            );
        }
    }
}
