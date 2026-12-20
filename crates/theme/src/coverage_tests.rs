use gpui::{Corners, Hsla, Rgba, Tiling, WindowAppearance, hsla, px, rgba};
use strum::IntoEnumIterator;

use crate::default_colors::{grass, neutral, red, yellow};
use crate::fallback_themes::zed_default_themes;
use crate::{
    AccentColors, Appearance, BufferLineHeight, ColorScale, ColorScaleSet, ColorScaleStep,
    PlayerColor, PlayerColors, StatusColors, StatusColorsRefinement, SystemColors, ThemeColorField,
    ThemeColors, ThemeColorsRefinement, ThemeFamily, UiDensity, apply_status_color_defaults,
    apply_theme_color_defaults, client_decoration_corner_radii, default_color_scales,
    default_icon_theme, deserialize_icon_theme, hsla_to_oklab, hsla_to_oklch, oklch_to_hsla,
    try_parse_color,
};

fn rgba_close(actual: Rgba, expected: Rgba) {
    assert!(
        (actual.r - expected.r).abs() < 0.01,
        "{actual:?} vs {expected:?}"
    );
    assert!(
        (actual.g - expected.g).abs() < 0.01,
        "{actual:?} vs {expected:?}"
    );
    assert!(
        (actual.b - expected.b).abs() < 0.01,
        "{actual:?} vs {expected:?}"
    );
    assert!(
        (actual.a - expected.a).abs() < 0.01,
        "{actual:?} vs {expected:?}"
    );
}

macro_rules! color_space_round_trip_case {
    ($name:ident, $hex:expr) => {
        #[test]
        fn $name() {
            let color = try_parse_color($hex).unwrap();
            let oklab = hsla_to_oklab(color);
            assert!(oklab.l >= 0. && oklab.l <= 1.0001);
            assert!(oklab.a.is_finite() && oklab.b.is_finite());
            let oklch = hsla_to_oklch(color);
            assert!(oklch.l >= 0. && oklch.l <= 1.0001);
            assert!(oklch.chroma >= 0.);
            assert!(oklch.hue >= 0. && oklch.hue < 360.0001);
            let round_tripped = oklch_to_hsla(oklch, color.a);
            rgba_close(round_tripped.to_rgb(), color.to_rgb());
            assert!((round_tripped.a - color.a).abs() < 1e-6);
            let half_alpha = oklch_to_hsla(oklch, 0.5);
            assert!((half_alpha.a - 0.5).abs() < 1e-6);
        }
    };
}

color_space_round_trip_case!(color_space_black, "#000000");
color_space_round_trip_case!(color_space_white, "#ffffff");
color_space_round_trip_case!(color_space_red, "#ff0000");
color_space_round_trip_case!(color_space_green, "#00ff00");
color_space_round_trip_case!(color_space_blue, "#0000ff");
color_space_round_trip_case!(color_space_yellow, "#ffff00");
color_space_round_trip_case!(color_space_cyan, "#00ffff");
color_space_round_trip_case!(color_space_magenta, "#ff00ff");
color_space_round_trip_case!(color_space_mid_gray, "#808080");
color_space_round_trip_case!(color_space_dark_blue, "#123456");
color_space_round_trip_case!(color_space_light_blue, "#abcdef");
color_space_round_trip_case!(color_space_short_pink, "#f0a");
color_space_round_trip_case!(color_space_short_alpha, "#0f08");
color_space_round_trip_case!(color_space_mid_gray_2, "#7f7f7f");
color_space_round_trip_case!(color_space_navy, "#336699");
color_space_round_trip_case!(color_space_brown, "#996633");
color_space_round_trip_case!(color_space_dodger_blue, "#1e90ff");
color_space_round_trip_case!(color_space_orange, "#ffa500");
color_space_round_trip_case!(color_space_purple, "#800080");
color_space_round_trip_case!(color_space_translucent_green, "#00ff8080");

#[test]
fn oklab_lightness_orders_brightness() {
    let lightness = |hex| hsla_to_oklab(try_parse_color(hex).unwrap()).l;
    assert!(lightness("#ffffff") > lightness("#ffff00"));
    assert!(lightness("#ffff00") > lightness("#00ffff"));
    assert!(lightness("#00ffff") > lightness("#00ff00"));
    assert!(lightness("#00ff00") > lightness("#ff00ff"));
    assert!(lightness("#ff00ff") > lightness("#ff0000"));
    assert!(lightness("#ff0000") > lightness("#0000ff"));
    assert!(lightness("#0000ff") > lightness("#000000"));
}

#[test]
fn white_oklab_is_max_lightness_and_achromatic() {
    let oklab = hsla_to_oklab(hsla(0., 0., 1., 1.));
    assert!((oklab.l - 1.).abs() < 1e-4);
    assert!(oklab.a.abs() < 1e-4 && oklab.b.abs() < 1e-4);
}

#[test]
fn black_oklab_is_zero_lightness_and_achromatic() {
    let oklab = hsla_to_oklab(hsla(0., 0., 0., 1.));
    assert!(oklab.l.abs() < 1e-6);
    assert!(oklab.a.abs() < 1e-4 && oklab.b.abs() < 1e-4);
}

#[test]
fn gray_oklch_has_near_zero_chroma() {
    for level in [0.2, 0.4, 0.6, 0.8] {
        let oklch = hsla_to_oklch(hsla(0., 0., level, 1.));
        assert!(oklch.chroma < 1e-4, "gray {level} chroma {}", oklch.chroma);
    }
}

macro_rules! out_of_gamut_case {
    ($name:ident, $l:expr, $chroma:expr, $hue:expr) => {
        #[test]
        fn $name() {
            let color = oklch_to_hsla(
                crate::Oklch {
                    l: $l,
                    chroma: $chroma,
                    hue: $hue,
                },
                1.,
            );
            let rgba = color.to_rgb();
            assert!((0. ..=1.).contains(&rgba.r));
            assert!((0. ..=1.).contains(&rgba.g));
            assert!((0. ..=1.).contains(&rgba.b));
            assert_eq!(rgba.a, 1.);
        }
    };
}

out_of_gamut_case!(out_of_gamut_high_chroma_red, 0.5, 2.0, 20.);
out_of_gamut_case!(out_of_gamut_high_chroma_green, 0.5, 2.0, 140.);
out_of_gamut_case!(out_of_gamut_high_chroma_blue, 0.5, 2.0, 260.);
out_of_gamut_case!(out_of_gamut_lightness_above_one, 1.5, 0.2, 90.);
out_of_gamut_case!(out_of_gamut_lightness_below_zero, -0.5, 0.2, 90.);

#[test]
fn oklch_conversion_preserves_alpha_parameter() {
    let oklch = hsla_to_oklch(hsla(0.6, 0.7, 0.5, 1.0));
    for alpha in [0., 0.25, 0.5, 75. / 100., 1.] {
        assert!((oklch_to_hsla(oklch, alpha).a - alpha).abs() < 1e-6);
    }
}

#[test]
fn oklab_is_deterministic_for_identical_inputs() {
    let color = try_parse_color("#5a7d9a").unwrap();
    assert_eq!(hsla_to_oklab(color), hsla_to_oklab(color));
    assert_eq!(hsla_to_oklch(color), hsla_to_oklch(color));
}

macro_rules! parse_color_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let parsed = try_parse_color($input).unwrap();
            rgba_close(parsed.to_rgb(), $expected);
        }
    };
}

parse_color_case!(parse_long_red, "#ff0000", gpui::rgb(0xff0000));
parse_color_case!(parse_long_green, "#00ff00", gpui::rgb(0x00ff00));
parse_color_case!(parse_long_blue, "#0000ff", gpui::rgb(0x0000ff));
parse_color_case!(parse_long_white, "#ffffff", gpui::rgb(0xffffff));
parse_color_case!(parse_long_black, "#000000", gpui::rgb(0x000000));
parse_color_case!(parse_long_gray, "#808080", gpui::rgb(0x808080));
parse_color_case!(parse_long_teal, "#112233", gpui::rgb(0x112233));
parse_color_case!(parse_long_uppercase, "#ABCDEF", gpui::rgb(0xabcdef));
parse_color_case!(parse_short_white, "#fff", gpui::rgb(0xffffff));
parse_color_case!(parse_short_red, "#f00", gpui::rgb(0xff0000));
parse_color_case!(parse_short_green, "#0f0", gpui::rgb(0x00ff00));
parse_color_case!(parse_short_blue, "#00f", gpui::rgb(0x0000ff));
parse_color_case!(parse_short_gray, "#888", gpui::rgb(0x888888));
parse_color_case!(parse_trimmed_input, "  #00ff00  ", gpui::rgb(0x00ff00));
parse_color_case!(parse_alpha_hex, "#ff000080", rgba(0xff000080));
parse_color_case!(parse_alpha_full, "#112233ff", rgba(0x112233ff));
parse_color_case!(parse_alpha_zero, "#11223300", rgba(0x11223300));
parse_color_case!(parse_short_alpha, "#f008", rgba(0xff000088));
parse_color_case!(parse_mixed_case_alpha, "#aBcDeF80", rgba(0xabcdef80));

#[test]
fn parse_color_rejects_missing_hash() {
    assert!(try_parse_color("ff0000").is_err());
}

#[test]
fn parse_color_rejects_invalid_digits() {
    assert!(try_parse_color("#gggggg").is_err());
}

#[test]
fn parse_color_rejects_short_two_digit() {
    assert!(try_parse_color("#12").is_err());
}

#[test]
fn parse_color_rejects_five_digit() {
    assert!(try_parse_color("#12345").is_err());
}

#[test]
fn parse_color_rejects_seven_digit() {
    assert!(try_parse_color("#1234567").is_err());
}

#[test]
fn parse_color_rejects_empty_string() {
    assert!(try_parse_color("").is_err());
}

#[test]
fn parse_color_rejects_bare_hash() {
    assert!(try_parse_color("#").is_err());
}

#[test]
fn parse_color_rejects_rgb_function_syntax() {
    assert!(try_parse_color("rgb(255, 0, 0)").is_err());
}

#[test]
fn parse_color_rejects_named_color() {
    assert!(try_parse_color("red").is_err());
}

macro_rules! density_ratio_case {
    ($name:ident, $density:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($density.spacing_ratio(), $expected);
        }
    };
}

density_ratio_case!(density_compact_ratio, UiDensity::Compact, 0.75);
density_ratio_case!(density_default_ratio, UiDensity::Default, 1.0);
density_ratio_case!(density_comfortable_ratio, UiDensity::Comfortable, 1.25);

#[test]
fn density_default_is_default_variant() {
    assert_eq!(UiDensity::default(), UiDensity::Default);
}

#[test]
fn density_ordering_follows_spacing() {
    assert!(UiDensity::Compact < UiDensity::Default);
    assert!(UiDensity::Default < UiDensity::Comfortable);
}

#[test]
fn density_from_string_parses_compact() {
    assert_eq!(UiDensity::from("compact".to_string()), UiDensity::Compact);
}

#[test]
fn density_from_string_parses_default() {
    assert_eq!(UiDensity::from("default".to_string()), UiDensity::Default);
}

#[test]
fn density_from_string_parses_comfortable() {
    assert_eq!(
        UiDensity::from("comfortable".to_string()),
        UiDensity::Comfortable
    );
}

#[test]
fn density_from_unknown_string_falls_back_to_default() {
    assert_eq!(UiDensity::from("spacious".to_string()), UiDensity::Default);
    assert_eq!(UiDensity::from(String::new()), UiDensity::Default);
}

#[test]
fn density_to_string_uses_snake_case_names() {
    assert_eq!(String::from(UiDensity::Compact), "compact");
    assert_eq!(String::from(UiDensity::Default), "default");
    assert_eq!(String::from(UiDensity::Comfortable), "comfortable");
}

macro_rules! density_serde_case {
    ($name:ident, $json:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let parsed: UiDensity = serde_json::from_str($json).unwrap();
            assert_eq!(parsed, $expected);
            assert_eq!(serde_json::to_string(&parsed).unwrap(), $json);
        }
    };
}

density_serde_case!(density_serde_compact, "\"compact\"", UiDensity::Compact);
density_serde_case!(density_serde_default, "\"default\"", UiDensity::Default);
density_serde_case!(
    density_serde_comfortable,
    "\"comfortable\"",
    UiDensity::Comfortable
);

#[test]
fn buffer_line_height_comfortable_value() {
    assert_eq!(BufferLineHeight::Comfortable.value(), 1.618);
}

#[test]
fn buffer_line_height_standard_value() {
    assert_eq!(BufferLineHeight::Standard.value(), 1.3);
}

#[test]
fn buffer_line_height_custom_value_is_preserved() {
    assert_eq!(BufferLineHeight::Custom(1.2).value(), 1.2);
    assert_eq!(BufferLineHeight::Custom(3.0).value(), 3.0);
}

#[test]
fn buffer_line_height_default_is_comfortable() {
    assert_eq!(BufferLineHeight::default(), BufferLineHeight::Comfortable);
}

macro_rules! scale_set_case {
    ($name:ident, $field:ident, $expected_name:expr) => {
        #[test]
        fn $name() {
            let scales = default_color_scales();
            let scale = &scales.$field;
            assert_eq!(scale.name().as_ref(), $expected_name);
            let mut light_steps = Vec::new();
            let mut dark_steps = Vec::new();
            for step in ColorScaleStep::ALL {
                light_steps.push(scale.light().step(step));
                dark_steps.push(scale.dark().step(step));
                let _ = scale.light_alpha().step(step);
                let _ = scale.dark_alpha().step(step);
            }
            for steps in [&light_steps, &dark_steps] {
                for (index, color) in steps.iter().enumerate() {
                    assert!(
                        !steps[..index].contains(color),
                        "{} step {} duplicates an earlier step",
                        $expected_name,
                        index + 1
                    );
                }
            }
            assert_eq!(
                scale.light().step_1(),
                scale.light().step(ColorScaleStep::ONE)
            );
            assert_eq!(
                scale.dark().step_12(),
                scale.dark().step(ColorScaleStep::TWELVE)
            );
        }
    };
}

scale_set_case!(scale_gray, gray, "Gray");
scale_set_case!(scale_mauve, mauve, "Mauve");
scale_set_case!(scale_slate, slate, "Slate");
scale_set_case!(scale_sage, sage, "Sage");
scale_set_case!(scale_olive, olive, "Olive");
scale_set_case!(scale_sand, sand, "Sand");
scale_set_case!(scale_gold, gold, "Gold");
scale_set_case!(scale_bronze, bronze, "Bronze");
scale_set_case!(scale_brown, brown, "Brown");
scale_set_case!(scale_yellow, yellow, "Yellow");
scale_set_case!(scale_amber, amber, "Amber");
scale_set_case!(scale_orange, orange, "Orange");
scale_set_case!(scale_tomato, tomato, "Tomato");
scale_set_case!(scale_red, red, "Red");
scale_set_case!(scale_ruby, ruby, "Ruby");
scale_set_case!(scale_crimson, crimson, "Crimson");
scale_set_case!(scale_pink, pink, "Pink");
scale_set_case!(scale_plum, plum, "Plum");
scale_set_case!(scale_purple, purple, "Purple");
scale_set_case!(scale_violet, violet, "Violet");
scale_set_case!(scale_iris, iris, "Iris");
scale_set_case!(scale_indigo, indigo, "Indigo");
scale_set_case!(scale_blue, blue, "Blue");
scale_set_case!(scale_cyan, cyan, "Cyan");
scale_set_case!(scale_teal, teal, "Teal");
scale_set_case!(scale_jade, jade, "Jade");
scale_set_case!(scale_green, green, "Green");
scale_set_case!(scale_grass, grass, "Grass");
scale_set_case!(scale_lime, lime, "Lime");
scale_set_case!(scale_mint, mint, "Mint");
scale_set_case!(scale_sky, sky, "Sky");
scale_set_case!(scale_black, black, "Black");
scale_set_case!(scale_white, white, "White");

fn sample_scale() -> ColorScale {
    (1..=12)
        .map(|index| hsla(index as f32 / 12., 0.5, 0.5, 1.))
        .collect()
}

macro_rules! scale_step_accessor_case {
    ($name:ident, $method:ident, $step:expr, $index:expr) => {
        #[test]
        fn $name() {
            let scale = sample_scale();
            let expected = hsla(($index as f32) / 12., 0.5, 0.5, 1.);
            assert_eq!(scale.$method(), expected);
            assert_eq!(scale.step($step), expected);
        }
    };
}

scale_step_accessor_case!(scale_step_1_accessor, step_1, ColorScaleStep::ONE, 1);
scale_step_accessor_case!(scale_step_2_accessor, step_2, ColorScaleStep::TWO, 2);
scale_step_accessor_case!(scale_step_3_accessor, step_3, ColorScaleStep::THREE, 3);
scale_step_accessor_case!(scale_step_4_accessor, step_4, ColorScaleStep::FOUR, 4);
scale_step_accessor_case!(scale_step_5_accessor, step_5, ColorScaleStep::FIVE, 5);
scale_step_accessor_case!(scale_step_6_accessor, step_6, ColorScaleStep::SIX, 6);
scale_step_accessor_case!(scale_step_7_accessor, step_7, ColorScaleStep::SEVEN, 7);
scale_step_accessor_case!(scale_step_8_accessor, step_8, ColorScaleStep::EIGHT, 8);
scale_step_accessor_case!(scale_step_9_accessor, step_9, ColorScaleStep::NINE, 9);
scale_step_accessor_case!(scale_step_10_accessor, step_10, ColorScaleStep::TEN, 10);
scale_step_accessor_case!(scale_step_11_accessor, step_11, ColorScaleStep::ELEVEN, 11);
scale_step_accessor_case!(scale_step_12_accessor, step_12, ColorScaleStep::TWELVE, 12);

#[test]
fn color_scale_steps_are_ordered_one_through_twelve() {
    assert_eq!(ColorScaleStep::ALL.len(), 12);
    assert_eq!(ColorScaleStep::ALL[0], ColorScaleStep::ONE);
    assert_eq!(ColorScaleStep::ALL[11], ColorScaleStep::TWELVE);
    assert!(ColorScaleStep::ONE < ColorScaleStep::TWO);
    assert!(ColorScaleStep::ELEVEN < ColorScaleStep::TWELVE);
}

#[test]
fn color_scales_iterate_all_thirty_three_sets() {
    let sets: Vec<ColorScaleSet> = default_color_scales().into_iter().collect();
    assert_eq!(sets.len(), 33);
    assert_eq!(sets[0].name().as_ref(), "Gray");
    assert_eq!(sets[32].name().as_ref(), "White");
}

#[test]
fn color_scale_set_new_keeps_its_name_and_scales() {
    let set = ColorScaleSet::new(
        "Custom",
        sample_scale(),
        sample_scale(),
        sample_scale(),
        sample_scale(),
    );
    assert_eq!(set.name().as_ref(), "Custom");
    assert_eq!(set.light().step_1(), sample_scale().step_1());
    assert_eq!(set.light_alpha().step_2(), sample_scale().step_2());
    assert_eq!(set.dark().step_3(), sample_scale().step_3());
    assert_eq!(set.dark_alpha().step_4(), sample_scale().step_4());
}

macro_rules! theme_colors_accessor_case {
    ($name:ident, $field:ident, $variant:ident) => {
        #[test]
        fn $name() {
            let colors = ThemeColors::light();
            assert_eq!(colors.color(ThemeColorField::$variant), colors.$field);
        }
    };
}

theme_colors_accessor_case!(theme_colors_accessor_border, border, Border);
theme_colors_accessor_case!(
    theme_colors_accessor_border_variant,
    border_variant,
    BorderVariant
);
theme_colors_accessor_case!(
    theme_colors_accessor_border_focused,
    border_focused,
    BorderFocused
);
theme_colors_accessor_case!(
    theme_colors_accessor_border_selected,
    border_selected,
    BorderSelected
);
theme_colors_accessor_case!(
    theme_colors_accessor_elevated_surface,
    elevated_surface_background,
    ElevatedSurfaceBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_surface_background,
    surface_background,
    SurfaceBackground
);
theme_colors_accessor_case!(theme_colors_accessor_background, background, Background);
theme_colors_accessor_case!(
    theme_colors_accessor_element_background,
    element_background,
    ElementBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_element_hover,
    element_hover,
    ElementHover
);
theme_colors_accessor_case!(
    theme_colors_accessor_element_active,
    element_active,
    ElementActive
);
theme_colors_accessor_case!(
    theme_colors_accessor_element_selected,
    element_selected,
    ElementSelected
);
theme_colors_accessor_case!(theme_colors_accessor_text, text, Text);
theme_colors_accessor_case!(theme_colors_accessor_text_muted, text_muted, TextMuted);
theme_colors_accessor_case!(theme_colors_accessor_text_accent, text_accent, TextAccent);
theme_colors_accessor_case!(theme_colors_accessor_icon, icon, Icon);
theme_colors_accessor_case!(theme_colors_accessor_icon_accent, icon_accent, IconAccent);
theme_colors_accessor_case!(
    theme_colors_accessor_text_disabled,
    text_disabled,
    TextDisabled
);
theme_colors_accessor_case!(
    theme_colors_accessor_status_bar_background,
    status_bar_background,
    StatusBarBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_title_bar_background,
    title_bar_background,
    TitleBarBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_toolbar_background,
    toolbar_background,
    ToolbarBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_tab_bar_background,
    tab_bar_background,
    TabBarBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_panel_background,
    panel_background,
    PanelBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_scrollbar_thumb_background,
    scrollbar_thumb_background,
    ScrollbarThumbBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_editor_foreground,
    editor_foreground,
    EditorForeground
);
theme_colors_accessor_case!(
    theme_colors_accessor_editor_background,
    editor_background,
    EditorBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_editor_line_number,
    editor_line_number,
    EditorLineNumber
);
theme_colors_accessor_case!(
    theme_colors_accessor_terminal_background,
    terminal_background,
    TerminalBackground
);
theme_colors_accessor_case!(
    theme_colors_accessor_terminal_foreground,
    terminal_foreground,
    TerminalForeground
);
theme_colors_accessor_case!(
    theme_colors_accessor_version_control_added,
    version_control_added,
    VersionControlAdded
);
theme_colors_accessor_case!(
    theme_colors_accessor_link_text_hover,
    link_text_hover,
    LinkTextHover
);

#[test]
fn editor_code_lens_foreground_falls_back_to_text_muted() {
    let mut colors = ThemeColors::light();
    colors.editor_code_lens_foreground = None;
    colors.text_muted = hsla(0.5, 0.4, 0.3, 1.);
    assert_eq!(
        colors.color(ThemeColorField::EditorCodeLensForeground),
        colors.text_muted
    );
}

#[test]
fn editor_code_lens_foreground_prefers_explicit_color() {
    let mut colors = ThemeColors::dark();
    let explicit = hsla(0.2, 0.6, 0.7, 1.);
    colors.text_muted = hsla(0.5, 0.4, 0.3, 1.);
    colors.editor_code_lens_foreground = Some(explicit);
    assert_eq!(
        colors.color(ThemeColorField::EditorCodeLensForeground),
        explicit
    );
}

#[test]
fn theme_color_iter_covers_every_field_once() {
    let colors = ThemeColors::dark();
    let fields: Vec<ThemeColorField> = colors.iter().map(|(field, _)| field).collect();
    let expected: Vec<ThemeColorField> = ThemeColorField::iter().collect();
    let field_names: Vec<&str> = fields.iter().map(|field| field.as_ref()).collect();
    let expected_names: Vec<&str> = expected.iter().map(|field| field.as_ref()).collect();
    assert_eq!(field_names, expected_names);
    let mut names = field_names;
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), fields.len());
}

#[test]
fn theme_color_to_vec_matches_iter_values() {
    let colors = ThemeColors::light();
    let via_vec = colors.to_vec();
    let via_iter: Vec<(ThemeColorField, Hsla)> = colors.iter().collect();
    assert_eq!(via_vec.len(), via_iter.len());
    for ((vec_field, vec_color), (iter_field, iter_color)) in via_vec.iter().zip(via_iter.iter()) {
        assert_eq!(vec_field.as_ref(), iter_field.as_ref());
        assert_eq!(vec_color, iter_color);
    }
    assert_eq!(via_vec.len(), ThemeColorField::iter().count());
}

macro_rules! surface_overlay_case {
    ($name:ident, $background:expr, $surface:expr, $overlay:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut colors = ThemeColors::dark();
            colors.background = $background;
            colors.surface_background = $surface;
            colors.panel_overlay_background = $overlay;
            assert_eq!(colors.surface_overlay_background(), $expected);
        }
    };
}

surface_overlay_case!(
    surface_overlay_both_opaque_returns_surface,
    hsla(0.1, 0.2, 0.3, 1.),
    hsla(0.4, 0.5, 0.6, 1.),
    hsla(0.9, 0.9, 0.9, 1.),
    hsla(0.4, 0.5, 0.6, 1.)
);
surface_overlay_case!(
    surface_overlay_opaque_background_returns_background,
    hsla(0.1, 0.2, 0.3, 1.),
    hsla(0.4, 0.5, 0.6, 0.),
    hsla(0.9, 0.9, 0.9, 1.),
    hsla(0.1, 0.2, 0.3, 1.)
);
surface_overlay_case!(
    surface_overlay_opaque_surface_returns_surface,
    hsla(0.1, 0.2, 0.3, 0.),
    hsla(0.4, 0.5, 0.6, 1.),
    hsla(0.9, 0.9, 0.9, 1.),
    hsla(0.4, 0.5, 0.6, 1.)
);
surface_overlay_case!(
    surface_overlay_both_translucent_uses_panel_overlay,
    hsla(0.1, 0.2, 0.3, 0.),
    hsla(0.4, 0.5, 0.6, 0.),
    hsla(0.9, 0.9, 0.9, 1.),
    hsla(0.9, 0.9, 0.9, 1.)
);
surface_overlay_case!(
    surface_overlay_both_translucent_uses_panel_overlay_1,
    hsla(0.1, 0.2, 0.3, 0.5),
    hsla(0.4, 0.5, 0.6, 0.5),
    hsla(0.8, 0.2, 0.4, 1.),
    hsla(0.8, 0.2, 0.4, 1.)
);
surface_overlay_case!(
    surface_overlay_translucent_background_blends_to_surface,
    hsla(0.1, 0.2, 0.3, 0.5),
    hsla(0.4, 0.5, 0.6, 1.),
    hsla(0.9, 0.9, 0.9, 1.),
    hsla(0.4, 0.5, 0.6, 1.)
);

#[test]
fn accent_colors_dark_and_light_share_thirteen_distinct_colors() {
    let dark = AccentColors::dark();
    let light = AccentColors::light();
    assert_eq!(dark.0.len(), 13);
    assert_eq!(light.0.len(), 13);
    assert_eq!(dark, light);
    for index in 0..13 {
        for other in (index + 1)..13 {
            assert_ne!(dark.0[index], dark.0[other]);
            assert_ne!(light.0[index], light.0[other]);
        }
    }
}

#[test]
fn accent_colors_default_is_dark_set() {
    assert_eq!(AccentColors::default(), AccentColors::dark());
}

macro_rules! accent_index_case {
    ($name:ident, $index:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let accents = AccentColors::dark();
            assert_eq!(accents.color_for_index($index), accents.0[$expected]);
        }
    };
}

accent_index_case!(accent_index_zero, 0, 0);
accent_index_case!(accent_index_six, 6, 6);
accent_index_case!(accent_index_twelve, 12, 12);
accent_index_case!(accent_index_twenty_six_wraps, 26, 0);
accent_index_case!(accent_index_max_wraps, u32::MAX, 8);

#[test]
fn player_colors_dark_and_light_have_eight_players() {
    assert_eq!(PlayerColors::dark().0.len(), 8);
    assert_eq!(PlayerColors::light().0.len(), 8);
}

#[test]
fn player_colors_default_is_dark_set() {
    assert_eq!(PlayerColors::default(), PlayerColors::dark());
}

#[test]
fn player_colors_local_is_first_player() {
    let players = PlayerColors::light();
    assert_eq!(players.local(), players.0[0]);
}

#[test]
fn player_colors_agent_and_absent_are_last_player() {
    let players = PlayerColors::dark();
    assert_eq!(players.agent(), *players.0.last().unwrap());
    assert_eq!(players.absent(), *players.0.last().unwrap());
}

#[test]
fn player_colors_read_only_desaturates_local_player() {
    let players = PlayerColors::dark();
    let local = players.local();
    let read_only = players.read_only();
    assert_eq!(read_only.cursor.h, local.cursor.h);
    assert_eq!(read_only.cursor.s, 0.);
    assert_eq!(read_only.background.s, 0.);
    assert_eq!(read_only.selection.s, 0.);
}

macro_rules! participant_case {
    ($name:ident, $index:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let players = PlayerColors::dark();
            assert_eq!(players.color_for_participant($index), players.0[$expected]);
        }
    };
}

participant_case!(participant_zero_is_second_player, 0, 1);
participant_case!(participant_one_is_third_player, 1, 2);
participant_case!(participant_five_is_last_player, 5, 6);
participant_case!(participant_six_is_last_player, 6, 7);
participant_case!(participant_seven_wraps_to_second, 7, 1);
participant_case!(participant_thirteen_is_last_player, 13, 7);
participant_case!(participant_fourteen_wraps_to_second, 14, 1);
participant_case!(participant_max_wraps, u32::MAX, 4);

#[test]
fn status_colors_dark_has_expected_semantic_colors() {
    let status = StatusColors::dark();
    assert_eq!(status.error, red().dark().step_9());
    assert_eq!(status.success, grass().dark().step_9());
    assert_eq!(status.warning, yellow().dark().step_9());
    assert_eq!(status.ignored, neutral().dark().step_9());
}

#[test]
fn status_colors_light_has_expected_semantic_colors() {
    let status = StatusColors::light();
    assert_eq!(status.error, red().light().step_9());
    assert_eq!(status.success, grass().light().step_9());
    assert_eq!(status.warning, yellow().light().step_9());
    assert_eq!(status.ignored, neutral().light().step_9());
}

#[test]
fn status_colors_dark_backgrounds_are_translucent_for_created_deleted_modified() {
    let status = StatusColors::dark();
    assert_eq!(status.created_background.a, 0.25);
    assert_eq!(status.deleted_background.a, 0.25);
    assert_eq!(status.modified_background.a, 0.25);
}

#[test]
fn status_colors_light_backgrounds_are_opaque() {
    let status = StatusColors::light();
    assert!(status.created_background.is_opaque());
    assert!(status.deleted_background.is_opaque());
    assert!(status.modified_background.is_opaque());
}

#[test]
fn status_colors_diagnostic_maps_error_warning_info() {
    for status in [StatusColors::dark(), StatusColors::light()] {
        let diagnostic = status.diagnostic();
        assert_eq!(diagnostic.error, status.error);
        assert_eq!(diagnostic.warning, status.warning);
        assert_eq!(diagnostic.info, status.info);
    }
}

#[test]
fn system_colors_default_transparent_is_fully_transparent() {
    let colors = SystemColors::default();
    assert_eq!(colors.transparent, hsla(0., 0., 0., 0.));
}

#[test]
fn system_colors_default_traffic_lights_have_expected_values() {
    let colors = SystemColors::default();
    assert_eq!(
        colors.mac_os_traffic_light_red,
        hsla(0.0139, 0.79, 0.65, 1.0)
    );
    assert_eq!(
        colors.mac_os_traffic_light_yellow,
        hsla(0.114, 0.88, 0.63, 1.0)
    );
    assert_eq!(
        colors.mac_os_traffic_light_green,
        hsla(0.313, 0.49, 0.55, 1.0)
    );
}

macro_rules! status_defaults_case {
    ($name:ident, $field:ident, $bg_field:ident) => {
        #[test]
        fn $name() {
            let fg = hsla(0.4, 0.7, 0.5, 1.);
            let mut refinement = StatusColorsRefinement::default();
            refinement.$field = Some(fg);
            apply_status_color_defaults(&mut refinement);
            assert_eq!(refinement.$bg_field, Some(fg.opacity(0.25)));
        }
    };
}

status_defaults_case!(status_defaults_deleted, deleted, deleted_background);
status_defaults_case!(status_defaults_created, created, created_background);
status_defaults_case!(status_defaults_modified, modified, modified_background);
status_defaults_case!(status_defaults_conflict, conflict, conflict_background);
status_defaults_case!(status_defaults_error, error, error_background);
status_defaults_case!(status_defaults_hidden, hidden, hidden_background);

#[test]
fn status_defaults_keep_explicit_background() {
    let mut refinement = StatusColorsRefinement::default();
    let explicit = hsla(0.1, 0.2, 0.3, 1.);
    refinement.deleted = Some(hsla(0.4, 0.7, 0.5, 1.));
    refinement.deleted_background = Some(explicit);
    apply_status_color_defaults(&mut refinement);
    assert_eq!(refinement.deleted_background, Some(explicit));
}

#[test]
fn status_defaults_leave_missing_foreground_without_background() {
    let mut refinement = StatusColorsRefinement::default();
    apply_status_color_defaults(&mut refinement);
    assert_eq!(refinement.deleted_background, None);
    assert_eq!(refinement.created_background, None);
    assert_eq!(refinement.modified_background, None);
    assert_eq!(refinement.conflict_background, None);
    assert_eq!(refinement.error_background, None);
    assert_eq!(refinement.hidden_background, None);
}

#[test]
fn status_defaults_do_not_touch_hint_info_warning() {
    let mut refinement = StatusColorsRefinement::default();
    refinement.hint = Some(hsla(0.1, 0.2, 0.3, 1.));
    refinement.warning = Some(hsla(0.2, 0.3, 0.4, 1.));
    apply_status_color_defaults(&mut refinement);
    assert_eq!(refinement.hint_background, None);
    assert_eq!(refinement.warning_background, None);
}

#[test]
fn theme_color_defaults_use_translucent_local_selection() {
    let players = PlayerColors::dark();
    let local_selection = players.local().selection;
    let mut refinement = ThemeColorsRefinement::default();
    apply_theme_color_defaults(&mut refinement, &players);
    assert_eq!(
        refinement.element_selection_background,
        Some(local_selection.alpha(0.25))
    );
}

#[test]
fn theme_color_defaults_make_opaque_local_selection_translucent() {
    let mut players = PlayerColors::dark();
    players.0[0].selection = hsla(0.3, 0.5, 0.5, 1.);
    let mut refinement = ThemeColorsRefinement::default();
    apply_theme_color_defaults(&mut refinement, &players);
    assert_eq!(
        refinement.element_selection_background,
        Some(hsla(0.3, 0.5, 0.5, 0.25))
    );
}

#[test]
fn theme_color_defaults_keep_translucent_local_selection_alpha() {
    let mut players = PlayerColors::dark();
    players.0[0].selection = hsla(0.3, 0.5, 0.5, 0.4);
    let mut refinement = ThemeColorsRefinement::default();
    apply_theme_color_defaults(&mut refinement, &players);
    assert_eq!(
        refinement.element_selection_background,
        Some(hsla(0.3, 0.5, 0.5, 0.4))
    );
}

#[test]
fn theme_color_defaults_keep_explicit_selection_background() {
    let players = PlayerColors::dark();
    let explicit = hsla(0.1, 0.2, 0.3, 1.);
    let mut refinement = ThemeColorsRefinement::default();
    refinement.element_selection_background = Some(explicit);
    apply_theme_color_defaults(&mut refinement, &players);
    assert_eq!(refinement.element_selection_background, Some(explicit));
}

macro_rules! tiling_case {
    ($name:ident, $top:expr, $left:expr, $right:expr, $bottom:expr) => {
        #[test]
        fn $name() {
            let tiling = Tiling {
                top: $top,
                left: $left,
                right: $right,
                bottom: $bottom,
            };
            let radii = client_decoration_corner_radii(tiling);
            let radius = crate::CLIENT_SIDE_DECORATION_ROUNDING;
            assert_eq!(
                radii,
                Corners {
                    top_left: if !$top && !$left { radius } else { px(0.) },
                    top_right: if !$top && !$right { radius } else { px(0.) },
                    bottom_right: if !$bottom && !$right { radius } else { px(0.) },
                    bottom_left: if !$bottom && !$left { radius } else { px(0.) },
                }
            );
        }
    };
}

tiling_case!(tiling_none, false, false, false, false);
tiling_case!(tiling_top, true, false, false, false);
tiling_case!(tiling_left, false, true, false, false);
tiling_case!(tiling_right, false, false, true, false);
tiling_case!(tiling_bottom, false, false, false, true);
tiling_case!(tiling_top_left, true, true, false, false);
tiling_case!(tiling_top_right, true, false, true, false);
tiling_case!(tiling_bottom_left, false, true, false, true);
tiling_case!(tiling_bottom_right, false, false, true, true);
tiling_case!(tiling_horizontal, false, true, true, false);
tiling_case!(tiling_vertical, true, false, false, true);
tiling_case!(tiling_top_and_bottom, true, false, false, true);
tiling_case!(tiling_left_and_right, false, true, true, false);
tiling_case!(tiling_three_sides_missing_bottom, true, true, true, false);
tiling_case!(tiling_three_sides_missing_top, false, true, true, true);
tiling_case!(tiling_all, true, true, true, true);

#[test]
fn appearance_is_light_reports_light_and_dark_correctly() {
    assert!(Appearance::Light.is_light());
    assert!(!Appearance::Dark.is_light());
}

macro_rules! window_appearance_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(Appearance::from($input), $expected);
        }
    };
}

window_appearance_case!(
    window_light_maps_to_light,
    WindowAppearance::Light,
    Appearance::Light
);
window_appearance_case!(
    window_vibrant_light_maps_to_light,
    WindowAppearance::VibrantLight,
    Appearance::Light
);
window_appearance_case!(
    window_dark_maps_to_dark,
    WindowAppearance::Dark,
    Appearance::Dark
);
window_appearance_case!(
    window_vibrant_dark_maps_to_dark,
    WindowAppearance::VibrantDark,
    Appearance::Dark
);

#[test]
fn system_appearance_defaults_to_dark() {
    assert_eq!(crate::SystemAppearance::default().0, Appearance::Dark);
}

#[test]
fn zed_default_themes_contains_dark_theme() {
    let family = zed_default_themes();
    assert_eq!(family.name.as_ref(), "Zed Default");
    assert_eq!(family.author.as_ref(), "");
    assert_eq!(family.themes.len(), 1);
    assert_eq!(family.themes[0].appearance, Appearance::Dark);
    assert_eq!(family.themes[0].name.as_ref(), crate::DEFAULT_DARK_THEME);
}

#[test]
fn theme_accessors_return_style_colors() {
    let family = zed_default_themes();
    let theme = &family.themes[0];
    assert_eq!(*theme.colors(), theme.styles.colors);
    assert_eq!(*theme.status(), theme.styles.status);
    assert_eq!(*theme.players(), theme.styles.player);
    assert_eq!(*theme.accents(), theme.styles.accents);
    assert_eq!(*theme.system(), theme.styles.system);
    assert!(std::sync::Arc::ptr_eq(theme.syntax(), &theme.styles.syntax));
    assert_eq!(theme.appearance(), Appearance::Dark);
    assert_eq!(
        theme.window_background_appearance(),
        theme.styles.window_background_appearance
    );
}

#[test]
fn theme_darken_uses_dark_amount_for_dark_themes() {
    let family = zed_default_themes();
    let theme = &family.themes[0];
    let color = hsla(0., 0., 0.5, 1.);
    let darkened = theme.darken(color, 0.1, 0.2);
    assert!((darkened.l - 0.3).abs() < 1e-6);
}

#[test]
fn theme_darken_uses_light_amount_for_light_themes() {
    let family = zed_default_themes();
    let mut theme = family.themes.into_iter().next().unwrap();
    theme.appearance = Appearance::Light;
    let color = hsla(0., 0., 0.5, 1.);
    let darkened = theme.darken(color, 0.1, 0.2);
    assert!((darkened.l - 0.4).abs() < 1e-6);
}

#[test]
fn theme_darken_clamps_lightness_at_zero() {
    let family = zed_default_themes();
    let theme = &family.themes[0];
    let color = hsla(0., 0., 0.1, 1.);
    assert_eq!(theme.darken(color, 0.5, 0.5).l, 0.);
}

#[test]
fn theme_darken_preserves_hue_saturation_and_alpha() {
    let family = zed_default_themes();
    let theme = &family.themes[0];
    let color = hsla(0.25, 0.6, 0.8, 0.5);
    let darkened = theme.darken(color, 0.1, 0.2);
    assert_eq!(darkened.h, color.h);
    assert_eq!(darkened.s, color.s);
    assert_eq!(darkened.a, color.a);
}

#[test]
fn icon_theme_deserializes_dark_family_content() {
    let family = deserialize_icon_theme(
        br#"{"name":"Family","author":"Author","themes":[{"name":"Dark","appearance":"dark"}]}"#,
    )
    .unwrap();
    assert_eq!(family.name, "Family");
    assert_eq!(family.author, "Author");
    assert_eq!(family.themes.len(), 1);
    assert_eq!(family.themes[0].name, "Dark");
}

#[test]
fn icon_theme_deserializes_light_appearance() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"Light","appearance":"light"}]}"#,
    )
    .unwrap();
    assert!(matches!(
        family.themes[0].appearance,
        crate::AppearanceContent::Light
    ));
}

#[test]
fn icon_theme_defaults_icon_maps_to_empty() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark"}]}"#,
    )
    .unwrap();
    let theme = &family.themes[0];
    assert!(theme.directory_icons.collapsed.is_none());
    assert!(theme.directory_icons.expanded.is_none());
    assert!(theme.named_directory_icons.is_empty());
    assert!(theme.chevron_icons.collapsed.is_none());
    assert!(theme.file_stems.is_empty());
    assert!(theme.file_suffixes.is_empty());
    assert!(theme.file_icons.is_empty());
}

#[test]
fn icon_theme_reads_directory_and_chevron_icons() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark","directory_icons":{"collapsed":"c.svg","expanded":"e.svg"},"chevron_icons":{"collapsed":"cc.svg","expanded":"ce.svg"}}]}"#,
    )
    .unwrap();
    let theme = &family.themes[0];
    assert_eq!(theme.directory_icons.collapsed.as_deref(), Some("c.svg"));
    assert_eq!(theme.directory_icons.expanded.as_deref(), Some("e.svg"));
    assert_eq!(theme.chevron_icons.collapsed.as_deref(), Some("cc.svg"));
    assert_eq!(theme.chevron_icons.expanded.as_deref(), Some("ce.svg"));
}

#[test]
fn icon_theme_reads_named_directory_icons() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark","named_directory_icons":{"src":{"collapsed":"src_c.svg","expanded":"src_e.svg"}}}]}"#,
    )
    .unwrap();
    let folder = family.themes[0].named_directory_icons.get("src").unwrap();
    assert_eq!(folder.collapsed.as_deref(), Some("src_c.svg"));
    assert_eq!(folder.expanded.as_deref(), Some("src_e.svg"));
}

#[test]
fn icon_theme_reads_stems_suffixes_and_file_definitions() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark","file_stems":{"Dockerfile":"docker"},"file_suffixes":{"rs":"rust"},"file_icons":{"rust":{"path":"icons/rust.svg"}}}]}"#,
    )
    .unwrap();
    let theme = &family.themes[0];
    assert_eq!(
        theme.file_stems.get("Dockerfile").map(String::as_str),
        Some("docker")
    );
    assert_eq!(
        theme.file_suffixes.get("rs").map(String::as_str),
        Some("rust")
    );
    assert_eq!(
        theme.file_icons.get("rust").map(|icon| icon.path.as_ref()),
        Some("icons/rust.svg")
    );
}

#[test]
fn icon_theme_deserialization_rejects_invalid_json() {
    assert!(deserialize_icon_theme(b"{not json").is_err());
}

#[test]
fn icon_theme_deserialization_accepts_lenient_json() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark",}]}"#,
    )
    .unwrap();
    assert_eq!(family.themes.len(), 1);
}

#[test]
fn default_icon_theme_has_default_identity_and_folder_icons() {
    let theme = default_icon_theme();
    assert_eq!(theme.name.as_ref(), crate::DEFAULT_ICON_THEME_NAME);
    assert!(theme.directory_icons.collapsed.is_some());
    assert!(theme.named_directory_icons.contains_key(".github"));
    assert!(!theme.file_icons.is_empty());
    assert!(!theme.file_suffixes.is_empty());
}

#[test]
fn default_icon_theme_is_shared_between_calls() {
    let first = default_icon_theme();
    let second = default_icon_theme();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
}

#[test]
fn player_color_default_is_transparent() {
    let player = PlayerColor::default();
    assert_eq!(player.cursor, Hsla::default());
    assert_eq!(player.background, Hsla::default());
    assert_eq!(player.selection, Hsla::default());
}

#[test]
fn theme_family_fields_are_constructed_with_default_scales() {
    let family: ThemeFamily = zed_default_themes();
    assert_eq!(family.scales.gray.name().as_ref(), "Gray");
    assert_eq!(family.scales.white.name().as_ref(), "White");
}

#[test]
fn rgba_conversion_of_parsed_color_is_stable() {
    let color = try_parse_color("#336699").unwrap();
    let round_trip = Rgba::from(color);
    let back = Hsla::from(round_trip);
    rgba_close(Rgba::from(back), round_trip);
}
