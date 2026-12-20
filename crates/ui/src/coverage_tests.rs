use chrono::{Duration, NaiveDate, NaiveDateTime};
use gpui::{Bounds, DevicePixels, Hsla, Size, hsla, point, px, rems, size};
use theme::UiDensity;

use crate::utils::{
    CornerSolver, DateTimeType, SearchInputWidth, apca_contrast, calculate_contrast_ratio,
    capitalize, ensure_minimum_contrast, format_distance, inner_corner_radius,
    replace_control_characters, replace_control_characters_remapping_offsets,
};
use crate::{
    BALLOON_CONTENT_INSETS, BALLOON_MAX_VISIBLE_ACTIONS, BALLOON_METRICS,
    BALLOON_THREE_LINE_METRICS, BALLOON_TWO_LINE_METRICS, BackgroundImageAlignment,
    BackgroundImageMode, BalloonLayoutMetrics, ButtonMetrics, ButtonSize, ButtonStyle,
    CLOSE_BUTTON_HOVER_ALPHA, COMPONENT_CORNER_RADII, CloseButtonSize, Color, ComponentCornerRadii,
    DialogWidth, ElevationIndex, GLASS_BLUR_RADIUS, GLASS_COMPOSER_BLUR_RADIUS,
    GLASS_HIGHLIGHT_OPACITY, GLASS_ISLAND_INSET, GLASS_ISLAND_RADIUS, GLASS_LINE_HEIGHT,
    GLASS_MOTION_LONG, GLASS_MOTION_SHORT, GLASS_RADIUS_LARGE, GLASS_RADIUS_MEDIUM,
    GLASS_RADIUS_SMALL, GLASS_RADIUS_XLARGE, GLASS_RADIUS_XSMALL, GLASS_TEXT_SIZE, HeadlineSize,
    IconName, IconSize, PlatformStyle, PopupRowMetrics, PopupRowStyle, SurfaceKind,
    SurfaceMaterial, TOOLBAR_ICON_SIDE, TextSize, TintColor, ToggleState, ToolbarWidgetColors,
    background_image_rects, capsule_radius, composer_blur_radius, concentric_radius,
    exact_icon_size, git_hosting_provider_icon, glass_floating_shadow, glass_highlight,
    glass_motion_duration, icon_button_icon_side, icon_button_icon_size, icon_button_side,
    rems_from_px,
};

fn hex(hex: u32) -> Hsla {
    gpui::rgb(hex).into()
}

macro_rules! capitalize_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(capitalize($input), $expected);
        }
    };
}

capitalize_case!(capitalize_empty_string, "", "");
capitalize_case!(capitalize_lowercase_word, "hello", "Hello");
capitalize_case!(capitalize_uppercase_word, "WORLD", "WORLD");
capitalize_case!(capitalize_single_letter, "a", "A");
capitalize_case!(capitalize_leading_space, " hello", " hello");
capitalize_case!(capitalize_digit, "1st", "1st");
capitalize_case!(capitalize_unicode_letter, "élan", "Élan");
capitalize_case!(capitalize_sharp_s, "ßeta", "SSeta");

macro_rules! control_char_case {
    ($name:ident, $code:expr) => {
        #[test]
        fn $name() {
            let character = char::from_u32($code).unwrap();
            let expected = if $code == 0x0A {
                '\u{23ce}'
            } else {
                char::from_u32(0x2400 + $code).unwrap()
            };
            let input = format!("x{character}y");
            let output = replace_control_characters(&input);
            let expected_text = format!("x{expected}y");
            assert_eq!(output.as_ref(), expected_text.as_str());
            assert_eq!(output.chars().count(), input.chars().count());
        }
    };
}

control_char_case!(control_00, 0x00);
control_char_case!(control_01, 0x01);
control_char_case!(control_02, 0x02);
control_char_case!(control_03, 0x03);
control_char_case!(control_04, 0x04);
control_char_case!(control_05, 0x05);
control_char_case!(control_06, 0x06);
control_char_case!(control_07, 0x07);
control_char_case!(control_08, 0x08);
control_char_case!(control_09, 0x09);
control_char_case!(control_0a_newline, 0x0A);
control_char_case!(control_0b, 0x0B);
control_char_case!(control_0c, 0x0C);
control_char_case!(control_0d, 0x0D);
control_char_case!(control_0e, 0x0E);
control_char_case!(control_0f, 0x0F);
control_char_case!(control_10, 0x10);
control_char_case!(control_11, 0x11);
control_char_case!(control_12, 0x12);
control_char_case!(control_13, 0x13);
control_char_case!(control_14, 0x14);
control_char_case!(control_15, 0x15);
control_char_case!(control_16, 0x16);
control_char_case!(control_17, 0x17);
control_char_case!(control_18, 0x18);
control_char_case!(control_19, 0x19);
control_char_case!(control_1a, 0x1A);
control_char_case!(control_1b, 0x1B);
control_char_case!(control_1c, 0x1C);
control_char_case!(control_1d, 0x1D);
control_char_case!(control_1e, 0x1E);
control_char_case!(control_1f, 0x1F);

#[test]
fn delete_character_becomes_delete_symbol() {
    assert_eq!(replace_control_characters("a\x7fb"), "a␡b");
}

#[test]
fn c1_control_0080_is_left_alone() {
    assert_eq!(replace_control_characters("a\u{0080}b"), "a\u{0080}b");
}

#[test]
fn c1_control_0085_is_left_alone() {
    assert_eq!(replace_control_characters("a\u{0085}b"), "a\u{0085}b");
}

#[test]
fn c1_control_009f_is_left_alone() {
    assert_eq!(replace_control_characters("a\u{009f}b"), "a\u{009f}b");
}

#[test]
fn printable_text_borrows_unchanged() {
    for text in ["", "main.rs", "héllo 🚀", "path/to/file.rs"] {
        assert!(matches!(
            replace_control_characters(text),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(replace_control_characters(text), text);
    }
}

#[test]
fn mixed_printable_and_control_characters_are_replaced() {
    assert_eq!(replace_control_characters("é\tü\r\n🚀"), "é␉ü␍⏎🚀");
}

#[test]
fn remapping_without_controls_returns_none_and_keeps_offsets() {
    let mut offsets = vec![0, 2, 5];
    assert_eq!(
        replace_control_characters_remapping_offsets("main.rs", &mut offsets),
        None
    );
    assert_eq!(offsets, vec![0, 2, 5]);
}

#[test]
fn remapping_tab_moves_offsets_by_two() {
    let mut offsets = vec![0, 1, 2];
    let replaced = replace_control_characters_remapping_offsets("a\tb", &mut offsets).unwrap();
    assert_eq!(replaced, "a␉b");
    assert_eq!(offsets, vec![0, 1, 4]);
}

#[test]
fn remapping_multiple_controls_shifts_each() {
    let mut offsets = vec![0, 2, 4];
    let replaced = replace_control_characters_remapping_offsets("a\tb\tc", &mut offsets).unwrap();
    assert_eq!(replaced, "a␉b␉c");
    assert_eq!(offsets, vec![0, 4, 8]);
}

#[test]
fn remapping_around_multibyte_characters() {
    let mut offsets = vec![0, 2, 5];
    let replaced = replace_control_characters_remapping_offsets("é\tü", &mut offsets).unwrap();
    assert_eq!(replaced, "é␉ü");
    assert_eq!(offsets, vec![0, 2, 7]);
}

#[test]
fn remapping_end_offset_points_past_last_character() {
    let mut offsets = vec!["a\tb".len()];
    let replaced = replace_control_characters_remapping_offsets("a\tb", &mut offsets).unwrap();
    assert_eq!(offsets, vec![replaced.len()]);
}

#[test]
fn remapping_clamps_offsets_past_end() {
    let mut offsets = vec![999];
    let replaced = replace_control_characters_remapping_offsets("a\tb", &mut offsets).unwrap();
    assert_eq!(offsets, vec![replaced.len()]);
}

#[test]
fn remapping_with_empty_offsets_still_replaces_text() {
    let mut offsets = Vec::new();
    let replaced =
        replace_control_characters_remapping_offsets("line\nbreak", &mut offsets).unwrap();
    assert_eq!(replaced, "line⏎break");
    assert!(offsets.is_empty());
}

#[test]
fn remapping_newline_offsets() {
    let mut offsets = vec![0, 4, 5, 10];
    let replaced =
        replace_control_characters_remapping_offsets("line\nbreak", &mut offsets).unwrap();
    assert_eq!(offsets, vec![0, 4, 7, 12]);
    assert_eq!(replaced, "line⏎break");
}

#[test]
fn remapping_delete_character_offsets() {
    let mut offsets = vec![1, 2];
    let replaced = replace_control_characters_remapping_offsets("a\x7fb", &mut offsets).unwrap();
    assert_eq!(replaced, "a␡b");
    assert_eq!(offsets, vec![1, 4]);
}

#[test]
fn remapping_consecutive_controls() {
    let mut offsets = vec![0, 1, 2, 3];
    let replaced = replace_control_characters_remapping_offsets("\t\r\n", &mut offsets).unwrap();
    assert_eq!(replaced, "␉␍⏎");
    assert_eq!(offsets, vec![0, 3, 6, 9]);
}

#[test]
fn remapping_offsets_stay_on_char_boundaries() {
    for text in ["a\nb", "\r\n\t", "é\nü", "🚀\t🚀", "a\x7fb"] {
        let mut offsets: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
        let replaced = replace_control_characters_remapping_offsets(text, &mut offsets).unwrap();
        for offset in offsets {
            assert!(
                replaced.is_char_boundary(offset),
                "{text:?} -> {replaced:?}"
            );
        }
    }
}

#[test]
fn remapping_agrees_with_replacement_variant() {
    for text in ["main.rs", "a\nb", "\r\n\t", "é\nü", "🚀\t🚀"] {
        let replaced = replace_control_characters_remapping_offsets(text, &mut []);
        let simple = replace_control_characters(text);
        match replaced {
            Some(replaced) => assert_eq!(replaced, simple.as_ref()),
            None => assert!(matches!(simple, std::borrow::Cow::Borrowed(_))),
        }
    }
}

#[test]
fn contrast_ratio_white_on_black_is_maximum() {
    assert!((calculate_contrast_ratio(hex(0xffffff), hex(0x000000)) - 21.0).abs() < 0.01);
}

#[test]
fn contrast_ratio_is_symmetric() {
    for (a, b) in [
        (0xffffff, 0x000000),
        (0xff0000, 0x00ff00),
        (0x123456, 0xabcdef),
        (0x777777, 0xffffff),
        (0x00ff00, 0x0000ff),
    ] {
        let forward = calculate_contrast_ratio(hex(a), hex(b));
        let reverse = calculate_contrast_ratio(hex(b), hex(a));
        assert!((forward - reverse).abs() < 1e-5, "{a:x} vs {b:x}");
    }
}

macro_rules! contrast_pair_case {
    ($name:ident, $fg:expr, $bg:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let ratio = calculate_contrast_ratio(hex($fg), hex($bg));
            assert!(
                (ratio - $expected).abs() < 0.05,
                "$fg on $bg: expected $expected, got {ratio}"
            );
        }
    };
}

contrast_pair_case!(contrast_white_on_red, 0xffffff, 0xff0000, 3.998);
contrast_pair_case!(contrast_red_on_white, 0xff0000, 0xffffff, 3.998);
contrast_pair_case!(contrast_black_on_red, 0x000000, 0xff0000, 5.252);
contrast_pair_case!(contrast_white_on_green, 0xffffff, 0x00ff00, 1.372);
contrast_pair_case!(contrast_black_on_green, 0x000000, 0x00ff00, 15.304);
contrast_pair_case!(contrast_white_on_blue, 0xffffff, 0x0000ff, 8.592);
contrast_pair_case!(contrast_black_on_blue, 0x000000, 0x0000ff, 2.444);
contrast_pair_case!(contrast_white_on_mid_gray, 0xffffff, 0x808080, 3.949);
contrast_pair_case!(contrast_black_on_mid_gray, 0x000000, 0x808080, 5.318);
contrast_pair_case!(contrast_white_on_dark_gray, 0xffffff, 0x333333, 12.63);
contrast_pair_case!(contrast_black_on_light_gray, 0x000000, 0xcccccc, 13.08);
contrast_pair_case!(contrast_red_on_green, 0xff0000, 0x00ff00, 2.914);

macro_rules! contrast_identity_case {
    ($name:ident, $color:expr) => {
        #[test]
        fn $name() {
            let ratio = calculate_contrast_ratio(hex($color), hex($color));
            assert!((ratio - 1.0).abs() < 0.001);
        }
    };
}

contrast_identity_case!(contrast_identity_white, 0xffffff);
contrast_identity_case!(contrast_identity_black, 0x000000);
contrast_identity_case!(contrast_identity_red, 0xff0000);
contrast_identity_case!(contrast_identity_gray, 0x808080);

#[test]
fn contrast_ratio_ignores_alpha() {
    let opaque = calculate_contrast_ratio(hex(0xffffff), hex(0x000000));
    let translucent = calculate_contrast_ratio(
        hsla(0., 0., 1., 1.),
        Hsla {
            a: 0.2,
            ..hsla(0., 0., 0., 1.)
        },
    );
    assert!((opaque - translucent).abs() < 1e-5);
}

#[test]
fn contrast_ratio_increases_as_text_darkens_on_white() {
    let white = hex(0xffffff);
    let mut previous = 0.;
    for level in [0.8, 0.6, 0.4, 0.2, 0.0] {
        let ratio = calculate_contrast_ratio(hsla(0., 0., level, 1.), white);
        assert!(ratio > previous, "level {level}");
        previous = ratio;
    }
}

#[test]
fn apca_black_on_white_is_positive_and_high() {
    let contrast = apca_contrast(hsla(0., 0., 0., 1.), hsla(0., 0., 1., 1.));
    assert!(contrast > 100., "got {contrast}");
}

#[test]
fn apca_white_on_black_is_negative_and_high() {
    let contrast = apca_contrast(hsla(0., 0., 1., 1.), hsla(0., 0., 0., 1.));
    assert!(contrast < -100., "got {contrast}");
}

#[test]
fn apca_same_color_is_near_zero() {
    let gray = hsla(0., 0., 0.5, 1.);
    assert!(apca_contrast(gray, gray).abs() < 1.0);
}

#[test]
fn apca_is_not_commutative() {
    let black = hsla(0., 0., 0., 1.);
    let white = hsla(0., 0., 1., 1.);
    let forward = apca_contrast(black, white);
    let reverse = apca_contrast(white, black);
    assert!((forward + reverse).abs() > 1.0);
}

#[test]
fn apca_dark_text_on_light_background_is_positive() {
    for (text, background) in [
        (0x000000, 0xffffff),
        (0x222222, 0xcccccc),
        (0x112233, 0xeeeeee),
        (0x553300, 0xffffee),
    ] {
        let contrast = apca_contrast(hex(text), hex(background));
        assert!(contrast > 20., "{text:x} on {background:x}: {contrast}");
    }
}

#[test]
fn apca_light_text_on_dark_background_is_negative() {
    for (text, background) in [
        (0xffffff, 0x000000),
        (0xdddddd, 0x222222),
        (0xeeeeee, 0x112233),
        (0xffffaa, 0x332211),
    ] {
        let contrast = apca_contrast(hex(text), hex(background));
        assert!(contrast < -20., "{text:x} on {background:x}: {contrast}");
    }
}

#[test]
fn apca_low_contrast_pairs_roll_out_to_zero() {
    assert_eq!(
        apca_contrast(hsla(0., 0., 0.5, 1.), hsla(0., 0., 0.51, 1.)),
        0.0
    );
}

#[test]
fn ensure_minimum_contrast_zero_or_negative_is_identity() {
    let fg = hsla(0., 0., 0.9, 0.7);
    let bg = hsla(0., 0., 1., 1.);
    assert_eq!(ensure_minimum_contrast(fg, bg, 0.), fg);
    assert_eq!(ensure_minimum_contrast(fg, bg, -5.), fg);
}

#[test]
fn ensure_minimum_contrast_keeps_contrasting_color() {
    let fg = hsla(0., 0., 0., 1.);
    let bg = hsla(0., 0., 1., 1.);
    assert_eq!(ensure_minimum_contrast(fg, bg, 75.), fg);
}

#[test]
fn ensure_minimum_contrast_lightens_dark_text_on_black() {
    let fg = hsla(0., 0., 0.1, 1.);
    let bg = hsla(0., 0., 0., 1.);
    let adjusted = ensure_minimum_contrast(fg, bg, 45.);
    assert!(apca_contrast(adjusted, bg).abs() >= 45.);
    assert_eq!(adjusted.a, fg.a);
}

#[test]
fn ensure_minimum_contrast_darkens_light_text_on_white() {
    let fg = hsla(0., 0., 0.9, 1.);
    let bg = hsla(0., 0., 1., 1.);
    let adjusted = ensure_minimum_contrast(fg, bg, 45.);
    assert!(apca_contrast(adjusted, bg).abs() >= 45.);
    assert_eq!(adjusted.a, fg.a);
}

#[test]
fn ensure_minimum_contrast_preserves_alpha() {
    for alpha in [0.2, 0.5, 0.8] {
        let fg = hsla(0.2, 0.5, 0.5, alpha);
        let bg = hsla(0., 0., 1., 1.);
        let adjusted = ensure_minimum_contrast(fg, bg, 60.);
        assert_eq!(adjusted.a, alpha);
    }
}

#[test]
fn ensure_minimum_contrast_reaches_requested_threshold_on_light_background() {
    let bg = hsla(0., 0., 0.95, 1.);
    let fg = hsla(0.6, 0.8, 0.6, 1.);
    let adjusted = ensure_minimum_contrast(fg, bg, 75.);
    assert!(
        apca_contrast(adjusted, bg).abs() >= 75.,
        "adjusted {adjusted:?}"
    );
}

#[test]
fn ensure_minimum_contrast_reaches_requested_threshold_on_dark_background() {
    let bg = hsla(0., 0., 0.05, 1.);
    let fg = hsla(0.1, 0.7, 0.4, 1.);
    let adjusted = ensure_minimum_contrast(fg, bg, 75.);
    assert!(
        apca_contrast(adjusted, bg).abs() >= 75.,
        "adjusted {adjusted:?}"
    );
}

#[test]
fn ensure_minimum_contrast_preserves_hue_when_adjusting_lightness() {
    let bg = hsla(0., 0., 1., 1.);
    let fg = hsla(0.3, 0.6, 0.8, 1.);
    let adjusted = ensure_minimum_contrast(fg, bg, 50.);
    assert_eq!(adjusted.h, fg.h);
}

macro_rules! inner_radius_case {
    ($name:ident, $radius:expr, $border:expr, $padding:expr, $self_border:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let result =
                inner_corner_radius(px($radius), px($border), px($padding), px($self_border));
            assert_eq!(result, px($expected));
        }
    };
}

inner_radius_case!(inner_radius_simple, 16., 1., 4., 0., 11.);
inner_radius_case!(inner_radius_with_self_border, 16., 1., 4., 2., 13.);
inner_radius_case!(inner_radius_clamps_at_zero, 8., 1., 10., 0., 0.);
inner_radius_case!(inner_radius_clamps_negative_border, 4., 10., 4., 2., 0.);
inner_radius_case!(inner_radius_zero_inputs, 0., 0., 0., 0., 0.);
inner_radius_case!(inner_radius_equal_radius_and_padding, 12., 0., 12., 0., 0.);
inner_radius_case!(inner_radius_self_border_lifts, 12., 0., 12., 3., 3.);
inner_radius_case!(inner_radius_large_values, 100., 2., 8., 1., 91.);

#[test]
fn corner_solver_root_level_is_clamped_radius() {
    let solver = CornerSolver::new(px(20.), px(2.), px(4.));
    assert_eq!(solver.corner_radius(0), px(14.));
}

#[test]
fn corner_solver_root_never_goes_negative() {
    let solver = CornerSolver::new(px(4.), px(2.), px(4.));
    assert_eq!(solver.corner_radius(0), px(0.));
}

#[test]
fn corner_solver_nested_levels_subtract_child_insets() {
    let solver = CornerSolver::new(px(24.), px(1.), px(3.))
        .add_child(px(2.), px(4.))
        .add_child(px(1.), px(2.))
        .add_child(px(0.), px(0.));
    assert_eq!(solver.corner_radius(0), px(20.));
    assert_eq!(solver.corner_radius(1), px(14.));
    assert_eq!(solver.corner_radius(2), px(11.));
}

#[test]
fn corner_solver_level_beyond_children_is_zero() {
    let solver = CornerSolver::new(px(24.), px(1.), px(3.)).add_child(px(2.), px(4.));
    assert_eq!(solver.corner_radius(3), px(0.));
    assert_eq!(solver.corner_radius(99), px(0.));
}

#[test]
fn corner_solver_without_children_returns_zero_for_deeper_levels() {
    let solver = CornerSolver::new(px(20.), px(0.), px(0.));
    assert_eq!(solver.corner_radius(1), px(0.));
    assert_eq!(solver.corner_radius(2), px(0.));
}

#[test]
fn corner_solver_stops_at_zero_when_insets_exhaust_radius() {
    let solver = CornerSolver::new(px(10.), px(0.), px(0.))
        .add_child(px(4.), px(4.))
        .add_child(px(2.), px(2.))
        .add_child(px(0.), px(0.));
    assert_eq!(solver.corner_radius(1), px(2.));
    assert_eq!(solver.corner_radius(2), px(0.));
}

#[test]
fn corner_solver_level_one_subtracts_child_border_and_padding() {
    let solver = CornerSolver::new(px(16.), px(1.), px(4.))
        .add_child(px(2.), px(3.))
        .add_child(px(0.), px(0.));
    assert_eq!(solver.corner_radius(0), px(11.));
    assert_eq!(solver.corner_radius(1), px(6.));
    assert_eq!(
        inner_corner_radius(px(16.), px(1.), px(4.), px(0.)),
        px(11.)
    );
    assert_eq!(
        inner_corner_radius(px(16.), px(1.), px(4.), px(2.)),
        px(13.)
    );
}

macro_rules! search_width_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(SearchInputWidth::calc_width(px($input)), px($expected));
        }
    };
}

search_width_case!(search_width_zero, 0., 0.);
search_width_case!(search_width_small, 320., 320.);
search_width_case!(search_width_threshold_minus_one, 1199., 1199.);
search_width_case!(search_width_threshold, 1200., 1200.);
search_width_case!(search_width_above_threshold, 1500., 1200.);
search_width_case!(search_width_very_large, 10000., 1200.);
search_width_case!(search_width_fractional, 800.5, 800.5);

#[test]
fn search_width_constants_match_expected_values() {
    assert_eq!(SearchInputWidth::THRESHOLD_WIDTH, px(1200.));
    assert_eq!(SearchInputWidth::MAX_WIDTH, px(1200.));
}

fn base_date() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2020, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
}

macro_rules! distance_case {
    ($name:ident, $delta:expr, $seconds:expr, $suffix:expr, $hide:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let date = base_date() + Duration::seconds($delta);
            let formatted = format_distance(
                DateTimeType::Naive(date),
                base_date(),
                $seconds,
                $suffix,
                $hide,
            );
            assert_eq!(formatted, $expected);
        }
    };
}

distance_case!(
    distance_zero_no_seconds,
    0,
    false,
    true,
    false,
    "less than a minute ago"
);
distance_case!(
    distance_past_29s_no_seconds,
    -29,
    false,
    true,
    false,
    "less than a minute ago"
);
distance_case!(
    distance_past_30s_no_seconds,
    -30,
    false,
    true,
    false,
    "1 minute ago"
);
distance_case!(
    distance_past_89s_no_seconds,
    -89,
    false,
    true,
    false,
    "1 minute ago"
);
distance_case!(
    distance_past_90s_no_seconds,
    -90,
    false,
    true,
    false,
    "1 minutes ago"
);
distance_case!(
    distance_past_119s_no_seconds,
    -119,
    false,
    true,
    false,
    "1 minutes ago"
);
distance_case!(
    distance_past_120s_no_seconds,
    -120,
    false,
    true,
    false,
    "2 minutes ago"
);
distance_case!(
    distance_past_2699s_no_seconds,
    -2699,
    false,
    true,
    false,
    "44 minutes ago"
);
distance_case!(
    distance_past_2700s_no_seconds,
    -2700,
    false,
    true,
    false,
    "about 1 hour ago"
);
distance_case!(
    distance_past_5399s_no_seconds,
    -5399,
    false,
    true,
    false,
    "about 1 hour ago"
);
distance_case!(
    distance_past_5400s_no_seconds,
    -5400,
    false,
    true,
    false,
    "about 1 hours ago"
);
distance_case!(
    distance_past_7200s_no_seconds,
    -7200,
    false,
    true,
    false,
    "about 2 hours ago"
);
distance_case!(
    distance_past_86399s_no_seconds,
    -86399,
    false,
    true,
    false,
    "about 23 hours ago"
);
distance_case!(
    distance_past_86400s_no_seconds,
    -86400,
    false,
    true,
    false,
    "1 day ago"
);
distance_case!(
    distance_past_172799s_no_seconds,
    -172799,
    false,
    true,
    false,
    "1 day ago"
);
distance_case!(
    distance_past_172800s_no_seconds,
    -172800,
    false,
    true,
    false,
    "2 days ago"
);
distance_case!(
    distance_past_2591999s_no_seconds,
    -2591999,
    false,
    true,
    false,
    "29 days ago"
);
distance_case!(
    distance_past_2592000s_no_seconds,
    -2592000,
    false,
    true,
    false,
    "about 1 month ago"
);
distance_case!(
    distance_past_5183999s_no_seconds,
    -5183999,
    false,
    true,
    false,
    "about 1 month ago"
);
distance_case!(
    distance_past_5184000s_no_seconds,
    -5184000,
    false,
    true,
    false,
    "about 2 months ago"
);
distance_case!(
    distance_past_7775999s_no_seconds,
    -7775999,
    false,
    true,
    false,
    "about 2 months ago"
);
distance_case!(
    distance_past_7776000s_no_seconds,
    -7776000,
    false,
    true,
    false,
    "3 months ago"
);
distance_case!(
    distance_past_31539999s_no_seconds,
    -31539999,
    false,
    true,
    false,
    "12 months ago"
);
distance_case!(
    distance_past_31540000s_no_seconds,
    -31540000,
    false,
    true,
    false,
    "about 1 year ago"
);
distance_case!(
    distance_past_39424999s_no_seconds,
    -39424999,
    false,
    true,
    false,
    "about 1 year ago"
);
distance_case!(
    distance_past_39425000s_no_seconds,
    -39425000,
    false,
    true,
    false,
    "over 1 year ago"
);
distance_case!(
    distance_past_55194999s_no_seconds,
    -55194999,
    false,
    true,
    false,
    "over 1 year ago"
);
distance_case!(
    distance_past_55195000s_no_seconds,
    -55195000,
    false,
    true,
    false,
    "almost 2 years ago"
);
distance_case!(
    distance_past_63079999s_no_seconds,
    -63079999,
    false,
    true,
    false,
    "almost 2 years ago"
);
distance_case!(
    distance_past_63080000s_no_seconds,
    -63080000,
    false,
    true,
    false,
    "about 2 years ago"
);
distance_case!(
    distance_past_100000000s_no_seconds,
    -100000000,
    false,
    true,
    false,
    "about 3 years ago"
);
distance_case!(
    distance_past_130000000s_no_seconds,
    -130000000,
    false,
    true,
    false,
    "about 4 years ago"
);
distance_case!(
    distance_past_150000000s_no_seconds,
    -150000000,
    false,
    true,
    false,
    "almost 5 years ago"
);
distance_case!(
    distance_past_160854000s_no_seconds,
    -160854000,
    false,
    true,
    false,
    "about 5 years ago"
);
distance_case!(
    distance_past_236550000s_no_seconds,
    -236550000,
    false,
    true,
    false,
    "over 7 years ago"
);
distance_case!(
    distance_past_249166000s_no_seconds,
    -249166000,
    false,
    true,
    false,
    "almost 8 years ago"
);

distance_case!(
    distance_seconds_3,
    -3,
    true,
    true,
    false,
    "less than 5 seconds ago"
);
distance_case!(
    distance_seconds_4,
    -4,
    true,
    true,
    false,
    "less than 5 seconds ago"
);
distance_case!(
    distance_seconds_5,
    -5,
    true,
    true,
    false,
    "less than 10 seconds ago"
);
distance_case!(
    distance_seconds_9,
    -9,
    true,
    true,
    false,
    "less than 10 seconds ago"
);
distance_case!(
    distance_seconds_10,
    -10,
    true,
    true,
    false,
    "less than 20 seconds ago"
);
distance_case!(
    distance_seconds_19,
    -19,
    true,
    true,
    false,
    "less than 20 seconds ago"
);
distance_case!(
    distance_seconds_20,
    -20,
    true,
    true,
    false,
    "half a minute ago"
);
distance_case!(
    distance_seconds_39,
    -39,
    true,
    true,
    false,
    "half a minute ago"
);
distance_case!(
    distance_seconds_40,
    -40,
    true,
    true,
    false,
    "less than a minute ago"
);
distance_case!(
    distance_seconds_59,
    -59,
    true,
    true,
    false,
    "less than a minute ago"
);
distance_case!(distance_seconds_60, -60, true, true, false, "1 minute ago");
distance_case!(distance_seconds_89, -89, true, true, false, "1 minute ago");

distance_case!(
    distance_hide_seconds_3,
    -3,
    true,
    true,
    true,
    "5 seconds ago"
);
distance_case!(
    distance_hide_seconds_7,
    -7,
    true,
    true,
    true,
    "10 seconds ago"
);
distance_case!(
    distance_hide_seconds_15,
    -15,
    true,
    true,
    true,
    "20 seconds ago"
);
distance_case!(
    distance_hide_seconds_30,
    -30,
    true,
    true,
    true,
    "half a minute ago"
);
distance_case!(
    distance_hide_seconds_50,
    -50,
    true,
    true,
    true,
    "a minute ago"
);
distance_case!(
    distance_hide_minutes_90,
    -90,
    false,
    true,
    true,
    "1 minutes ago"
);
distance_case!(distance_hide_hour, -2700, false, true, true, "1 hour ago");
distance_case!(
    distance_hide_hours_plural,
    -5400,
    false,
    true,
    true,
    "1 hours ago"
);
distance_case!(distance_hide_day, -86400, false, true, true, "1 day ago");
distance_case!(
    distance_hide_month,
    -2592000,
    false,
    true,
    true,
    "1 month ago"
);
distance_case!(
    distance_hide_two_months,
    -5184000,
    false,
    true,
    true,
    "2 months ago"
);
distance_case!(
    distance_hide_three_months,
    -7776000,
    false,
    true,
    true,
    "3 months ago"
);
distance_case!(
    distance_hide_year,
    -31540000,
    false,
    true,
    true,
    "1 year ago"
);
distance_case!(
    distance_hide_over_year,
    -39425000,
    false,
    true,
    true,
    "1 year ago"
);
distance_case!(
    distance_hide_two_years,
    -55195000,
    false,
    true,
    true,
    "2 years ago"
);
distance_case!(
    distance_hide_two_years_later,
    -63080000,
    false,
    true,
    true,
    "2 years ago"
);
distance_case!(
    distance_hide_eight_years,
    -249166000,
    false,
    true,
    true,
    "8 years ago"
);

distance_case!(
    distance_no_suffix_past_100,
    -100,
    false,
    false,
    false,
    "1 minutes"
);
distance_case!(
    distance_no_suffix_past_9600,
    -9600,
    false,
    false,
    false,
    "about 2 hours"
);
distance_case!(
    distance_no_suffix_future_9600,
    9600,
    false,
    false,
    false,
    "about 2 hours"
);
distance_case!(
    distance_future_9600_suffix,
    9600,
    false,
    true,
    false,
    "about 2 hours from now"
);
distance_case!(
    distance_future_3_seconds_suffix,
    3,
    true,
    true,
    false,
    "less than 5 seconds from now"
);
distance_case!(
    distance_future_45_seconds_suffix,
    45,
    true,
    true,
    false,
    "less than a minute from now"
);
distance_case!(
    distance_future_minute_suffix,
    -60,
    true,
    true,
    true,
    "1 minute ago"
);
distance_case!(
    distance_future_day_suffix,
    86400,
    false,
    true,
    false,
    "1 day from now"
);

macro_rules! rems_case {
    ($name:ident, $input:expr) => {
        #[test]
        fn $name() {
            let input: f32 = $input;
            let expected = rems(input / 16.);
            assert_eq!(rems_from_px(input), expected);
            assert_eq!(rems_from_px(px(input)), expected);
        }
    };
}

rems_case!(rems_zero, 0.);
rems_case!(rems_eight, 8.);
rems_case!(rems_twelve, 12.);
rems_case!(rems_fourteen, 14.);
rems_case!(rems_sixteen, 16.);
rems_case!(rems_twenty_four, 24.);
rems_case!(rems_thirty_two, 32.);
rems_case!(rems_negative, -16.);
rems_case!(rems_fractional, 10.5);

macro_rules! label_size_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(TextSize::label_size_for(px($input)), px($expected));
        }
    };
}

label_size_case!(label_size_below_minimum, 6., 10.);
label_size_case!(label_size_eight, 8., 10.);
label_size_case!(label_size_nine, 9., 10.);
label_size_case!(label_size_eleven, 11., 10.);
label_size_case!(label_size_twelve, 12., 10.);
label_size_case!(label_size_thirteen, 13., 11.);
label_size_case!(label_size_fourteen, 14., 12.);
label_size_case!(label_size_fourteen_point_six, 14.6, 13.);
label_size_case!(label_size_fifteen, 15., 13.);
label_size_case!(label_size_sixteen, 16., 14.);
label_size_case!(label_size_eighteen, 18., 16.);
label_size_case!(label_size_twenty_four, 24., 22.);
label_size_case!(label_size_thirty, 30., 28.);
label_size_case!(label_size_hundred, 100., 98.);

#[test]
fn headline_line_height_is_1_6_rems_for_all_sizes() {
    for size in [
        HeadlineSize::XSmall,
        HeadlineSize::Small,
        HeadlineSize::Medium,
        HeadlineSize::Large,
        HeadlineSize::XLarge,
    ] {
        assert_eq!(size.line_height(), rems(1.6));
    }
}

#[test]
fn headline_size_default_is_medium() {
    assert_eq!(HeadlineSize::default(), HeadlineSize::Medium);
}

macro_rules! icon_size_case {
    ($name:ident, $size:expr, $pixels:expr) => {
        #[test]
        fn $name() {
            assert!((f32::from($size.design_pixels()) - $pixels).abs() < 0.001);
            assert!(($size.rems().0 * 15. - $pixels).abs() < 0.001);
        }
    };
}

icon_size_case!(icon_size_indicator, IconSize::Indicator, 10.);
icon_size_case!(icon_size_xsmall, IconSize::XSmall, 12.);
icon_size_case!(icon_size_small, IconSize::Small, 14.);
icon_size_case!(icon_size_medium, IconSize::Medium, 16.);
icon_size_case!(icon_size_xlarge, IconSize::XLarge, 48.);

#[test]
fn icon_size_custom_uses_given_rems() {
    let size = IconSize::Custom(rems(1.25));
    assert_eq!(size.rems(), rems(1.25));
    assert_eq!(size.design_pixels(), px(18.75));
}

#[test]
fn icon_size_default_is_medium() {
    assert!(IconSize::default() == IconSize::Medium);
}

macro_rules! host_icon_case {
    ($name:ident, $provider:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(git_hosting_provider_icon($provider), $expected);
        }
    };
}

host_icon_case!(host_icon_bitbucket, "Bitbucket", IconName::Bitbucket);
host_icon_case!(host_icon_chromium, "Chromium", IconName::Gerrit);
host_icon_case!(host_icon_codeberg, "Codeberg", IconName::Codeberg);
host_icon_case!(host_icon_forgejo, "Forgejo Self-Hosted", IconName::Forgejo);
host_icon_case!(host_icon_github, "GitHub", IconName::Github);
host_icon_case!(host_icon_gitlab, "GitLab", IconName::Gitlab);
host_icon_case!(host_icon_gitea, "Gitea", IconName::Gitea);
host_icon_case!(host_icon_sourcehut, "SourceHut", IconName::Sourcehut);
host_icon_case!(host_icon_unknown, "Unknown", IconName::Link);
host_icon_case!(host_icon_case_sensitive, "github", IconName::Link);

macro_rules! button_metrics_case {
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

button_metrics_case!(
    button_metrics_default_compact,
    ButtonSize::Default,
    UiDensity::Compact,
    22.,
    22.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_default_default,
    ButtonSize::Default,
    UiDensity::Default,
    22.,
    22.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_default_comfortable,
    ButtonSize::Default,
    UiDensity::Comfortable,
    22.,
    22.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_compact_compact,
    ButtonSize::Compact,
    UiDensity::Compact,
    18.,
    20.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_compact_default,
    ButtonSize::Compact,
    UiDensity::Default,
    18.,
    20.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_compact_comfortable,
    ButtonSize::Compact,
    UiDensity::Comfortable,
    18.,
    20.,
    Some(px(4.)),
    Some(px(2.)),
    None
);
button_metrics_case!(
    button_metrics_medium_compact,
    ButtonSize::Medium,
    UiDensity::Compact,
    24.,
    24.,
    Some(px(14.)),
    Some(px(4.)),
    Some(px(72.))
);
button_metrics_case!(
    button_metrics_medium_default,
    ButtonSize::Medium,
    UiDensity::Default,
    28.,
    28.,
    Some(px(14.)),
    Some(px(4.)),
    Some(px(72.))
);
button_metrics_case!(
    button_metrics_medium_comfortable,
    ButtonSize::Medium,
    UiDensity::Comfortable,
    28.,
    28.,
    Some(px(14.)),
    Some(px(4.)),
    Some(px(72.))
);
button_metrics_case!(
    button_metrics_large_compact,
    ButtonSize::Large,
    UiDensity::Compact,
    32.,
    32.,
    None,
    None,
    None
);
button_metrics_case!(
    button_metrics_large_default,
    ButtonSize::Large,
    UiDensity::Default,
    32.,
    32.,
    None,
    None,
    None
);
button_metrics_case!(
    button_metrics_large_comfortable,
    ButtonSize::Large,
    UiDensity::Comfortable,
    32.,
    32.,
    None,
    None,
    None
);
button_metrics_case!(
    button_metrics_none_compact,
    ButtonSize::None,
    UiDensity::Compact,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);
button_metrics_case!(
    button_metrics_none_default,
    ButtonSize::None,
    UiDensity::Default,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);
button_metrics_case!(
    button_metrics_none_comfortable,
    ButtonSize::None,
    UiDensity::Comfortable,
    16.,
    16.,
    Some(px(1.)),
    None,
    None
);

#[test]
fn button_size_rems_maps_each_variant() {
    assert_eq!(ButtonSize::Large.rems(), rems_from_px(32_f32));
    assert_eq!(ButtonSize::Medium.rems(), rems_from_px(28_f32));
    assert_eq!(ButtonSize::Default.rems(), rems_from_px(22_f32));
    assert_eq!(ButtonSize::Compact.rems(), rems_from_px(18_f32));
    assert_eq!(ButtonSize::None.rems(), rems_from_px(16_f32));
}

#[test]
fn button_size_default_is_default() {
    assert!(ButtonSize::default() == ButtonSize::Default);
}

#[test]
fn icon_button_side_never_shrinks_below_icon() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        assert_eq!(
            icon_button_side(ButtonSize::Default, density, px(10.)),
            px(22.)
        );
        assert_eq!(
            icon_button_side(ButtonSize::Default, density, px(22.)),
            px(22.)
        );
        assert_eq!(
            icon_button_side(ButtonSize::Default, density, px(30.)),
            px(30.)
        );
    }
}

#[test]
fn exact_icon_size_scales_with_rem_size() {
    let size = exact_icon_size(px(16.), px(16.));
    assert!(size == IconSize::Custom(rems(1.)));
    let size = exact_icon_size(px(16.), px(20.));
    assert!(size == IconSize::Custom(rems(0.8)));
}

#[test]
fn icon_button_icon_size_maps_small_and_medium_to_sixteen_pixels() {
    for rem_size in [px(13.), px(15.), px(16.), px(20.)] {
        for requested in [IconSize::Small, IconSize::Medium] {
            assert!(
                icon_button_icon_size(requested, rem_size)
                    == IconSize::Custom(rems(16. / f32::from(rem_size)))
            );
            assert_eq!(icon_button_icon_side(requested, rem_size), px(16.));
        }
    }
}

#[test]
fn icon_button_icon_size_keeps_other_sizes() {
    for requested in [IconSize::Indicator, IconSize::XSmall, IconSize::XLarge] {
        assert!(icon_button_icon_size(requested, px(15.)) == requested);
        assert_eq!(
            icon_button_icon_side(requested, px(15.)),
            px(f32::from(requested.design_pixels()))
        );
    }
}

#[test]
fn toolbar_icon_side_is_sixteen_pixels() {
    assert_eq!(TOOLBAR_ICON_SIDE, px(16.));
}

macro_rules! surface_standard_case {
    ($name:ident, $kind:expr, $radius:expr, $inset:expr, $margin:expr, $material:expr, $elevation:expr) => {
        #[test]
        fn $name() {
            let standard = $kind.standard();
            assert_eq!(standard.corner_radius, px($radius));
            assert_eq!(standard.border_width, px(1.));
            assert_eq!(standard.content_inset, px($inset));
            assert_eq!(standard.viewport_margin, px($margin));
            assert_eq!(standard.material, $material);
            assert_eq!(standard.elevation, $elevation);
        }
    };
}

surface_standard_case!(
    surface_popup_standard,
    SurfaceKind::Popup,
    12.,
    8.,
    8.,
    SurfaceMaterial::Glass,
    ElevationIndex::ElevatedSurface
);
surface_standard_case!(
    surface_dialog_standard,
    SurfaceKind::Dialog,
    16.,
    12.,
    32.,
    SurfaceMaterial::Glass,
    ElevationIndex::ModalSurface
);
surface_standard_case!(
    surface_balloon_standard,
    SurfaceKind::Balloon,
    12.,
    8.,
    8.,
    SurfaceMaterial::Glass,
    ElevationIndex::ElevatedSurface
);
surface_standard_case!(
    surface_tooltip_standard,
    SurfaceKind::Tooltip,
    6.,
    12.,
    8.,
    SurfaceMaterial::Opaque,
    ElevationIndex::ElevatedSurface
);

macro_rules! surface_debug_selector_case {
    ($name:ident, $kind:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($kind.debug_selector(), $expected);
        }
    };
}

surface_debug_selector_case!(surface_selector_popup, SurfaceKind::Popup, "SURFACE-Popup");
surface_debug_selector_case!(
    surface_selector_dialog,
    SurfaceKind::Dialog,
    "SURFACE-Dialog"
);
surface_debug_selector_case!(
    surface_selector_balloon,
    SurfaceKind::Balloon,
    "SURFACE-Balloon"
);
surface_debug_selector_case!(
    surface_selector_tooltip,
    SurfaceKind::Tooltip,
    "SURFACE-Tooltip"
);

#[test]
fn surface_kind_all_lists_four_kinds() {
    assert_eq!(SurfaceKind::ALL.len(), 4);
    assert_eq!(
        SurfaceKind::ALL,
        [
            SurfaceKind::Popup,
            SurfaceKind::Dialog,
            SurfaceKind::Balloon,
            SurfaceKind::Tooltip
        ]
    );
}

#[test]
fn fit_to_viewport_leaves_small_preferred_size_unchanged() {
    let viewport = size(px(1000.), px(800.));
    let preferred = size(px(300.), px(200.));
    for kind in SurfaceKind::ALL {
        assert_eq!(kind.fit_to_viewport(preferred, viewport), preferred);
    }
}

#[test]
fn fit_to_viewport_shrinks_oversized_popup() {
    let fitted =
        SurfaceKind::Popup.fit_to_viewport(size(px(2000.), px(1600.)), size(px(1000.), px(800.)));
    assert_eq!(fitted, size(px(984.), px(784.)));
}

#[test]
fn fit_to_viewport_shrinks_oversized_dialog() {
    let fitted =
        SurfaceKind::Dialog.fit_to_viewport(size(px(2000.), px(1600.)), size(px(1000.), px(800.)));
    assert_eq!(fitted, size(px(936.), px(736.)));
}

#[test]
fn fit_to_viewport_clamps_when_viewport_is_smaller_than_margins() {
    for kind in SurfaceKind::ALL {
        let fitted = kind.fit_to_viewport(size(px(200.), px(200.)), size(px(10.), px(10.)));
        assert_eq!(fitted, size(px(0.), px(0.)));
    }
}

#[test]
fn fit_to_viewport_rounds_to_whole_pixels() {
    let fitted =
        SurfaceKind::Popup.fit_to_viewport(size(px(900.4), px(700.6)), size(px(640.4), px(480.6)));
    assert_eq!(fitted.width, fitted.width.round());
    assert_eq!(fitted.height, fitted.height.round());
}

macro_rules! concentric_radius_case {
    ($name:ident, $outer:expr, $inset:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(concentric_radius(px($outer), px($inset)), px($expected));
        }
    };
}

concentric_radius_case!(concentric_basic, 12., 4., 8.);
concentric_radius_case!(concentric_same, 8., 8., 0.);
concentric_radius_case!(concentric_inset_larger, 6., 10., 0.);
concentric_radius_case!(concentric_zero_inset, 16., 0., 16.);
concentric_radius_case!(concentric_negative_inset, 10., -2., 12.);
concentric_radius_case!(concentric_zero_radius, 0., 0., 0.);

#[test]
fn dialog_widths_use_rems_and_round_pixels() {
    for (width, rems_value) in [
        (DialogWidth::Small, 30.),
        (DialogWidth::Medium, 36.),
        (DialogWidth::Large, 48.),
    ] {
        assert_eq!(width.rems(), rems(rems_value));
        assert_eq!(width.pixels(px(15.)), px(rems_value * 15.));
        assert_eq!(width.pixels(px(11.)), px(rems_value * 11.));
    }
}

#[test]
fn close_button_metrics_header_and_inline() {
    let header = CloseButtonSize::Header.metrics();
    assert_eq!(header.box_side, px(20.));
    assert_eq!(header.icon_side, px(16.));
    assert_eq!(header.hover_radius, px(10.));
    let inline = CloseButtonSize::Inline.metrics();
    assert_eq!(inline.box_side, px(16.));
    assert_eq!(inline.icon_side, px(16.));
    assert_eq!(inline.hover_radius, px(8.));
    assert_eq!(CLOSE_BUTTON_HOVER_ALPHA, 0.13);
}

#[test]
fn popup_row_metrics_list_and_menu() {
    let list = PopupRowMetrics::for_style(PopupRowStyle::List);
    assert_eq!(list.pill_height, px(24.));
    assert_eq!(list.pill_inset_x, px(8.));
    assert_eq!(list.pill_inset_y, px(0.));
    assert_eq!(list.pill_radius, px(4.));
    assert_eq!(list.content_padding_x, px(8.));
    assert_eq!(list.row_height(), px(24.));

    let menu = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    assert_eq!(menu.pill_height, px(24.));
    assert_eq!(menu.pill_inset_x, px(7.));
    assert_eq!(menu.pill_inset_y, px(1.));
    assert_eq!(menu.pill_radius, px(5.));
    assert_eq!(menu.content_padding_x, px(6.));
    assert_eq!(menu.row_height(), px(26.));
}

#[test]
fn popup_row_style_default_is_list() {
    assert_eq!(PopupRowStyle::default(), PopupRowStyle::List);
}

#[test]
fn balloon_layout_metrics_selects_three_line_only_with_all_parts() {
    assert_eq!(
        BalloonLayoutMetrics::for_content(true, true, true),
        BALLOON_THREE_LINE_METRICS
    );
    for (title, message, actions) in [
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (false, false, false),
    ] {
        assert_eq!(
            BalloonLayoutMetrics::for_content(title, message, actions),
            BALLOON_TWO_LINE_METRICS,
            "{title} {message} {actions}"
        );
    }
}

#[test]
fn balloon_actions_top_uses_content_title_or_zero() {
    let layout = BALLOON_TWO_LINE_METRICS;
    assert_eq!(layout.actions_top(true, true), layout.content_to_actions);
    assert_eq!(layout.actions_top(true, false), layout.title_to_actions);
    assert_eq!(layout.actions_top(false, false), px(0.));
}

#[test]
fn balloon_metrics_constants_are_expected() {
    assert_eq!(BALLOON_METRICS.width, px(360.));
    assert_eq!(BALLOON_METRICS.icon_column_width, px(32.));
    assert_eq!(BALLOON_METRICS.icon_offset_x, px(10.));
    assert_eq!(BALLOON_METRICS.action_gap, px(16.));
    assert_eq!(BALLOON_METRICS.border_stroke_width, px(1.));
    assert_eq!(BALLOON_METRICS.corner_radius, px(12.));
    assert_eq!(BALLOON_METRICS.window_inset, px(8.));
    assert_eq!(BALLOON_METRICS.stack_gap, px(8.));
    assert_eq!(BALLOON_METRICS.close_inset, px(7.));
    assert_eq!(BALLOON_MAX_VISIBLE_ACTIONS, 2);
    assert_eq!(BALLOON_CONTENT_INSETS.top, px(4.));
    assert_eq!(BALLOON_CONTENT_INSETS.left, px(4.));
    assert_eq!(BALLOON_CONTENT_INSETS.bottom, px(6.));
    assert_eq!(BALLOON_CONTENT_INSETS.right, px(0.));
    assert_eq!(BALLOON_CONTENT_INSETS.gap, px(2.));
}

#[test]
fn component_corner_radii_differ_only_in_compact() {
    let compact = ComponentCornerRadii::for_density(UiDensity::Compact);
    assert_eq!(compact.input, px(3.));
    assert_eq!(compact.banner, px(4.));
    assert_eq!(compact.button, px(4.));
    assert_eq!(compact.checkbox, px(3.));
    assert_eq!(compact.selection, px(4.));
    assert_eq!(compact.toolbar_widget, px(6.));
    assert_eq!(
        ComponentCornerRadii::for_density(UiDensity::Default),
        COMPONENT_CORNER_RADII
    );
    assert_eq!(
        ComponentCornerRadii::for_density(UiDensity::Comfortable),
        COMPONENT_CORNER_RADII
    );
}

macro_rules! capsule_radius_case {
    ($name:ident, $height:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(capsule_radius(px($height)), px($expected));
        }
    };
}

capsule_radius_case!(capsule_zero, 0., 0.);
capsule_radius_case!(capsule_18, 18., 9.);
capsule_radius_case!(capsule_22, 22., 11.);
capsule_radius_case!(capsule_26, 26., 13.);
capsule_radius_case!(capsule_32, 32., 16.);

#[test]
fn glass_motion_duration_respects_reduce_motion() {
    assert_eq!(
        glass_motion_duration(GLASS_MOTION_SHORT, false),
        GLASS_MOTION_SHORT
    );
    assert_eq!(
        glass_motion_duration(GLASS_MOTION_LONG, false),
        GLASS_MOTION_LONG
    );
    assert_eq!(
        glass_motion_duration(GLASS_MOTION_SHORT, true),
        std::time::Duration::ZERO
    );
    assert_eq!(
        glass_motion_duration(GLASS_MOTION_LONG, true),
        std::time::Duration::ZERO
    );
}

#[test]
fn glass_tokens_have_expected_metrics() {
    assert_eq!(GLASS_RADIUS_XSMALL, px(4.));
    assert_eq!(GLASS_RADIUS_SMALL, px(6.));
    assert_eq!(GLASS_RADIUS_MEDIUM, px(8.));
    assert_eq!(GLASS_RADIUS_LARGE, px(12.));
    assert_eq!(GLASS_RADIUS_XLARGE, px(16.));
    assert_eq!(GLASS_ISLAND_INSET, px(8.));
    assert_eq!(GLASS_ISLAND_RADIUS, px(16.));
    assert_eq!(GLASS_BLUR_RADIUS, px(20.));
    assert_eq!(GLASS_COMPOSER_BLUR_RADIUS, px(24.));
    assert_eq!(GLASS_HIGHLIGHT_OPACITY, 0.08);
    assert_eq!(GLASS_TEXT_SIZE, px(15.));
    assert_eq!(GLASS_LINE_HEIGHT, 1.5);
    assert_eq!(GLASS_MOTION_SHORT, std::time::Duration::from_millis(120));
    assert_eq!(GLASS_MOTION_LONG, std::time::Duration::from_millis(220));
}

#[test]
fn composer_blur_radius_adds_four_pixels_to_configured_blur() {
    assert_eq!(composer_blur_radius(GLASS_BLUR_RADIUS), px(24.));
    assert_eq!(composer_blur_radius(px(0.)), px(4.));
    assert_eq!(composer_blur_radius(px(8.)), px(12.));
    assert_eq!(composer_blur_radius(px(60.)), px(64.));
}

#[test]
fn glass_highlight_is_white_with_low_opacity() {
    let highlight = glass_highlight();
    assert_eq!(highlight, hsla(0., 0., 1., 0.08));
    assert!(highlight.is_transparent() == false);
}

#[test]
fn glass_floating_shadow_has_two_layers() {
    let shadows = glass_floating_shadow();
    assert_eq!(shadows.len(), 2);
    assert_eq!(shadows[0].offset.y, px(8.));
    assert_eq!(shadows[0].blur_radius, px(24.));
    assert_eq!(shadows[0].spread_radius, px(-4.));
    assert_eq!(shadows[0].color.a, 0.18);
    assert_eq!(shadows[1].offset.y, px(2.));
    assert_eq!(shadows[1].blur_radius, px(6.));
    assert_eq!(shadows[1].spread_radius, px(-2.));
    assert_eq!(shadows[1].color.a, 0.12);
    assert!(shadows.iter().all(|shadow| !shadow.inset));
}

#[test]
fn toolbar_widget_colors_dark_glass_uses_white_fills() {
    let colors = ToolbarWidgetColors::glass(false);
    let white = |alpha| hsla(0., 0., 1., alpha);
    assert_eq!(colors.rest, white(0.06));
    assert_eq!(colors.hover, white(0.10));
    assert_eq!(colors.open, white(0.14));
    assert_eq!(colors.hairline, white(0.12));
    assert_eq!(colors.border, white(0.12));
    assert_eq!(colors.rim, Some(white(0.08)));
}

#[test]
fn toolbar_widget_colors_light_glass_uses_white_fills_and_black_hairline() {
    let colors = ToolbarWidgetColors::glass(true);
    let white = |alpha| hsla(0., 0., 1., alpha);
    assert_eq!(colors.rest, white(0.5));
    assert_eq!(colors.hover, white(0.75));
    assert_eq!(colors.open, white(0.9));
    assert_eq!(colors.hairline, hsla(0., 0., 0., 0.1));
    assert_eq!(colors.rim, Some(hsla(0., 0., 1., 0.08)));
}

#[test]
fn toolbar_widget_capsule_shadows_include_hairline_and_rim() {
    let shadows = ToolbarWidgetColors::glass(false).capsule_shadows();
    assert_eq!(shadows.len(), 2);
    assert!(shadows.iter().all(|shadow| shadow.inset));
    assert_eq!(shadows[0].spread_radius, px(1.));
    assert_eq!(shadows[1].offset, point(px(0.), px(1.)));
}

#[test]
fn toolbar_widget_capsule_shadows_without_rim_only_has_hairline() {
    let mut colors = ToolbarWidgetColors::glass(true);
    colors.rim = None;
    let shadows = colors.capsule_shadows();
    assert_eq!(shadows.len(), 1);
    assert!(shadows[0].inset);
}

fn image_size(width: i32, height: i32) -> Size<DevicePixels> {
    size(DevicePixels(width), DevicePixels(height))
}

fn area() -> Bounds<gpui::Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(800.)))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<gpui::Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

macro_rules! plain_alignment_case {
    ($name:ident, $alignment:expr, $x:expr, $y:expr) => {
        #[test]
        fn $name() {
            let rects = background_image_rects(
                area(),
                area(),
                image_size(200, 100),
                1.,
                BackgroundImageMode::Plain,
                $alignment,
            );
            assert_eq!(rects.as_slice(), &[rect($x, $y, 200., 100.)]);
        }
    };
}

plain_alignment_case!(plain_top_left, BackgroundImageAlignment::TopLeft, 0., 0.);
plain_alignment_case!(
    plain_top_center,
    BackgroundImageAlignment::TopCenter,
    400.,
    0.
);
plain_alignment_case!(
    plain_top_right,
    BackgroundImageAlignment::TopRight,
    800.,
    0.
);
plain_alignment_case!(
    plain_center_left,
    BackgroundImageAlignment::CenterLeft,
    0.,
    350.
);
plain_alignment_case!(plain_center, BackgroundImageAlignment::Center, 400., 350.);
plain_alignment_case!(
    plain_center_right,
    BackgroundImageAlignment::CenterRight,
    800.,
    350.
);
plain_alignment_case!(
    plain_bottom_left,
    BackgroundImageAlignment::BottomLeft,
    0.,
    700.
);
plain_alignment_case!(
    plain_bottom_center,
    BackgroundImageAlignment::BottomCenter,
    400.,
    700.
);
plain_alignment_case!(
    plain_bottom_right,
    BackgroundImageAlignment::BottomRight,
    800.,
    700.
);

#[test]
fn plain_image_larger_than_area_is_centered_and_cropped() {
    let rects = background_image_rects(
        area(),
        area(),
        image_size(2000, 1600),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::Center,
    );
    assert_eq!(rects.as_slice(), &[rect(-500., -400., 2000., 1600.)]);
}

#[test]
fn scale_image_cover_fills_area() {
    let rects = background_image_rects(
        area(),
        area(),
        image_size(400, 100),
        1.,
        BackgroundImageMode::Scale,
        BackgroundImageAlignment::TopLeft,
    );
    assert_eq!(rects.as_slice(), &[rect(0., 0., 3200., 800.)]);
}

#[test]
fn scale_image_cover_crops_to_center() {
    let rects = background_image_rects(
        area(),
        area(),
        image_size(400, 100),
        1.,
        BackgroundImageMode::Scale,
        BackgroundImageAlignment::Center,
    );
    assert_eq!(rects.as_slice(), &[rect(-1100., 0., 3200., 800.)]);
}

#[test]
fn tile_mode_repeats_grid_across_area() {
    let rects = background_image_rects(
        area(),
        area(),
        image_size(300, 300),
        1.,
        BackgroundImageMode::Tile,
        BackgroundImageAlignment::Center,
    );
    assert_eq!(rects.len(), 15);
    assert_eq!(rects[0], rect(-250., -50., 300., 300.));
    assert!(rects.contains(&rect(350., 250., 300., 300.)));
}

#[test]
fn tile_mode_clips_to_visible_bounds() {
    let rects = background_image_rects(
        area(),
        rect(350., 0., 300., 100.),
        image_size(300, 300),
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
fn background_image_returns_empty_for_invalid_dimensions_and_scale() {
    for (image_size_value, scale_factor) in [
        (image_size(0, 100), 1.),
        (image_size(100, 0), 1.),
        (image_size(100, 100), 0.),
        (image_size(100, 100), -1.),
    ] {
        let rects = background_image_rects(
            area(),
            area(),
            image_size_value,
            scale_factor,
            BackgroundImageMode::Plain,
            BackgroundImageAlignment::Center,
        );
        assert!(rects.is_empty());
    }
}

#[test]
fn background_image_returns_empty_outside_visible_area() {
    let rects = background_image_rects(
        area(),
        rect(2000., 2000., 10., 10.),
        image_size(100, 100),
        1.,
        BackgroundImageMode::Scale,
        BackgroundImageAlignment::Center,
    );
    assert!(rects.is_empty());
}

#[test]
fn background_image_returns_empty_for_zero_area() {
    let rects = background_image_rects(
        rect(0., 0., 0., 0.),
        area(),
        image_size(100, 100),
        1.,
        BackgroundImageMode::Plain,
        BackgroundImageAlignment::Center,
    );
    assert!(rects.is_empty());
}

#[test]
fn toggle_state_inverse_maps_unselected_to_selected() {
    assert_eq!(ToggleState::Unselected.inverse(), ToggleState::Selected);
}

#[test]
fn toggle_state_inverse_maps_indeterminate_to_selected() {
    assert_eq!(ToggleState::Indeterminate.inverse(), ToggleState::Selected);
}

#[test]
fn toggle_state_inverse_maps_selected_to_unselected() {
    assert_eq!(ToggleState::Selected.inverse(), ToggleState::Unselected);
}

#[test]
fn toggle_state_inverse_is_an_involution_for_binary_states() {
    assert_eq!(
        ToggleState::Selected.inverse().inverse(),
        ToggleState::Selected
    );
    assert_eq!(
        ToggleState::Unselected.inverse().inverse(),
        ToggleState::Unselected
    );
}

#[test]
fn toggle_state_from_any_and_all_combinations() {
    assert_eq!(
        ToggleState::from_any_and_all(true, true),
        ToggleState::Selected
    );
    assert_eq!(
        ToggleState::from_any_and_all(false, false),
        ToggleState::Unselected
    );
    assert_eq!(
        ToggleState::from_any_and_all(true, false),
        ToggleState::Indeterminate
    );
    assert_eq!(
        ToggleState::from_any_and_all(false, true),
        ToggleState::Indeterminate
    );
}

#[test]
fn toggle_state_selected_reports_only_selected() {
    assert!(ToggleState::Selected.selected());
    assert!(!ToggleState::Unselected.selected());
    assert!(!ToggleState::Indeterminate.selected());
}

#[test]
fn toggle_state_from_bool_maps_correctly() {
    assert_eq!(ToggleState::from(true), ToggleState::Selected);
    assert_eq!(ToggleState::from(false), ToggleState::Unselected);
}

#[test]
fn toggle_state_from_option_maps_correctly() {
    assert_eq!(ToggleState::from(Some(true)), ToggleState::Selected);
    assert_eq!(ToggleState::from(Some(false)), ToggleState::Unselected);
    assert_eq!(ToggleState::from(None), ToggleState::Indeterminate);
}

#[test]
fn toggle_state_default_is_unselected() {
    assert_eq!(ToggleState::default(), ToggleState::Unselected);
}

#[test]
fn color_default_is_default() {
    assert_eq!(Color::default(), Color::Default);
}

#[test]
fn color_from_hsla_is_custom() {
    let value = hsla(0.2, 0.4, 0.6, 1.);
    assert_eq!(Color::from(value), Color::Custom(value));
}

#[test]
fn percentage_color_is_not_equal_to_other_color() {
    assert_ne!(Color::Accent, Color::Muted);
    assert_ne!(Color::Player(0), Color::Player(1));
}

macro_rules! button_style_color_case {
    ($name:ident, $style:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(Color::from($style), $expected);
        }
    };
}

button_style_color_case!(
    button_style_tinted_accent_color,
    ButtonStyle::Tinted(TintColor::Accent),
    Color::Accent
);
button_style_color_case!(
    button_style_tinted_error_color,
    ButtonStyle::Tinted(TintColor::Error),
    Color::Error
);
button_style_color_case!(
    button_style_tinted_warning_color,
    ButtonStyle::Tinted(TintColor::Warning),
    Color::Warning
);
button_style_color_case!(
    button_style_tinted_success_color,
    ButtonStyle::Tinted(TintColor::Success),
    Color::Success
);
button_style_color_case!(
    button_style_filled_color,
    ButtonStyle::Filled,
    Color::Default
);
button_style_color_case!(
    button_style_outlined_color,
    ButtonStyle::Outlined,
    Color::Default
);
button_style_color_case!(
    button_style_subtle_color,
    ButtonStyle::Subtle,
    Color::Default
);
button_style_color_case!(
    button_style_transparent_color,
    ButtonStyle::Transparent,
    Color::Default
);

macro_rules! tint_color_case {
    ($name:ident, $tint:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(Color::from($tint), $expected);
        }
    };
}

tint_color_case!(tint_color_accent, TintColor::Accent, Color::Accent);
tint_color_case!(tint_color_error, TintColor::Error, Color::Error);
tint_color_case!(tint_color_warning, TintColor::Warning, Color::Warning);
tint_color_case!(tint_color_success, TintColor::Success, Color::Success);

#[test]
fn button_style_default_is_subtle() {
    assert_eq!(ButtonStyle::default(), ButtonStyle::Subtle);
    assert_eq!(TintColor::default(), TintColor::Accent);
}

#[test]
fn elevation_index_display_formats_names() {
    assert_eq!(ElevationIndex::Background.to_string(), "Background");
    assert_eq!(ElevationIndex::Surface.to_string(), "Surface");
    assert_eq!(ElevationIndex::EditorSurface.to_string(), "Editor Surface");
    assert_eq!(
        ElevationIndex::ElevatedSurface.to_string(),
        "Elevated Surface"
    );
    assert_eq!(ElevationIndex::ModalSurface.to_string(), "Modal Surface");
}

#[test]
fn platform_style_platform_matches_compile_target() {
    let style = PlatformStyle::platform();
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        assert_eq!(style, PlatformStyle::Linux);
    } else if cfg!(target_os = "windows") {
        assert_eq!(style, PlatformStyle::Windows);
    } else {
        assert_eq!(style, PlatformStyle::Mac);
    }
}
