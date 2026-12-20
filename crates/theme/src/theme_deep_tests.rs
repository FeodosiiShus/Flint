use crate::default_colors::neutral;
use crate::fallback_themes::{zed_default_dark, zed_default_themes};
use crate::*;
use gpui::{Tiling, WindowAppearance, hsla, px};
use strum::IntoEnumIterator;

fn rgba_close(actual: gpui::Rgba, expected: gpui::Rgba) {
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

macro_rules! extra_color_roundtrip {
    ($name:ident, $hex:expr) => {
        #[test]
        fn $name() {
            let color = try_parse_color($hex).expect("valid hex");
            let oklab = hsla_to_oklab(color);
            assert!(oklab.l.is_finite() && oklab.a.is_finite() && oklab.b.is_finite());
            let oklch = hsla_to_oklch(color);
            assert!(oklch.l.is_finite() && oklch.chroma.is_finite() && oklch.hue.is_finite());
            let round_tripped = oklch_to_hsla(oklch, color.a);
            rgba_close(round_tripped.to_rgb(), color.to_rgb());
            assert!((round_tripped.a - color.a).abs() < 1e-6);
        }
    };
}

extra_color_roundtrip!(extra_roundtrip_coral, "#ff7f50");
extra_color_roundtrip!(extra_roundtrip_teal, "#008080");
extra_color_roundtrip!(extra_roundtrip_olive, "#808000");
extra_color_roundtrip!(extra_roundtrip_maroon, "#800000");
extra_color_roundtrip!(extra_roundtrip_salmon, "#fa8072");
extra_color_roundtrip!(extra_roundtrip_sky, "#87ceeb");
extra_color_roundtrip!(extra_roundtrip_lavender, "#e6e6fa");
extra_color_roundtrip!(extra_roundtrip_slategray, "#708090");
extra_color_roundtrip!(extra_roundtrip_dark_green, "#006400");
extra_color_roundtrip!(extra_roundtrip_semi_transparent, "#33669980");

#[test]
fn extra_roundtrip_preserves_requested_alpha() {
    let color = try_parse_color("#33669980").unwrap();
    for alpha in [0.0, 0.1, 0.5, 0.9, 1.0] {
        let converted = oklch_to_hsla(hsla_to_oklch(color), alpha);
        assert!((converted.a - alpha).abs() < 1e-6);
    }
}

#[test]
fn oklab_is_achromatic_for_equal_rgb_grays() {
    for level in [0.1, 0.3, 0.5, 0.7, 0.9] {
        let oklab = hsla_to_oklab(hsla(0., 0., level, 1.));
        assert!(oklab.a.abs() < 1e-4);
        assert!(oklab.b.abs() < 1e-4);
    }
}

#[test]
fn oklch_hue_is_in_turn_range_for_primary_hues() {
    for hue in [0.0, 0.12, 0.25, 0.4, 0.55, 0.7, 0.85] {
        let oklch = hsla_to_oklch(hsla(hue, 0.8, 0.5, 1.));
        assert!(oklch.hue >= 0.0 && oklch.hue < 360.0, "hue {}", oklch.hue);
    }
}

#[test]
fn oklch_zero_chroma_preserves_lightness_and_alpha() {
    let converted = oklch_to_hsla(
        Oklch {
            l: 0.5,
            chroma: 0.0,
            hue: 0.0,
        },
        0.75,
    );
    let oklab = hsla_to_oklab(converted);
    assert!((oklab.l - 0.5).abs() < 0.01);
    assert!((converted.a - 0.75).abs() < 1e-6);
}

#[test]
fn oklab_and_oklch_struct_fields_compare_exactly() {
    let lab = Oklab {
        l: 0.4,
        a: 0.1,
        b: -0.2,
    };
    assert_eq!(
        lab,
        Oklab {
            l: 0.4,
            a: 0.1,
            b: -0.2
        }
    );
    assert_ne!(
        lab,
        Oklab {
            l: 0.5,
            a: 0.1,
            b: -0.2
        }
    );
    let lch = Oklch {
        l: 0.6,
        chroma: 0.2,
        hue: 120.0,
    };
    assert_eq!(
        lch,
        Oklch {
            l: 0.6,
            chroma: 0.2,
            hue: 120.0
        }
    );
    assert_ne!(
        lch,
        Oklch {
            l: 0.6,
            chroma: 0.2,
            hue: 121.0
        }
    );
}

#[test]
fn parse_color_accepts_tabs_and_newlines_around_input() {
    let color = try_parse_color(" \t#00ff00\n").unwrap();
    rgba_close(color.to_rgb(), gpui::rgb(0x00ff00));
}

#[test]
fn parse_color_rejects_unicode_lookalike_digits() {
    assert!(try_parse_color("#１２３４５６").is_err());
    assert!(try_parse_color("#abc\u{200B}").is_err());
}

#[test]
fn parse_color_uppercase_and_lowercase_match() {
    let upper = try_parse_color("#ABCDEF").unwrap();
    let lower = try_parse_color("#abcdef").unwrap();
    assert_eq!(upper, lower);
}

#[test]
fn ui_density_from_string_rejects_case_and_whitespace_variants() {
    assert_eq!(UiDensity::from("Compact".to_string()), UiDensity::Default);
    assert_eq!(UiDensity::from(" compact".to_string()), UiDensity::Default);
    assert_eq!(
        UiDensity::from("COMFORTABLE".to_string()),
        UiDensity::Default
    );
}

#[test]
fn ui_density_string_roundtrip() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let string = String::from(density);
        assert_eq!(UiDensity::from(string), density);
    }
}

#[test]
fn ui_density_hash_and_ordering_support_use_as_map_key() {
    let mut map = std::collections::HashSet::new();
    map.insert(UiDensity::Compact);
    map.insert(UiDensity::Default);
    map.insert(UiDensity::Compact);
    assert_eq!(map.len(), 2);
    let mut sorted = vec![
        UiDensity::Comfortable,
        UiDensity::Compact,
        UiDensity::Default,
    ];
    sorted.sort();
    assert_eq!(
        sorted,
        vec![
            UiDensity::Compact,
            UiDensity::Default,
            UiDensity::Comfortable
        ]
    );
}

#[test]
fn ui_density_deserializes_from_aliases() {
    assert_eq!(
        serde_json::from_str::<UiDensity>("\"compact\"").unwrap(),
        UiDensity::Compact
    );
    assert_eq!(
        serde_json::from_str::<UiDensity>("\"default\"").unwrap(),
        UiDensity::Default
    );
    assert_eq!(
        serde_json::from_str::<UiDensity>("\"comfortable\"").unwrap(),
        UiDensity::Comfortable
    );
}

#[test]
fn ui_density_rejects_unknown_serde_value() {
    assert!(serde_json::from_str::<UiDensity>("\"dense\"").is_err());
    assert!(serde_json::from_str::<UiDensity>("1").is_err());
    assert!(serde_json::from_str::<UiDensity>("null").is_err());
}

#[test]
fn ui_density_schema_lists_three_values() {
    let schema = serde_json::to_value(schemars::schema_for!(UiDensity)).unwrap();
    let text = schema.to_string();
    assert!(text.contains("\"compact\""));
    assert!(text.contains("\"default\""));
    assert!(text.contains("\"comfortable\""));
}

#[test]
fn buffer_line_height_custom_zero_and_negative_are_stored() {
    assert_eq!(BufferLineHeight::Custom(0.0).value(), 0.0);
    assert_eq!(BufferLineHeight::Custom(-1.5).value(), -1.5);
    assert_eq!(BufferLineHeight::Custom(10.0).value(), 10.0);
}

#[test]
fn buffer_line_height_variants_are_copy_and_comparable() {
    let value = BufferLineHeight::Standard;
    let copied = value;
    assert_eq!(value, copied);
    assert_ne!(BufferLineHeight::Comfortable, BufferLineHeight::Standard);
    assert_ne!(BufferLineHeight::Standard, BufferLineHeight::Custom(1.3));
}

#[test]
fn client_side_decoration_constants_have_expected_pixel_sizes() {
    assert_eq!(CLIENT_SIDE_DECORATION_ROUNDING, px(10.0));
    assert_eq!(CLIENT_SIDE_DECORATION_SHADOW, px(10.0));
    assert_eq!(CLIENT_SIDE_DECORATION_BORDER, px(1.0));
}

#[test]
fn client_decoration_corner_radii_all_untiled_rounds_all_corners() {
    let radii = client_decoration_corner_radii(Tiling {
        top: false,
        left: false,
        right: false,
        bottom: false,
    });
    assert_eq!(radii.top_left, px(10.0));
    assert_eq!(radii.top_right, px(10.0));
    assert_eq!(radii.bottom_left, px(10.0));
    assert_eq!(radii.bottom_right, px(10.0));
}

#[test]
fn client_decoration_corner_radii_top_tiled_keeps_bottom_corners() {
    let radii = client_decoration_corner_radii(Tiling {
        top: true,
        left: false,
        right: false,
        bottom: false,
    });
    assert_eq!(radii.top_left, px(0.0));
    assert_eq!(radii.top_right, px(0.0));
    assert_eq!(radii.bottom_left, px(10.0));
    assert_eq!(radii.bottom_right, px(10.0));
}

#[test]
fn client_decoration_corner_radii_left_tiled_keeps_right_corners() {
    let radii = client_decoration_corner_radii(Tiling {
        top: false,
        left: true,
        right: false,
        bottom: false,
    });
    assert_eq!(radii.top_left, px(0.0));
    assert_eq!(radii.bottom_left, px(0.0));
    assert_eq!(radii.top_right, px(10.0));
    assert_eq!(radii.bottom_right, px(10.0));
}

#[test]
fn client_decoration_corner_radii_right_tiled_keeps_left_corners() {
    let radii = client_decoration_corner_radii(Tiling {
        top: false,
        left: false,
        right: true,
        bottom: false,
    });
    assert_eq!(radii.top_right, px(0.0));
    assert_eq!(radii.bottom_right, px(0.0));
    assert_eq!(radii.top_left, px(10.0));
    assert_eq!(radii.bottom_left, px(10.0));
}

#[test]
fn client_decoration_corner_radii_bottom_tiled_keeps_top_corners() {
    let radii = client_decoration_corner_radii(Tiling {
        top: false,
        left: false,
        right: false,
        bottom: true,
    });
    assert_eq!(radii.bottom_left, px(0.0));
    assert_eq!(radii.bottom_right, px(0.0));
    assert_eq!(radii.top_left, px(10.0));
    assert_eq!(radii.top_right, px(10.0));
}

#[test]
fn client_decoration_corner_radii_all_tiled_rounds_nothing() {
    let radii = client_decoration_corner_radii(Tiling {
        top: true,
        left: true,
        right: true,
        bottom: true,
    });
    assert_eq!(radii.top_left, px(0.0));
    assert_eq!(radii.top_right, px(0.0));
    assert_eq!(radii.bottom_left, px(0.0));
    assert_eq!(radii.bottom_right, px(0.0));
}

#[test]
fn appearance_covers_all_window_appearances() {
    assert_eq!(Appearance::from(WindowAppearance::Light), Appearance::Light);
    assert_eq!(
        Appearance::from(WindowAppearance::VibrantLight),
        Appearance::Light
    );
    assert_eq!(Appearance::from(WindowAppearance::Dark), Appearance::Dark);
    assert_eq!(
        Appearance::from(WindowAppearance::VibrantDark),
        Appearance::Dark
    );
    assert!(Appearance::Light.is_light());
    assert!(!Appearance::Dark.is_light());
}

#[test]
fn appearance_deserializes_pascal_case_variants() {
    assert_eq!(
        serde_json::from_str::<Appearance>("\"Light\"").unwrap(),
        Appearance::Light
    );
    assert_eq!(
        serde_json::from_str::<Appearance>("\"Dark\"").unwrap(),
        Appearance::Dark
    );
    assert!(serde_json::from_str::<Appearance>("\"light\"").is_err());
    assert!(serde_json::from_str::<Appearance>("\"System\"").is_err());
}

#[test]
fn appearance_content_serializes_snake_case() {
    assert_eq!(
        serde_json::to_string(&AppearanceContent::Light).unwrap(),
        "\"light\""
    );
    assert_eq!(
        serde_json::to_string(&AppearanceContent::Dark).unwrap(),
        "\"dark\""
    );
    assert_eq!(
        serde_json::from_str::<AppearanceContent>("\"light\"").unwrap(),
        AppearanceContent::Light
    );
    assert_eq!(
        serde_json::from_str::<AppearanceContent>("\"dark\"").unwrap(),
        AppearanceContent::Dark
    );
    assert!(serde_json::from_str::<AppearanceContent>("\"Light\"").is_err());
}

#[test]
fn appearance_content_schema_lists_light_and_dark() {
    let schema = serde_json::to_value(schemars::schema_for!(AppearanceContent)).unwrap();
    let values = schema["enum"].as_array().unwrap();
    assert_eq!(
        values,
        &[serde_json::json!("light"), serde_json::json!("dark")]
    );
}

#[test]
fn system_colors_default_has_opaque_traffic_lights() {
    let colors = SystemColors::default();
    assert!(colors.mac_os_traffic_light_red.is_opaque());
    assert!(colors.mac_os_traffic_light_yellow.is_opaque());
    assert!(colors.mac_os_traffic_light_green.is_opaque());
    assert_eq!(colors.transparent.a, 0.0);
}

#[test]
fn system_colors_default_is_stable_across_calls() {
    assert_eq!(SystemColors::default(), SystemColors::default());
    assert_ne!(
        SystemColors::default().transparent,
        SystemColors::default().mac_os_traffic_light_red
    );
}

#[test]
fn system_colors_clone_is_equal_and_independent() {
    let colors = SystemColors::default();
    let mut cloned = colors.clone();
    cloned.transparent = hsla(0.5, 0.5, 0.5, 1.0);
    assert_ne!(colors, cloned);
    assert_eq!(colors, SystemColors::default());
}

#[test]
fn theme_color_field_names_are_snake_case_and_stable() {
    assert_eq!(ThemeColorField::Border.as_ref(), "border");
    assert_eq!(ThemeColorField::BorderVariant.as_ref(), "border_variant");
    assert_eq!(ThemeColorField::BorderFocused.as_ref(), "border_focused");
    assert_eq!(
        ThemeColorField::BorderTransparent.as_ref(),
        "border_transparent"
    );
    assert_eq!(
        ThemeColorField::ElevatedSurfaceBackground.as_ref(),
        "elevated_surface_background"
    );
    assert_eq!(
        ThemeColorField::SurfaceBackground.as_ref(),
        "surface_background"
    );
    assert_eq!(
        ThemeColorField::EditorCodeLensForeground.as_ref(),
        "editor_code_lens_foreground"
    );
    assert_eq!(
        ThemeColorField::EditorDocumentHighlightBracketBackground.as_ref(),
        "editor_document_highlight_bracket_background"
    );
    assert_eq!(
        ThemeColorField::TerminalAnsiBrightMagenta.as_ref(),
        "terminal_ansi_bright_magenta"
    );
    assert_eq!(
        ThemeColorField::VersionControlIgnored.as_ref(),
        "version_control_ignored"
    );
}

#[test]
fn theme_color_field_as_ref_has_no_uppercase_characters() {
    for field in ThemeColorField::iter() {
        let name = field.as_ref();
        assert!(!name.is_empty());
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{name}"
        );
    }
}

#[test]
fn theme_colors_default_transparent_fields_match_system_colors() {
    let system = SystemColors::default();
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
        assert_eq!(colors.border_transparent, system.transparent);
        assert_eq!(colors.ghost_element_background, system.transparent);
        assert_eq!(colors.scrollbar_thumb_border.a, 0.0);
        assert_eq!(colors.scrollbar_track_background.a, 0.0);
        assert_eq!(colors.editor_code_lens_foreground, None);
    }
}

#[test]
fn theme_colors_light_and_dark_palette_fields_are_all_opaque() {
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
        for (name, color) in [
            ("border", colors.border),
            ("background", colors.background),
            ("surface_background", colors.surface_background),
            (
                "elevated_surface_background",
                colors.elevated_surface_background,
            ),
            ("element_background", colors.element_background),
            ("text", colors.text),
            ("text_muted", colors.text_muted),
            ("text_placeholder", colors.text_placeholder),
            ("text_disabled", colors.text_disabled),
            ("text_accent", colors.text_accent),
            ("icon", colors.icon),
            ("panel_background", colors.panel_background),
            ("title_bar_background", colors.title_bar_background),
            ("status_bar_background", colors.status_bar_background),
            ("editor_background", colors.editor_background),
            ("editor_foreground", colors.editor_foreground),
            ("terminal_background", colors.terminal_background),
        ] {
            assert!(color.is_opaque(), "{name} should be opaque: {color:?}");
        }
    }
}

#[test]
fn theme_colors_light_alpha_elements_are_translucent() {
    let colors = ThemeColors::light();
    for (name, color) in [
        ("element_hover", colors.element_hover),
        ("element_active", colors.element_active),
        ("element_selected", colors.element_selected),
        ("ghost_element_hover", colors.ghost_element_hover),
        ("ghost_element_active", colors.ghost_element_active),
        ("panel_indent_guide", colors.panel_indent_guide),
        (
            "scrollbar_thumb_background",
            colors.scrollbar_thumb_background,
        ),
        (
            "editor_active_line_background",
            colors.editor_active_line_background,
        ),
        (
            "editor_document_highlight_read_background",
            colors.editor_document_highlight_read_background,
        ),
        ("editor_wrap_guide", colors.editor_wrap_guide),
    ] {
        assert!(
            !color.is_opaque(),
            "{name} should be translucent: {color:?}"
        );
        assert!(
            color.a > 0.0,
            "{name} should have positive alpha: {color:?}"
        );
    }
}

#[test]
fn theme_colors_dark_alpha_elements_are_translucent() {
    let colors = ThemeColors::dark();
    for (name, color) in [
        ("element_hover", colors.element_hover),
        ("element_active", colors.element_active),
        ("element_selected", colors.element_selected),
        ("ghost_element_hover", colors.ghost_element_hover),
        ("ghost_element_active", colors.ghost_element_active),
        ("panel_indent_guide", colors.panel_indent_guide),
        (
            "scrollbar_thumb_background",
            colors.scrollbar_thumb_background,
        ),
        (
            "editor_active_line_background",
            colors.editor_active_line_background,
        ),
        (
            "editor_document_highlight_read_background",
            colors.editor_document_highlight_read_background,
        ),
        ("editor_wrap_guide", colors.editor_wrap_guide),
    ] {
        assert!(
            !color.is_opaque(),
            "{name} should be translucent: {color:?}"
        );
        assert!(
            color.a > 0.0,
            "{name} should have positive alpha: {color:?}"
        );
    }
}

#[test]
fn theme_colors_light_and_dark_have_distinct_backgrounds_and_text() {
    let light = ThemeColors::light();
    let dark = ThemeColors::dark();
    assert_ne!(light.background, dark.background);
    assert_ne!(light.editor_background, dark.editor_background);
    assert_ne!(light.text, dark.text);
    assert_ne!(light.panel_background, dark.panel_background);
    assert_ne!(light.terminal_background, dark.terminal_background);
}

#[test]
fn theme_colors_light_inactive_and_active_line_are_distinct() {
    let colors = ThemeColors::light();
    assert_ne!(colors.editor_line_number, colors.editor_active_line_number);
    assert_ne!(colors.editor_line_number, colors.editor_hover_line_number);
    assert_ne!(
        colors.editor_active_line_number,
        colors.editor_hover_line_number
    );
}

#[test]
fn theme_colors_dark_inactive_and_active_line_are_distinct() {
    let colors = ThemeColors::dark();
    assert_ne!(colors.editor_line_number, colors.editor_active_line_number);
    assert_ne!(colors.editor_line_number, colors.editor_hover_line_number);
    assert_ne!(
        colors.editor_active_line_number,
        colors.editor_hover_line_number
    );
}

#[test]
fn theme_colors_light_diff_hunk_alpha_values_match_contract() {
    let colors = ThemeColors::light();
    assert!((colors.editor_diff_hunk_added_background.a - 0.16).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_added_hollow_background.a - 0.08).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_added_hollow_border.a - 0.48).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_background.a - 0.16).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_hollow_background.a - 0.08).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_hollow_border.a - 0.48).abs() < 1e-6);
}

#[test]
fn theme_colors_dark_diff_hunk_alpha_values_match_contract() {
    let colors = ThemeColors::dark();
    assert!((colors.editor_diff_hunk_added_background.a - 0.12).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_added_hollow_background.a - 0.06).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_added_hollow_border.a - 0.36).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_background.a - 0.12).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_hollow_background.a - 0.06).abs() < 1e-6);
    assert!((colors.editor_diff_hunk_deleted_hollow_border.a - 0.36).abs() < 1e-6);
}

#[test]
fn theme_colors_diff_hunk_added_and_deleted_colors_differ() {
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
        assert_ne!(
            colors.editor_diff_hunk_added_background,
            colors.editor_diff_hunk_deleted_background
        );
        assert_ne!(
            colors.editor_diff_hunk_added_hollow_background,
            colors.editor_diff_hunk_deleted_hollow_background
        );
        assert_ne!(
            colors.editor_diff_hunk_added_hollow_border,
            colors.editor_diff_hunk_deleted_hollow_border
        );
    }
}

#[test]
fn theme_colors_version_control_colors_have_expected_alphas() {
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
        assert!(colors.version_control_added.is_opaque());
        assert!(colors.version_control_deleted.is_opaque());
        assert!(colors.version_control_modified.is_opaque());
        assert!(colors.version_control_renamed.is_opaque());
        assert!((colors.version_control_word_added.a - 0.35).abs() < 1e-6);
        assert!((colors.version_control_word_deleted.a - 0.80).abs() < 1e-6);
        assert!((colors.version_control_conflict_marker_ours.a - 0.5).abs() < 1e-6);
        assert!((colors.version_control_conflict_marker_theirs.a - 0.5).abs() < 1e-6);
        assert_ne!(colors.version_control_added, colors.version_control_deleted);
        assert_ne!(
            colors.version_control_conflict_marker_ours,
            colors.version_control_conflict_marker_theirs
        );
    }
}

#[test]
fn theme_colors_element_selection_background_is_quarter_alpha() {
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
        assert!((colors.element_selection_background.a - 0.25).abs() < 1e-6);
    }
}

#[test]
fn theme_colors_editor_code_lens_falls_back_to_text_muted_in_both_modes() {
    let mut light = ThemeColors::light();
    light.editor_code_lens_foreground = None;
    light.text_muted = hsla(0.2, 0.3, 0.4, 1.0);
    assert_eq!(
        light.color(ThemeColorField::EditorCodeLensForeground),
        light.text_muted
    );
    let mut dark = ThemeColors::dark();
    dark.editor_code_lens_foreground = None;
    dark.text_muted = hsla(0.6, 0.3, 0.4, 1.0);
    assert_eq!(
        dark.color(ThemeColorField::EditorCodeLensForeground),
        dark.text_muted
    );
}

#[test]
fn theme_colors_surface_overlay_extra_cases() {
    let mut colors = ThemeColors::light();
    colors.background = hsla(0.1, 0.2, 0.3, 1.0);
    colors.surface_background = hsla(0.4, 0.5, 0.6, 0.0);
    colors.panel_overlay_background = hsla(0.9, 0.9, 0.9, 1.0);
    assert_eq!(colors.surface_overlay_background(), colors.background);
    colors.background = hsla(0.1, 0.2, 0.3, 0.0);
    colors.surface_background = hsla(0.4, 0.5, 0.6, 1.0);
    assert_eq!(
        colors.surface_overlay_background(),
        colors.surface_background
    );
    colors.background = hsla(0.1, 0.2, 0.3, 0.9);
    colors.surface_background = hsla(0.4, 0.5, 0.6, 0.9);
    assert_eq!(
        colors.surface_overlay_background(),
        colors.panel_overlay_background
    );
}

#[test]
fn theme_colors_refine_leaves_unrelated_fields_untouched() {
    use refineable::Refineable;
    let mut colors = ThemeColors::light();
    let border_before = colors.border;
    let background_before = colors.background;
    let overrides = ThemeColorsRefinement {
        text: Some(hsla(0.5, 0.5, 0.5, 1.0)),
        ..Default::default()
    };
    colors.refine(&overrides);
    assert_eq!(colors.border, border_before);
    assert_eq!(colors.background, background_before);
    assert_eq!(colors.text, hsla(0.5, 0.5, 0.5, 1.0));
}

#[test]
fn theme_colors_to_vec_contains_expected_field_count() {
    let colors = ThemeColors::dark();
    let vec = colors.to_vec();
    let fields = ThemeColorField::iter().collect::<Vec<_>>();
    assert_eq!(vec.len(), fields.len());
    for (index, field) in fields.iter().enumerate() {
        assert_eq!(vec[index].0.as_ref(), field.as_ref());
    }
}

#[test]
fn theme_colors_neutral_surface_and_background_use_sand_scale() {
    assert_eq!(neutral().name().as_ref(), "Sand");
    let light = ThemeColors::light();
    assert_eq!(light.background, neutral().light().step_1());
    assert_eq!(light.surface_background, neutral().light().step_2());
    assert_eq!(
        light.elevated_surface_background,
        neutral().light().step_2()
    );
    let dark = ThemeColors::dark();
    assert_eq!(dark.background, neutral().dark().step_1());
    assert_eq!(dark.surface_background, neutral().dark().step_2());
    assert_eq!(dark.elevated_surface_background, neutral().dark().step_2());
}

#[test]
fn theme_colors_default_surface_and_elevated_surfaces_match() {
    assert_eq!(
        ThemeColors::light().surface_background,
        ThemeColors::light().elevated_surface_background
    );
    assert_eq!(
        ThemeColors::dark().surface_background,
        ThemeColors::dark().elevated_surface_background
    );
}

#[test]
fn default_color_scales_produce_thirteen_indexable_accents_and_players() {
    assert_eq!(AccentColors::dark().0.len(), 13);
    assert_eq!(PlayerColors::dark().0.len(), 8);
    for index in 0..52 {
        let _ = AccentColors::dark().color_for_index(index);
    }
    for index in 0..16 {
        let _ = PlayerColors::dark().color_for_participant(index);
    }
}

#[test]
fn player_colors_dark_have_opaque_distinct_channels_per_player() {
    for player in PlayerColors::dark().0 {
        assert!(player.cursor.is_opaque());
        assert!(player.background.is_opaque());
        assert!(player.selection.is_opaque());
        assert_ne!(player.cursor, player.background);
    }
}

#[test]
fn player_colors_light_have_opaque_distinct_channels_per_player() {
    for player in PlayerColors::light().0 {
        assert!(player.cursor.is_opaque());
        assert!(player.background.is_opaque());
        assert!(player.selection.is_opaque());
        assert_ne!(player.cursor, player.background);
    }
}

#[test]
fn player_colors_read_only_has_zero_saturation_in_both_modes() {
    for players in [PlayerColors::dark(), PlayerColors::light()] {
        let read_only = players.read_only();
        assert_eq!(read_only.cursor.s, 0.0);
        assert_eq!(read_only.background.s, 0.0);
        assert_eq!(read_only.selection.s, 0.0);
    }
}

#[test]
fn player_colors_participant_wraps_and_never_returns_local_for_even_indices() {
    let players = PlayerColors::dark();
    let local = players.local();
    for index in [0u32, 7, 14, 21] {
        assert_eq!(players.color_for_participant(index), players.0[1]);
        assert_ne!(players.color_for_participant(index), local);
    }
}

#[test]
fn accent_colors_next_index_cycles_to_first() {
    let accents = AccentColors::light();
    assert_eq!(accents.color_for_index(13), accents.color_for_index(0));
    assert_eq!(accents.color_for_index(26), accents.color_for_index(0));
    assert_eq!(accents.color_for_index(27), accents.color_for_index(1));
}

#[test]
fn accent_colors_entries_are_opaque() {
    for accents in [AccentColors::dark(), AccentColors::light()] {
        for color in accents.0.iter() {
            assert!(color.is_opaque());
        }
    }
}

#[test]
fn status_colors_dark_groups_have_matching_borders_and_foregrounds() {
    let status = StatusColors::dark();
    assert_eq!(status.conflict, status.conflict_border);
    assert_eq!(status.created, status.created_border);
    assert_eq!(status.deleted, status.deleted_border);
    assert_eq!(status.error, status.error_border);
    assert_eq!(status.hidden, status.hidden_border);
    assert_eq!(status.hint, status.hint_border);
    assert_eq!(status.ignored, status.ignored_border);
    assert_eq!(status.info, status.info_border);
    assert_eq!(status.modified, status.modified_border);
    assert_eq!(status.predictive, status.predictive_border);
    assert_eq!(status.renamed, status.renamed_border);
    assert_eq!(status.success, status.success_border);
    assert_eq!(status.unreachable, status.unreachable_border);
    assert_eq!(status.warning, status.warning_border);
}

#[test]
fn status_colors_light_groups_have_matching_borders_and_foregrounds() {
    let status = StatusColors::light();
    assert_eq!(status.conflict, status.conflict_border);
    assert_eq!(status.created, status.created_border);
    assert_eq!(status.deleted, status.deleted_border);
    assert_eq!(status.error, status.error_border);
    assert_eq!(status.hidden, status.hidden_border);
    assert_eq!(status.hint, status.hint_border);
    assert_eq!(status.ignored, status.ignored_border);
    assert_eq!(status.info, status.info_border);
    assert_eq!(status.modified, status.modified_border);
    assert_eq!(status.predictive, status.predictive_border);
    assert_eq!(status.renamed, status.renamed_border);
    assert_eq!(status.success, status.success_border);
    assert_eq!(status.unreachable, status.unreachable_border);
    assert_eq!(status.warning, status.warning_border);
}

#[test]
fn status_colors_dark_and_light_are_distinct() {
    let dark = StatusColors::dark();
    let light = StatusColors::light();
    assert_ne!(dark, light);
    assert_ne!(dark.hidden, light.hidden);
    assert_ne!(dark.predictive, light.predictive);
}

#[test]
fn status_colors_light_semantic_groups_are_opaque() {
    let status = StatusColors::light();
    for color in [
        status.conflict,
        status.created,
        status.deleted,
        status.error,
        status.hidden,
        status.hint,
        status.ignored,
        status.info,
        status.modified,
        status.renamed,
        status.success,
        status.unreachable,
        status.warning,
    ] {
        assert!(color.is_opaque());
    }
    assert!(!status.predictive.is_opaque());
}

#[test]
fn status_colors_dark_unreachable_uses_step_ten() {
    let status = StatusColors::dark();
    assert_eq!(status.unreachable, neutral().dark().step_10());
    assert_eq!(status.hidden, neutral().dark().step_9());
    assert_ne!(status.unreachable, status.hidden);
}

#[test]
fn status_colors_light_unreachable_uses_step_ten() {
    let status = StatusColors::light();
    assert_eq!(status.unreachable, neutral().light().step_10());
    assert_eq!(status.hidden, neutral().light().step_9());
    assert_ne!(status.unreachable, status.hidden);
}

#[test]
fn status_colors_dark_created_and_deleted_backgrounds_are_translucent_only_for_some_groups() {
    let status = StatusColors::dark();
    assert!(!status.created_background.is_opaque());
    assert!(!status.deleted_background.is_opaque());
    assert!(!status.modified_background.is_opaque());
    assert!(status.conflict_background.is_opaque());
    assert!(status.error_background.is_opaque());
    assert!(status.success_background.is_opaque());
    assert!(status.warning_background.is_opaque());
}

#[test]
fn status_colors_diagnostic_returns_distinct_colors() {
    let status = StatusColors::light();
    let diagnostic = status.diagnostic();
    assert_ne!(diagnostic.error, diagnostic.warning);
    assert_ne!(diagnostic.warning, diagnostic.info);
    assert_eq!(diagnostic.error, status.error);
}

#[test]
fn theme_colors_refine_across_multiple_fields() {
    use refineable::Refineable;
    let mut colors = ThemeColors::dark();
    let overrides = ThemeColorsRefinement {
        border: Some(hsla(0.1, 0.2, 0.3, 1.0)),
        text: Some(hsla(0.2, 0.3, 0.4, 1.0)),
        background: Some(hsla(0.3, 0.4, 0.5, 1.0)),
        ..Default::default()
    };
    colors.refine(&overrides);
    assert_eq!(colors.border, overrides.border.unwrap());
    assert_eq!(colors.text, overrides.text.unwrap());
    assert_eq!(colors.background, overrides.background.unwrap());
}

#[test]
fn status_colors_refine_across_multiple_fields() {
    use refineable::Refineable;
    let mut colors = StatusColors::dark();
    let overrides = StatusColorsRefinement {
        error: Some(hsla(0.1, 0.2, 0.3, 1.0)),
        error_background: Some(hsla(0.2, 0.3, 0.4, 0.5)),
        warning: Some(hsla(0.3, 0.4, 0.5, 1.0)),
        ..Default::default()
    };
    colors.refine(&overrides);
    assert_eq!(colors.error, overrides.error.unwrap());
    assert_eq!(colors.error_background, overrides.error_background.unwrap());
    assert_eq!(colors.warning, overrides.warning.unwrap());
    assert_eq!(colors.success, StatusColors::dark().success);
}

#[test]
fn zed_default_dark_theme_identity_and_background_appearance() {
    let theme = zed_default_dark();
    assert_eq!(theme.id, "one_dark");
    assert_eq!(theme.name.as_ref(), DEFAULT_DARK_THEME);
    assert_eq!(theme.appearance, Appearance::Dark);
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Opaque
    );
}

#[test]
fn zed_default_dark_theme_syntax_contains_core_scopes() {
    let theme = zed_default_dark();
    let syntax = theme.syntax();
    for scope in [
        "keyword",
        "string",
        "comment",
        "function",
        "type",
        "variable",
        "tag",
        "diff.plus",
        "diff.minus",
    ] {
        assert!(
            syntax.style_for_name(scope).is_some(),
            "missing syntax scope {scope}"
        );
    }
}

#[test]
fn zed_default_dark_theme_has_system_transparent_and_expected_accent_count() {
    let theme = zed_default_dark();
    assert_eq!(
        theme.system().transparent,
        SystemColors::default().transparent
    );
    assert_eq!(theme.accents().0.len(), 7);
    assert_eq!(theme.players().0.len(), 8);
}

#[test]
fn zed_default_theme_family_metadata_and_scales() {
    let family = zed_default_themes();
    assert_eq!(family.id, "zed-default");
    assert_eq!(family.name.as_ref(), "Zed Default");
    assert_eq!(family.author.as_ref(), "");
    assert_eq!(family.themes.len(), 1);
    assert_eq!(family.scales.gray.name().as_ref(), "Gray");
    assert_eq!(family.scales.blue.name().as_ref(), "Blue");
}

#[test]
fn theme_clone_shares_syntax_arc_and_preserves_fields() {
    let theme = zed_default_dark();
    let cloned = theme.clone();
    assert_eq!(theme, cloned);
    assert!(Arc::ptr_eq(theme.syntax(), cloned.syntax()));
    assert_eq!(theme.id, cloned.id);
    assert_eq!(theme.name, cloned.name);
}

#[test]
fn theme_darken_with_zero_amount_returns_same_color() {
    let theme = zed_default_dark();
    let color = hsla(0.2, 0.4, 0.6, 0.8);
    assert_eq!(theme.darken(color, 0.0, 0.0), color);
}

#[test]
fn theme_darken_never_produces_negative_lightness() {
    let theme = zed_default_dark();
    assert_eq!(theme.darken(hsla(0.2, 0.4, 0.01, 0.8), 1.0, 2.0).l, 0.0);
}

#[test]
fn theme_darken_selects_amount_by_theme_appearance() {
    let mut theme = zed_default_dark();
    let color = hsla(0.4, 0.5, 0.8, 1.0);
    theme.appearance = Appearance::Light;
    let light = theme.darken(color, 0.1, 0.4);
    theme.appearance = Appearance::Dark;
    let dark = theme.darken(color, 0.1, 0.4);
    assert!((light.l - 0.7).abs() < 1e-6);
    assert!((dark.l - 0.4).abs() < 1e-6);
}

#[test]
fn palette_scales_have_expected_trend_light_backgrounds_dark_text() {
    let scales = default_color_scales();
    for scale in [
        &scales.gray,
        &scales.slate,
        &scales.sage,
        &scales.blue,
        &scales.red,
    ] {
        assert!(scale.light().step_1().l > scale.light().step_12().l);
        assert!(scale.dark().step_1().l < scale.dark().step_12().l);
    }
}

#[test]
fn palette_scales_step_twelve_is_most_extreme_step() {
    let scales = default_color_scales();
    for scale in [
        &scales.gray,
        &scales.mauve,
        &scales.olive,
        &scales.amber,
        &scales.teal,
        &scales.pink,
    ] {
        assert!(scale.light().step_12().l < scale.light().step_6().l);
        assert!(scale.dark().step_12().l > scale.dark().step_6().l);
    }
}

#[test]
fn palette_black_and_white_scales_are_identical_across_modes() {
    let scales = default_color_scales();
    for step in ColorScaleStep::ALL {
        assert_eq!(
            scales.black.light().step(step),
            scales.black.dark().step(step)
        );
        assert_eq!(
            scales.black.light().step(step),
            scales.black.light_alpha().step(step)
        );
        assert_eq!(
            scales.white.light().step(step),
            scales.white.dark().step(step)
        );
        assert_eq!(
            scales.white.light().step(step),
            scales.white.light_alpha().step(step)
        );
    }
}

#[test]
fn color_scale_from_iterator_preserves_order() {
    let scale: ColorScale = (0..12)
        .map(|index| hsla(index as f32 / 12.0, 0.5, 0.5, 1.0))
        .collect();
    for (index, step) in ColorScaleStep::ALL.into_iter().enumerate() {
        assert_eq!(scale.step(step), hsla(index as f32 / 12.0, 0.5, 0.5, 1.0));
    }
}

#[test]
fn color_scale_set_accessors_return_their_respective_scales() {
    let light: ColorScale = (1..=12)
        .map(|i| hsla(i as f32 / 12.0, 0.1, 0.2, 1.0))
        .collect();
    let light_alpha: ColorScale = (1..=12)
        .map(|i| hsla(i as f32 / 12.0, 0.2, 0.3, 0.5))
        .collect();
    let dark: ColorScale = (1..=12)
        .map(|i| hsla(i as f32 / 12.0, 0.3, 0.4, 1.0))
        .collect();
    let dark_alpha: ColorScale = (1..=12)
        .map(|i| hsla(i as f32 / 12.0, 0.4, 0.5, 0.5))
        .collect();
    let set = ColorScaleSet::new("Test", light, light_alpha, dark, dark_alpha);
    assert_eq!(set.name().as_ref(), "Test");
    assert_eq!(set.light().step_1(), hsla(1.0 / 12.0, 0.1, 0.2, 1.0));
    assert_eq!(set.light_alpha().step_1(), hsla(1.0 / 12.0, 0.2, 0.3, 0.5));
    assert_eq!(set.dark().step_1(), hsla(1.0 / 12.0, 0.3, 0.4, 1.0));
    assert_eq!(set.dark_alpha().step_1(), hsla(1.0 / 12.0, 0.4, 0.5, 0.5));
}

#[test]
fn color_scale_steps_hash_and_order_as_unique_values() {
    let values = ColorScaleStep::ALL
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(values.len(), 12);
    let mut sorted = ColorScaleStep::ALL.to_vec();
    sorted.sort();
    assert_eq!(sorted, ColorScaleStep::ALL.to_vec());
}

#[test]
fn color_scales_iteration_names_match_all_thirty_three_entries() {
    let names = default_color_scales()
        .into_iter()
        .map(|set| set.name().to_string())
        .collect::<Vec<_>>();
    let expected = [
        "Gray", "Mauve", "Slate", "Sage", "Olive", "Sand", "Gold", "Bronze", "Brown", "Yellow",
        "Amber", "Orange", "Tomato", "Red", "Ruby", "Crimson", "Pink", "Plum", "Purple", "Violet",
        "Iris", "Indigo", "Blue", "Cyan", "Teal", "Jade", "Green", "Grass", "Lime", "Mint", "Sky",
        "Black", "White",
    ];
    assert_eq!(names, expected);
}

#[test]
fn icon_theme_content_defaults_missing_optional_fields() {
    let content: IconThemeContent = serde_json::from_value(serde_json::json!({
        "name": "Minimal",
        "appearance": "dark"
    }))
    .unwrap();
    assert_eq!(content.name, "Minimal");
    assert_eq!(content.appearance, AppearanceContent::Dark);
    assert!(content.directory_icons.collapsed.is_none());
    assert!(content.directory_icons.expanded.is_none());
    assert!(content.named_directory_icons.is_empty());
    assert!(content.chevron_icons.collapsed.is_none());
    assert!(content.file_stems.is_empty());
    assert!(content.file_suffixes.is_empty());
    assert!(content.file_icons.is_empty());
}

#[test]
fn icon_theme_content_roundtrips_all_fields() {
    let content: IconThemeContent = serde_json::from_value(serde_json::json!({
        "name": "Full",
        "appearance": "light",
        "directory_icons": { "collapsed": "c.svg", "expanded": "e.svg" },
        "named_directory_icons": { "src": { "collapsed": "sc.svg", "expanded": "se.svg" } },
        "chevron_icons": { "collapsed": "cc.svg", "expanded": "ce.svg" },
        "file_stems": { "Dockerfile": "docker" },
        "file_suffixes": { "rs": "rust" },
        "file_icons": { "rust": { "path": "rust.svg" } }
    }))
    .unwrap();
    let encoded = serde_json::to_value(&content).unwrap();
    let decoded: IconThemeContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.name, "Full");
    assert_eq!(decoded.appearance, AppearanceContent::Light);
    assert_eq!(decoded.directory_icons.collapsed.as_deref(), Some("c.svg"));
    assert_eq!(
        decoded.named_directory_icons["src"].expanded.as_deref(),
        Some("se.svg")
    );
    assert_eq!(decoded.chevron_icons.collapsed.as_deref(), Some("cc.svg"));
    assert_eq!(decoded.file_stems["Dockerfile"], "docker");
    assert_eq!(decoded.file_suffixes["rs"], "rust");
    assert_eq!(decoded.file_icons["rust"].path.as_ref(), "rust.svg");
}

#[test]
fn icon_theme_family_content_deserializes_lenient_with_trailing_commas() {
    let content: IconThemeFamilyContent = serde_json_lenient::from_str(
        r#"{"name":"Family","author":"Author","themes":[{"name":"Dark","appearance":"dark",},],}"#,
    )
    .unwrap();
    assert_eq!(content.name, "Family");
    assert_eq!(content.author, "Author");
    assert_eq!(content.themes.len(), 1);
    assert_eq!(content.themes[0].name, "Dark");
}

#[test]
fn icon_theme_family_content_rejects_invalid_appearance() {
    assert!(
        serde_json::from_value::<IconThemeFamilyContent>(serde_json::json!({
            "name": "Family",
            "author": "Author",
            "themes": [{ "name": "Bad", "appearance": "blue" }]
        }))
        .is_err()
    );
}

#[test]
fn icon_theme_schema_describes_content_objects() {
    let schema = serde_json::to_value(schemars::schema_for!(IconThemeFamilyContent)).unwrap();
    assert!(schema["properties"]["name"].is_object());
    assert!(schema["properties"]["author"].is_object());
    assert!(schema["properties"]["themes"].is_object());
    let defs = &schema["$defs"];
    assert!(defs.get("IconThemeContent").is_some());
    assert!(defs.get("DirectoryIconsContent").is_some());
    assert!(defs.get("ChevronIconsContent").is_some());
    assert!(defs.get("IconDefinitionContent").is_some());
}

#[test]
fn icon_theme_content_schema_lists_required_fields() {
    let schema = serde_json::to_value(schemars::schema_for!(IconThemeContent)).unwrap();
    let required = schema["required"].as_array().unwrap();
    assert!(required.contains(&serde_json::json!("name")));
    assert!(required.contains(&serde_json::json!("appearance")));
    assert!(!required.contains(&serde_json::json!("file_stems")));
}

#[test]
fn icon_theme_directory_icons_default_is_empty() {
    let directory = DirectoryIconsContent::default();
    assert!(directory.collapsed.is_none());
    assert!(directory.expanded.is_none());
    let chevron = ChevronIconsContent::default();
    assert!(chevron.collapsed.is_none());
    assert!(chevron.expanded.is_none());
}

#[test]
fn schema_try_parse_color_accepts_gpui_hex_formats() {
    let color = try_parse_color("#102030").unwrap();
    rgba_close(color.to_rgb(), gpui::rgb(0x102030));
    let alpha = try_parse_color("#10203040").unwrap();
    assert!((alpha.a - 0x40 as f32 / 255.0).abs() < 0.01);
}

#[test]
fn schema_try_parse_color_rejects_invalid_values() {
    for invalid in ["", "#", "102030", "#12345", "#gg0000", "rgb(1,2,3)"] {
        assert!(try_parse_color(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn default_icon_theme_identity_and_shared_arc() {
    let first = default_icon_theme();
    let second = default_icon_theme();
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(first.id, "zed");
    assert_eq!(first.name.as_ref(), DEFAULT_ICON_THEME_NAME);
    assert_eq!(first.appearance, Appearance::Dark);
}

#[test]
fn default_icon_theme_stems_cover_docker_ruby_and_heroku() {
    let theme = default_icon_theme();
    for (stem, icon_key) in [
        ("Dockerfile", "docker"),
        ("Containerfile", "docker"),
        (".dockerignore", "docker"),
        ("Podfile", "ruby"),
        ("Procfile", "heroku"),
    ] {
        assert_eq!(
            theme.file_stems.get(stem).map(String::as_str),
            Some(icon_key),
            "stem {stem}"
        );
    }
}

#[test]
fn default_icon_theme_suffixes_cover_common_languages() {
    let theme = default_icon_theme();
    for (suffix, icon_key) in [
        ("rs", "rust"),
        ("ts", "typescript"),
        ("js", "javascript"),
        ("json", "json"),
        ("md", "markdown"),
        ("yml", "yaml"),
        ("py", "python"),
        ("go", "go"),
        ("html", "html"),
        ("css", "css"),
    ] {
        assert_eq!(
            theme.file_suffixes.get(suffix).map(String::as_str),
            Some(icon_key),
            "suffix {suffix}"
        );
    }
}

#[test]
fn default_icon_theme_stems_map_to_existing_icon_definitions() {
    let theme = default_icon_theme();
    for (stem, icon_key) in &theme.file_stems {
        assert!(
            theme.file_icons.contains_key(icon_key),
            "stem {stem} points to missing icon {icon_key}"
        );
    }
}

#[test]
fn default_icon_theme_icon_paths_are_non_empty() {
    let theme = default_icon_theme();
    for (key, definition) in &theme.file_icons {
        assert!(!definition.path.is_empty(), "icon {key} has empty path");
    }
}

#[test]
fn default_icon_theme_named_directories_include_github() {
    let theme = default_icon_theme();
    let github = theme
        .named_directory_icons
        .get(".github")
        .expect(".github directory icon");
    assert_eq!(
        github.collapsed.as_deref(),
        Some("images/file_icons/folder_github.svg")
    );
    assert_eq!(
        github.expanded.as_deref(),
        Some("images/file_icons/folder_github.svg")
    );
    assert_eq!(
        EXCLUDED_FOLDER_ICON,
        "images/file_icons/folder_excluded.svg"
    );
}

#[test]
fn default_icon_theme_chevrons_are_distinct_arrows() {
    let theme = default_icon_theme();
    assert_eq!(
        theme.chevron_icons.collapsed.as_deref(),
        Some("icons/file_icons/chevron_right.svg")
    );
    assert_eq!(
        theme.chevron_icons.expanded.as_deref(),
        Some("icons/file_icons/chevron_down.svg")
    );
    assert_ne!(theme.chevron_icons.collapsed, theme.chevron_icons.expanded);
}

#[test]
fn deserialize_icon_theme_rejects_missing_required_fields() {
    assert!(deserialize_icon_theme(br#"{"name":"Family"}"#).is_err());
    assert!(
        deserialize_icon_theme(br#"{"name":"Family","author":"A","themes":[{"name":"T"}]}"#)
            .is_err()
    );
}

#[test]
fn deserialize_icon_theme_accepts_full_icon_definitions() {
    let family = deserialize_icon_theme(
        br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"light","file_icons":{"rust":{"path":"icons/rust.svg"}}}]}"#,
    ).unwrap();
    assert_eq!(
        family.themes[0].file_icons["rust"].path.as_ref(),
        "icons/rust.svg"
    );
}
