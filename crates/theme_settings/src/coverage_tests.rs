use std::sync::Arc;

use gpui::{FontStyle, FontWeight, Hsla};
use settings::{
    self, AccentContent, CodeFade, FontFamilyName, FontSize, FontWeightContent, IconThemeName,
    IconThemeSelection as SettingsIconThemeSelection, MarkdownPreviewSettingsContent,
    PlayerColorContent, Settings as _, SettingsContent, ThemeAppearanceMode, ThemeName,
    ThemeSelection as SettingsThemeSelection,
};
use theme::{Appearance, PlayerColors};

use crate::{
    BufferLineHeight, DEFAULT_EMULATED_GLASS_TINT_PERCENT, DEFAULT_GLASS_BLUR_RADIUS,
    DEFAULT_GLASS_REFRACTION, DEFAULT_NATIVE_GLASS_TINT_PERCENT, GlassSettings,
    HighlightStyleContent, IconThemeSelection, ThemeContent, ThemeSelection, ThemeSettings,
    ThemeStyleContent, appearance_to_mode, buffer_line_height_from_settings, clamp_font_size,
    default_theme, merge_accent_colors, merge_player_colors, refine_theme, set_icon_theme,
    set_mode, set_theme, status_colors_refinement, syntax_overrides, theme_colors_refinement,
};

fn glass_from_json(json: &str) -> GlassSettings {
    let content: SettingsContent = settings::parse_json_with_comments(json).unwrap();
    GlassSettings::from_settings(&content)
}

fn default_content() -> SettingsContent {
    settings::parse_json_with_comments(&settings::default_settings())
        .expect("default settings parse")
}

fn theme_settings_from(content: &SettingsContent) -> ThemeSettings {
    ThemeSettings::from_settings(content)
}

macro_rules! tint_case {
    ($name:ident, $percent:expr) => {
        #[test]
        fn $name() {
            let glass = glass_from_json(&format!(r#"{{"glass": {{"tint": {}}}}}"#, $percent));
            let expected = ($percent as f32) / 100.;
            assert!((glass.native_tint - expected).abs() < 1e-6);
            assert!((glass.emulated_tint - expected).abs() < 1e-6);
            assert_eq!(glass.blur_radius, DEFAULT_GLASS_BLUR_RADIUS);
            assert_eq!(glass.refraction, DEFAULT_GLASS_REFRACTION);
            assert!(!glass.native);
        }
    };
}

tint_case!(tint_00, 0);
tint_case!(tint_01, 1);
tint_case!(tint_02, 2);
tint_case!(tint_03, 3);
tint_case!(tint_04, 4);
tint_case!(tint_05, 5);
tint_case!(tint_06, 6);
tint_case!(tint_07, 7);
tint_case!(tint_08, 8);
tint_case!(tint_09, 9);
tint_case!(tint_10, 10);
tint_case!(tint_11, 11);
tint_case!(tint_12, 12);
tint_case!(tint_13, 13);
tint_case!(tint_14, 14);
tint_case!(tint_15, 15);
tint_case!(tint_16, 16);
tint_case!(tint_17, 17);
tint_case!(tint_18, 18);
tint_case!(tint_19, 19);
tint_case!(tint_20, 20);
tint_case!(tint_21, 21);
tint_case!(tint_22, 22);
tint_case!(tint_23, 23);
tint_case!(tint_24, 24);
tint_case!(tint_25, 25);
tint_case!(tint_26, 26);
tint_case!(tint_27, 27);
tint_case!(tint_28, 28);
tint_case!(tint_29, 29);
tint_case!(tint_30, 30);
tint_case!(tint_31, 31);
tint_case!(tint_32, 32);
tint_case!(tint_33, 33);
tint_case!(tint_34, 34);
tint_case!(tint_35, 35);
tint_case!(tint_36, 36);
tint_case!(tint_37, 37);
tint_case!(tint_38, 38);
tint_case!(tint_39, 39);
tint_case!(tint_40, 40);
tint_case!(tint_41, 41);
tint_case!(tint_42, 42);
tint_case!(tint_43, 43);
tint_case!(tint_44, 44);
tint_case!(tint_45, 45);
tint_case!(tint_46, 46);
tint_case!(tint_47, 47);
tint_case!(tint_48, 48);
tint_case!(tint_49, 49);
tint_case!(tint_50, 50);
tint_case!(tint_51, 51);
tint_case!(tint_52, 52);
tint_case!(tint_53, 53);
tint_case!(tint_54, 54);
tint_case!(tint_55, 55);
tint_case!(tint_56, 56);
tint_case!(tint_57, 57);
tint_case!(tint_58, 58);
tint_case!(tint_59, 59);
tint_case!(tint_60, 60);
tint_case!(tint_61, 61);
tint_case!(tint_62, 62);
tint_case!(tint_63, 63);
tint_case!(tint_64, 64);
tint_case!(tint_65, 65);
tint_case!(tint_66, 66);
tint_case!(tint_67, 67);
tint_case!(tint_68, 68);
tint_case!(tint_69, 69);
tint_case!(tint_70, 70);
tint_case!(tint_71, 71);
tint_case!(tint_72, 72);
tint_case!(tint_73, 73);
tint_case!(tint_74, 74);
tint_case!(tint_75, 75);
tint_case!(tint_76, 76);
tint_case!(tint_77, 77);
tint_case!(tint_78, 78);
tint_case!(tint_79, 79);
tint_case!(tint_80, 80);
tint_case!(tint_81, 81);
tint_case!(tint_82, 82);
tint_case!(tint_83, 83);
tint_case!(tint_84, 84);
tint_case!(tint_85, 85);
tint_case!(tint_86, 86);
tint_case!(tint_87, 87);
tint_case!(tint_88, 88);
tint_case!(tint_89, 89);
tint_case!(tint_90, 90);
tint_case!(tint_91, 91);
tint_case!(tint_92, 92);
tint_case!(tint_93, 93);
tint_case!(tint_94, 94);
tint_case!(tint_95, 95);
tint_case!(tint_96, 96);
tint_case!(tint_97, 97);
tint_case!(tint_98, 98);
tint_case!(tint_99, 99);
tint_case!(tint_100, 100);

#[test]
fn default_tints_are_percent_constants() {
    let glass = GlassSettings::default();
    assert_eq!(DEFAULT_NATIVE_GLASS_TINT_PERCENT, 30);
    assert_eq!(DEFAULT_EMULATED_GLASS_TINT_PERCENT, 50);
    assert!((glass.native_tint - 0.3).abs() < 1e-6);
    assert!((glass.emulated_tint - 0.5).abs() < 1e-6);
    assert_eq!(glass.tint(true), glass.native_tint);
    assert_eq!(glass.tint(false), glass.emulated_tint);
    assert_eq!(glass.blur_radius, gpui::px(20.));
    assert_eq!(glass.refraction, gpui::px(0.));
    assert!(!glass.native);
}

macro_rules! tint_clamp_case {
    ($name:ident, $percent:expr) => {
        #[test]
        fn $name() {
            let glass = glass_from_json(&format!(r#"{{"glass": {{"tint": {}}}}}"#, $percent));
            assert_eq!(glass.native_tint, 1.);
            assert_eq!(glass.emulated_tint, 1.);
            assert_eq!(glass.blur_radius, DEFAULT_GLASS_BLUR_RADIUS);
            assert_eq!(glass.refraction, DEFAULT_GLASS_REFRACTION);
            assert!(!glass.native);
        }
    };
}

tint_clamp_case!(tint_101_clamps_to_full, 101);
tint_clamp_case!(tint_150_clamps_to_full, 150);
tint_clamp_case!(tint_255_clamps_to_full, 255);
tint_clamp_case!(tint_thousand_clamps_to_full, 1000);
tint_clamp_case!(tint_max_clamps_to_full, 4294967295u32);

macro_rules! blur_case {
    ($name:ident, $radius:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let glass = glass_from_json(&format!(r#"{{"glass": {{"blur_radius": {}}}}}"#, $radius));
            assert!((f32::from(glass.blur_radius) - $expected).abs() < 1e-4);
            assert!((glass.native_tint - 0.3).abs() < 1e-6);
            assert!((glass.emulated_tint - 0.5).abs() < 1e-6);
            assert_eq!(glass.refraction, DEFAULT_GLASS_REFRACTION);
            assert!(!glass.native);
        }
    };
}

blur_case!(blur_negative_hundred_clamps_to_zero, -100.0, 0.);
blur_case!(blur_negative_one_clamps_to_zero, -1.0, 0.);
blur_case!(blur_zero_stays_zero, 0.0, 0.);
blur_case!(blur_eight_is_positive, 8.0, 8.);
blur_case!(blur_twenty_matches_default, 20.0, 20.);
blur_case!(blur_fractional_value_is_kept, 12.5, 12.5);
blur_case!(blur_sixty_three_point_five_is_kept, 63.5, 63.5);
blur_case!(blur_sixty_four_is_maximum, 64.0, 64.);
blur_case!(blur_sixty_four_point_one_clamps, 64.1, 64.);
blur_case!(blur_thousand_clamps, 1000.0, 64.);

macro_rules! refraction_case {
    ($name:ident, $depth:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let glass = glass_from_json(&format!(r#"{{"glass": {{"refraction": {}}}}}"#, $depth));
            assert!((f32::from(glass.refraction) - $expected).abs() < 1e-4);
            assert_eq!(glass.blur_radius, DEFAULT_GLASS_BLUR_RADIUS);
            assert!((glass.native_tint - 0.3).abs() < 1e-6);
            assert!((glass.emulated_tint - 0.5).abs() < 1e-6);
            assert!(!glass.native);
        }
    };
}

refraction_case!(refraction_negative_hundred_clamps_to_zero, -100.0, 0.);
refraction_case!(refraction_negative_point_one_clamps_to_zero, -0.1, 0.);
refraction_case!(refraction_zero_stays_flat, 0.0, 0.);
refraction_case!(refraction_half_pixel_is_kept, 0.5, 0.5);
refraction_case!(refraction_twelve_is_kept, 12.0, 12.);
refraction_case!(refraction_fractional_is_kept, 17.25, 17.25);
refraction_case!(refraction_thirty_nine_point_nine_is_kept, 39.9, 39.9);
refraction_case!(refraction_forty_is_maximum, 40.0, 40.);
refraction_case!(refraction_forty_point_one_clamps, 40.1, 40.);
refraction_case!(refraction_five_hundred_clamps, 500.0, 40.);

macro_rules! native_case {
    ($name:ident, $json:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let glass = glass_from_json($json);
            assert_eq!(glass.native, $expected);
        }
    };
}

native_case!(native_true_is_kept, r#"{"glass": {"native": true}}"#, true);
native_case!(
    native_false_is_kept,
    r#"{"glass": {"native": false}}"#,
    false
);
native_case!(
    native_defaults_when_only_tint,
    r#"{"glass": {"tint": 80}}"#,
    false
);
native_case!(
    native_defaults_when_only_blur,
    r#"{"glass": {"blur_radius": 4}}"#,
    false
);
native_case!(
    native_defaults_when_only_refraction,
    r#"{"glass": {"refraction": 6}}"#,
    false
);
native_case!(native_defaults_when_empty_glass, r#"{"glass": {}}"#, false);
native_case!(native_defaults_when_no_glass, r#"{}"#, false);
native_case!(
    native_false_with_other_values,
    r#"{"glass": {"native": false, "tint": 100, "blur_radius": 64, "refraction": 40}}"#,
    false
);

#[test]
fn glass_full_customization_keeps_every_value() {
    let glass = glass_from_json(
        r#"{"glass": {"tint": 75, "blur_radius": 32, "refraction": 10, "native": false}}"#,
    );
    assert_eq!(
        glass,
        GlassSettings {
            native_tint: 0.75,
            emulated_tint: 0.75,
            blur_radius: gpui::px(32.),
            refraction: gpui::px(10.),
            native: false,
        }
    );
}

#[test]
fn glass_tint_at_zero_is_fully_clear() {
    let glass = glass_from_json(r#"{"glass": {"tint": 0, "native": false}}"#);
    assert_eq!(glass.tint(false), 0.);
    assert_eq!(glass.tint(true), 0.);
    assert!(!glass.native);
}

macro_rules! clamp_font_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(clamp_font_size(gpui::px($input)), gpui::px($expected));
        }
    };
}

clamp_font_case!(font_size_zero_clamps_to_minimum, 0., 6.);
clamp_font_case!(font_size_negative_clamps_to_minimum, -20., 6.);
clamp_font_case!(font_size_one_clamps_to_minimum, 1., 6.);
clamp_font_case!(font_size_five_point_five_clamps_to_minimum, 5.5, 6.);
clamp_font_case!(font_size_exact_minimum_is_kept, 6., 6.);
clamp_font_case!(font_size_seven_point_five_is_kept, 7.5, 7.5);
clamp_font_case!(font_size_thirteen_is_kept, 13., 13.);
clamp_font_case!(font_size_fifteen_is_kept, 15., 15.);
clamp_font_case!(font_size_twenty_four_is_kept, 24., 24.);
clamp_font_case!(font_size_ninety_nine_is_kept, 99., 99.);
clamp_font_case!(font_size_exact_maximum_is_kept, 100., 100.);
clamp_font_case!(font_size_hundred_point_one_clamps_to_maximum, 100.1, 100.);
clamp_font_case!(font_size_two_hundred_clamps_to_maximum, 200., 100.);
clamp_font_case!(font_size_large_clamps_to_maximum, 1000., 100.);

#[test]
fn appearance_to_mode_maps_both_appearances() {
    assert_eq!(
        appearance_to_mode(Appearance::Light),
        ThemeAppearanceMode::Light
    );
    assert_eq!(
        appearance_to_mode(Appearance::Dark),
        ThemeAppearanceMode::Dark
    );
}

#[test]
fn default_theme_names_match_appearance() {
    assert_eq!(
        default_theme(Appearance::Light),
        settings::DEFAULT_LIGHT_THEME
    );
    assert_eq!(
        default_theme(Appearance::Dark),
        settings::DEFAULT_DARK_THEME
    );
}

#[test]
fn buffer_line_height_conversion_maps_every_variant() {
    assert_eq!(
        buffer_line_height_from_settings(settings::BufferLineHeight::Comfortable),
        BufferLineHeight::Comfortable
    );
    assert_eq!(
        buffer_line_height_from_settings(settings::BufferLineHeight::Standard),
        BufferLineHeight::Standard
    );
    assert_eq!(
        buffer_line_height_from_settings(settings::BufferLineHeight::Custom(1.75)),
        BufferLineHeight::Custom(1.75)
    );
}

#[test]
fn buffer_line_height_values_match_the_setting() {
    assert_eq!(BufferLineHeight::Comfortable.value(), 1.618);
    assert_eq!(BufferLineHeight::Standard.value(), 1.3);
    assert_eq!(BufferLineHeight::Custom(2.25).value(), 2.25);
    assert_eq!(BufferLineHeight::default(), BufferLineHeight::Comfortable);
    let mut content = default_content();
    content.theme.buffer_line_height = Some(settings::BufferLineHeight::Comfortable);
    assert_eq!(
        theme_settings_from(&content).line_height(),
        BufferLineHeight::Comfortable.value()
    );
}

#[test]
fn static_theme_selection_returns_its_name_for_every_appearance() {
    let selection = ThemeSelection::Static(ThemeName(Arc::from("Ayu Dark")));
    assert_eq!(
        selection.name(Appearance::Light),
        ThemeName(Arc::from("Ayu Dark"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        ThemeName(Arc::from("Ayu Dark"))
    );
    assert_eq!(selection.mode(), None);
}

fn dynamic_selection(mode: ThemeAppearanceMode) -> ThemeSelection {
    ThemeSelection::Dynamic {
        mode,
        light: ThemeName(Arc::from("Light Theme")),
        dark: ThemeName(Arc::from("Dark Theme")),
    }
}

#[test]
fn dynamic_selection_mode_light_picks_light_theme_for_either_system_appearance() {
    let selection = dynamic_selection(ThemeAppearanceMode::Light);
    assert_eq!(
        selection.name(Appearance::Light),
        ThemeName(Arc::from("Light Theme"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        ThemeName(Arc::from("Light Theme"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::Light));
}

#[test]
fn dynamic_selection_mode_dark_picks_dark_theme_for_either_system_appearance() {
    let selection = dynamic_selection(ThemeAppearanceMode::Dark);
    assert_eq!(
        selection.name(Appearance::Light),
        ThemeName(Arc::from("Dark Theme"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        ThemeName(Arc::from("Dark Theme"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::Dark));
}

#[test]
fn dynamic_selection_mode_system_follows_system_appearance() {
    let selection = dynamic_selection(ThemeAppearanceMode::System);
    assert_eq!(
        selection.name(Appearance::Light),
        ThemeName(Arc::from("Light Theme"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        ThemeName(Arc::from("Dark Theme"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::System));
}

#[test]
fn static_icon_theme_selection_returns_its_name() {
    let selection = IconThemeSelection::Static(IconThemeName(Arc::from("Icons")));
    assert_eq!(
        selection.name(Appearance::Light),
        IconThemeName(Arc::from("Icons"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        IconThemeName(Arc::from("Icons"))
    );
    assert_eq!(selection.mode(), None);
}

fn dynamic_icon_selection(mode: ThemeAppearanceMode) -> IconThemeSelection {
    IconThemeSelection::Dynamic {
        mode,
        light: IconThemeName(Arc::from("Light Icons")),
        dark: IconThemeName(Arc::from("Dark Icons")),
    }
}

#[test]
fn dynamic_icon_selection_mode_light_picks_light_icons() {
    let selection = dynamic_icon_selection(ThemeAppearanceMode::Light);
    assert_eq!(
        selection.name(Appearance::Light),
        IconThemeName(Arc::from("Light Icons"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        IconThemeName(Arc::from("Light Icons"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::Light));
}

#[test]
fn dynamic_icon_selection_mode_dark_picks_dark_icons() {
    let selection = dynamic_icon_selection(ThemeAppearanceMode::Dark);
    assert_eq!(
        selection.name(Appearance::Light),
        IconThemeName(Arc::from("Dark Icons"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        IconThemeName(Arc::from("Dark Icons"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::Dark));
}

#[test]
fn dynamic_icon_selection_mode_system_follows_system_appearance() {
    let selection = dynamic_icon_selection(ThemeAppearanceMode::System);
    assert_eq!(
        selection.name(Appearance::Light),
        IconThemeName(Arc::from("Light Icons"))
    );
    assert_eq!(
        selection.name(Appearance::Dark),
        IconThemeName(Arc::from("Dark Icons"))
    );
    assert_eq!(selection.mode(), Some(ThemeAppearanceMode::System));
}

#[test]
fn settings_theme_selection_converts_to_runtime_selection() {
    let static_selection = settings::ThemeSelection::Static(ThemeName(Arc::from("Static")));
    assert_eq!(
        ThemeSelection::from(static_selection),
        ThemeSelection::Static(ThemeName(Arc::from("Static")))
    );
    let dynamic = settings::ThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("Light")),
        dark: ThemeName(Arc::from("Dark")),
    };
    assert_eq!(
        ThemeSelection::from(dynamic),
        ThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(Arc::from("Light")),
            dark: ThemeName(Arc::from("Dark")),
        }
    );
}

#[test]
fn settings_icon_theme_selection_converts_to_runtime_selection() {
    let static_selection = settings::IconThemeSelection::Static(IconThemeName(Arc::from("Static")));
    assert_eq!(
        IconThemeSelection::from(static_selection),
        IconThemeSelection::Static(IconThemeName(Arc::from("Static")))
    );
    let dynamic = settings::IconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: IconThemeName(Arc::from("Light")),
        dark: IconThemeName(Arc::from("Dark")),
    };
    assert_eq!(
        IconThemeSelection::from(dynamic),
        IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark")),
        }
    );
}

#[test]
fn set_theme_without_a_selection_creates_a_static_selection() {
    let mut content = SettingsContent::default();
    set_theme(&mut content, "Nord", Appearance::Dark, Appearance::Dark);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Static(ThemeName(Arc::from("Nord"))))
    );
}

#[test]
fn set_theme_updates_a_static_selection_in_place() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Static(ThemeName(Arc::from("Old"))));
    set_theme(&mut content, "New", Appearance::Light, Appearance::Dark);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Static(ThemeName(Arc::from("New"))))
    );
}

#[test]
fn set_theme_dynamic_light_updates_light_and_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Dark,
        light: ThemeName(Arc::from("Old Light")),
        dark: ThemeName(Arc::from("Old Dark")),
    });
    set_theme(
        &mut content,
        "New Light",
        Appearance::Light,
        Appearance::Light,
    );
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: ThemeName(Arc::from("New Light")),
            dark: ThemeName(Arc::from("Old Dark")),
        })
    );
}

#[test]
fn set_theme_dynamic_dark_updates_dark_and_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: ThemeName(Arc::from("Old Light")),
        dark: ThemeName(Arc::from("Old Dark")),
    });
    set_theme(&mut content, "New Dark", Appearance::Dark, Appearance::Dark);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: ThemeName(Arc::from("Old Light")),
            dark: ThemeName(Arc::from("New Dark")),
        })
    );
}

#[test]
fn set_theme_keeps_system_mode_when_theme_matches_system() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("Old Light")),
        dark: ThemeName(Arc::from("Old Dark")),
    });
    set_theme(
        &mut content,
        "System Light",
        Appearance::Light,
        Appearance::Light,
    );
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(Arc::from("System Light")),
            dark: ThemeName(Arc::from("Old Dark")),
        })
    );
}

#[test]
fn set_theme_switches_system_mode_when_theme_differs_from_system() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("Old Light")),
        dark: ThemeName(Arc::from("Old Dark")),
    });
    set_theme(
        &mut content,
        "Forced Dark",
        Appearance::Dark,
        Appearance::Light,
    );
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: ThemeName(Arc::from("Old Light")),
            dark: ThemeName(Arc::from("Forced Dark")),
        })
    );
}

#[test]
fn set_theme_keeps_system_mode_for_dark_system_theme() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("Old Light")),
        dark: ThemeName(Arc::from("Old Dark")),
    });
    set_theme(
        &mut content,
        "System Dark",
        Appearance::Dark,
        Appearance::Dark,
    );
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(Arc::from("Old Light")),
            dark: ThemeName(Arc::from("System Dark")),
        })
    );
}

#[test]
fn set_icon_theme_without_selection_creates_static_selection() {
    let mut content = SettingsContent::default();
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("Icons A")),
        Appearance::Dark,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Static(IconThemeName(
            Arc::from("Icons A")
        )))
    );
}

#[test]
fn set_icon_theme_updates_static_selection() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Static(IconThemeName(
        Arc::from("Old"),
    )));
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("New")),
        Appearance::Light,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Static(IconThemeName(
            Arc::from("New")
        )))
    );
}

#[test]
fn set_icon_theme_dynamic_mode_light_updates_light_only() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: IconThemeName(Arc::from("Old Light")),
        dark: IconThemeName(Arc::from("Old Dark")),
    });
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("New Light")),
        Appearance::Dark,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: IconThemeName(Arc::from("New Light")),
            dark: IconThemeName(Arc::from("Old Dark")),
        })
    );
}

#[test]
fn set_icon_theme_dynamic_mode_dark_updates_dark_only() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Dark,
        light: IconThemeName(Arc::from("Old Light")),
        dark: IconThemeName(Arc::from("Old Dark")),
    });
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("New Dark")),
        Appearance::Light,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: IconThemeName(Arc::from("Old Light")),
            dark: IconThemeName(Arc::from("New Dark")),
        })
    );
}

#[test]
fn set_icon_theme_dynamic_mode_system_follows_appearance() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: IconThemeName(Arc::from("Old Light")),
        dark: IconThemeName(Arc::from("Old Dark")),
    });
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("System Light")),
        Appearance::Light,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("System Light")),
            dark: IconThemeName(Arc::from("Old Dark")),
        })
    );
}

#[test]
fn set_icon_theme_dynamic_mode_system_updates_on_dark_appearance() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: IconThemeName(Arc::from("Old Light")),
        dark: IconThemeName(Arc::from("Old Dark")),
    });
    set_icon_theme(
        &mut content,
        IconThemeName(Arc::from("System Dark")),
        Appearance::Dark,
    );
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("Old Light")),
            dark: IconThemeName(Arc::from("System Dark")),
        })
    );
}

fn dynamic_theme(mode: ThemeAppearanceMode) -> SettingsThemeSelection {
    SettingsThemeSelection::Dynamic {
        mode,
        light: ThemeName(Arc::from("Light")),
        dark: ThemeName(Arc::from("Dark")),
    }
}

#[test]
fn set_mode_without_theme_creates_default_dynamic_selection() {
    let mut content = SettingsContent::default();
    set_mode(&mut content, ThemeAppearanceMode::Dark);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: ThemeName(Arc::from(settings::DEFAULT_LIGHT_THEME)),
            dark: ThemeName(Arc::from(settings::DEFAULT_DARK_THEME)),
        })
    );
}

#[test]
fn set_mode_converts_static_theme_to_dynamic_with_requested_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Static(ThemeName(Arc::from("Nord"))));
    set_mode(&mut content, ThemeAppearanceMode::Light);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: ThemeName(Arc::from(settings::DEFAULT_LIGHT_THEME)),
            dark: ThemeName(Arc::from(settings::DEFAULT_DARK_THEME)),
        })
    );
}

#[test]
fn set_mode_updates_dynamic_theme_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(dynamic_theme(ThemeAppearanceMode::Light));
    set_mode(&mut content, ThemeAppearanceMode::Dark);
    assert_eq!(
        content.theme.theme,
        Some(dynamic_theme(ThemeAppearanceMode::Dark))
    );
}

#[test]
fn set_mode_without_icon_theme_creates_default_static_icon_theme() {
    let mut content = SettingsContent::default();
    set_mode(&mut content, ThemeAppearanceMode::Light);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Static(IconThemeName(
            Arc::from(theme::DEFAULT_ICON_THEME_NAME)
        )))
    );
}

#[test]
fn set_mode_converts_static_icon_theme_to_dynamic_copying_both_sides() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Static(IconThemeName(
        Arc::from("Icons"),
    )));
    set_mode(&mut content, ThemeAppearanceMode::System);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("Icons")),
            dark: IconThemeName(Arc::from("Icons")),
        })
    );
}

#[test]
fn set_mode_updates_dynamic_icon_theme_mode() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: IconThemeName(Arc::from("Light")),
        dark: IconThemeName(Arc::from("Dark")),
    });
    set_mode(&mut content, ThemeAppearanceMode::System);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark")),
        })
    );
}

macro_rules! fade_setting_case {
    ($name:ident, $value:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut content = default_content();
            content.theme.unnecessary_code_fade = Some(CodeFade($value));
            let settings = theme_settings_from(&content);
            assert_eq!(settings.unnecessary_code_fade, $expected);
        }
    };
}

fade_setting_case!(fade_negative_clamps_to_zero, -1.0, 0.);
fade_setting_case!(fade_zero_is_kept, 0.0, 0.);
fade_setting_case!(fade_half_is_kept, 0.5, 0.5);
fade_setting_case!(fade_maximum_is_kept, 0.9, 0.9);
fade_setting_case!(fade_above_maximum_clamps, 1.0, 0.9);
fade_setting_case!(fade_two_clamps, 2.0, 0.9);

macro_rules! density_setting_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut content = default_content();
            content.theme.ui_density = Some($input);
            let settings = theme_settings_from(&content);
            assert_eq!(settings.ui_density, $expected);
        }
    };
}

density_setting_case!(
    density_compact_maps_to_compact,
    settings::UiDensity::Compact,
    theme::UiDensity::Compact
);
density_setting_case!(
    density_default_maps_to_default,
    settings::UiDensity::Default,
    theme::UiDensity::Default
);
density_setting_case!(
    density_comfortable_maps_to_comfortable,
    settings::UiDensity::Comfortable,
    theme::UiDensity::Comfortable
);

macro_rules! ui_font_size_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut content = default_content();
            content.theme.ui_font_size = Some(FontSize($input));
            let settings = theme_settings_from(&content);
            assert_eq!(settings.ui_font_size_settings(), gpui::px($expected));
        }
    };
}

ui_font_size_case!(ui_font_size_below_minimum_clamps, 2.0, 6.);
ui_font_size_case!(ui_font_size_minimum_is_kept, 6.0, 6.);
ui_font_size_case!(ui_font_size_thirteen_is_kept, 13.0, 13.);
ui_font_size_case!(ui_font_size_default_fifteen_is_kept, 15.0, 15.);
ui_font_size_case!(ui_font_size_maximum_is_kept, 100.0, 100.);
ui_font_size_case!(ui_font_size_above_maximum_clamps, 160.0, 100.);

macro_rules! buffer_font_size_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut content = default_content();
            content.theme.buffer_font_size = Some(FontSize($input));
            let settings = theme_settings_from(&content);
            assert_eq!(settings.buffer_font_size_settings(), gpui::px($expected));
        }
    };
}

buffer_font_size_case!(buffer_font_size_below_minimum_clamps, 1.0, 6.);
buffer_font_size_case!(buffer_font_size_minimum_is_kept, 6.0, 6.);
buffer_font_size_case!(buffer_font_size_thirteen_is_kept, 13.0, 13.);
buffer_font_size_case!(buffer_font_size_maximum_is_kept, 100.0, 100.);
buffer_font_size_case!(buffer_font_size_above_maximum_clamps, 140.0, 100.);

#[test]
fn buffer_line_height_setting_is_converted_into_theme_settings() {
    let mut content = default_content();
    content.theme.buffer_line_height = Some(settings::BufferLineHeight::Standard);
    let settings = theme_settings_from(&content);
    assert_eq!(settings.buffer_line_height, BufferLineHeight::Standard);

    content.theme.buffer_line_height = Some(settings::BufferLineHeight::Custom(1.75));
    let settings = theme_settings_from(&content);
    assert_eq!(settings.buffer_line_height, BufferLineHeight::Custom(1.75));
    assert_eq!(settings.line_height(), 1.75);
}

#[test]
fn custom_line_height_below_one_is_raised_to_one() {
    let mut content = default_content();
    content.theme.buffer_line_height = Some(settings::BufferLineHeight::Custom(0.5));
    let settings = theme_settings_from(&content);
    assert_eq!(settings.line_height(), 1.0);
}

#[test]
fn theme_and_icon_theme_selections_are_loaded_from_settings() {
    let mut content = default_content();
    content.theme.theme = Some(SettingsThemeSelection::Static(ThemeName(Arc::from("Nord"))));
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Static(IconThemeName(
        Arc::from("Icons"),
    )));
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.theme,
        ThemeSelection::Static(ThemeName(Arc::from("Nord")))
    );
    assert_eq!(
        settings.icon_theme,
        IconThemeSelection::Static(IconThemeName(Arc::from("Icons")))
    );
}

#[test]
fn dynamic_selections_are_loaded_from_settings() {
    let mut content = default_content();
    content.theme.theme = Some(SettingsThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("L")),
        dark: ThemeName(Arc::from("D")),
    });
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Dark,
        light: IconThemeName(Arc::from("IL")),
        dark: IconThemeName(Arc::from("ID")),
    });
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.theme,
        ThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(Arc::from("L")),
            dark: ThemeName(Arc::from("D")),
        }
    );
    assert_eq!(
        settings.icon_theme,
        IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: IconThemeName(Arc::from("IL")),
            dark: IconThemeName(Arc::from("ID")),
        }
    );
}

#[test]
fn markdown_preview_font_families_fall_back_to_ui_and_buffer_fonts() {
    let mut content = default_content();
    content.theme.ui_font_family = Some(FontFamilyName(Arc::from("UI Fallback")));
    content.theme.buffer_font_family = Some(FontFamilyName(Arc::from("Buffer Fallback")));
    content.markdown_preview = Some(MarkdownPreviewSettingsContent::default());
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.markdown_preview_font_family().as_ref(),
        "UI Fallback"
    );
    assert_eq!(
        settings.markdown_preview_code_font_family().as_ref(),
        "Buffer Fallback"
    );
}

#[test]
fn markdown_preview_font_families_use_explicit_values_when_set() {
    let mut content = default_content();
    content.theme.ui_font_family = Some(FontFamilyName(Arc::from("UI")));
    content.theme.buffer_font_family = Some(FontFamilyName(Arc::from("Buffer")));
    content.markdown_preview = Some(MarkdownPreviewSettingsContent {
        font_family: Some(FontFamilyName(Arc::from("Prose"))),
        code_font_family: Some(FontFamilyName(Arc::from("Code"))),
        ..Default::default()
    });
    let settings = theme_settings_from(&content);
    assert_eq!(settings.markdown_preview_font_family().as_ref(), "Prose");
    assert_eq!(
        settings.markdown_preview_code_font_family().as_ref(),
        "Code"
    );
}

#[test]
fn markdown_preview_heading_weight_defaults_to_semibold() {
    let mut content = default_content();
    content.markdown_preview = Some(MarkdownPreviewSettingsContent::default());
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.markdown_preview_heading_font_weight(),
        FontWeight::SEMIBOLD
    );
}

#[test]
fn markdown_preview_heading_weight_uses_configured_weight() {
    let mut content = default_content();
    content.markdown_preview = Some(MarkdownPreviewSettingsContent {
        heading_font_weight: Some(FontWeightContent(650.0)),
        ..Default::default()
    });
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.markdown_preview_heading_font_weight(),
        FontWeight(650.0)
    );
}

#[test]
fn markdown_preview_font_size_uses_explicit_setting() {
    let mut content = default_content();
    content.markdown_preview = Some(MarkdownPreviewSettingsContent {
        font_size: Some(FontSize(18.0)),
        ..Default::default()
    });
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.markdown_preview_font_size_settings(),
        Some(gpui::px(18.0))
    );
}

#[test]
fn markdown_preview_font_size_setting_is_exposed() {
    let mut content = default_content();
    content.markdown_preview = Some(MarkdownPreviewSettingsContent {
        font_size: Some(FontSize(21.0)),
        ..Default::default()
    });
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.markdown_preview_font_size_settings(),
        Some(gpui::px(21.0))
    );
    assert!(settings.markdown_preview_font_size_settings().is_some());
}

#[test]
fn git_commit_buffer_font_size_uses_explicit_value_when_set() {
    let mut content = default_content();
    content.theme.git_commit_buffer_font_size = Some(FontSize(16.0));
    let settings = theme_settings_from(&content);
    assert_eq!(
        settings.git_commit_buffer_font_size_settings(),
        Some(gpui::px(16.0))
    );
}

#[test]
fn ui_font_and_buffer_font_weights_and_families_are_loaded() {
    let mut content = default_content();
    content.theme.ui_font_family = Some(FontFamilyName(Arc::from("Inter")));
    content.theme.ui_font_weight = Some(FontWeightContent(450.0));
    content.theme.buffer_font_family = Some(FontFamilyName(Arc::from("JetBrains Mono")));
    content.theme.buffer_font_weight = Some(FontWeightContent(550.0));
    let settings = theme_settings_from(&content);
    assert_eq!(settings.ui_font.family.as_ref(), "Inter");
    assert_eq!(settings.ui_font.weight, FontWeight(450.0));
    assert_eq!(settings.buffer_font.family.as_ref(), "JetBrains Mono");
    assert_eq!(settings.buffer_font.weight, FontWeight(550.0));
}

#[test]
fn font_fallbacks_are_loaded_into_font_settings() {
    let mut content = default_content();
    content.theme.ui_font_fallbacks = Some(vec![
        FontFamilyName(Arc::from("Noto Sans")),
        FontFamilyName(Arc::from("DejaVu Sans")),
    ]);
    content.theme.buffer_font_fallbacks = Some(vec![FontFamilyName(Arc::from("Fira Code"))]);
    let settings = theme_settings_from(&content);
    let ui_fallbacks = settings.ui_font.fallbacks.as_ref().unwrap();
    assert_eq!(ui_fallbacks.0.len(), 2);
    let buffer_fallbacks = settings.buffer_font.fallbacks.as_ref().unwrap();
    assert_eq!(buffer_fallbacks.0.len(), 1);
}

#[test]
fn theme_and_experimental_overrides_are_loaded_from_settings() {
    let mut content = default_content();
    let mut style = ThemeStyleContent::default();
    style.colors.text = Some("#112233".into());
    content.theme.experimental_theme_overrides = Some(style.clone());
    content.theme.theme_overrides.clear();
    content
        .theme
        .theme_overrides
        .insert("Nord".to_string(), style);
    let settings = theme_settings_from(&content);
    assert!(settings.experimental_theme_overrides.is_some());
    assert_eq!(settings.theme_overrides.len(), 1);
    assert!(settings.theme_overrides.contains_key("Nord"));
}

#[test]
fn merge_player_colors_does_nothing_for_empty_overrides() {
    let mut players = PlayerColors::dark();
    let before = players.clone();
    merge_player_colors(&mut players, &[]);
    assert_eq!(players, before);
}

#[test]
fn merge_player_colors_updates_existing_player_fields() {
    let mut players = PlayerColors::dark();
    let cursor = theme::try_parse_color("#112233").unwrap();
    let background = theme::try_parse_color("#445566").unwrap();
    let selection = theme::try_parse_color("#778899").unwrap();
    let overrides = vec![PlayerColorContent {
        cursor: Some("#112233".into()),
        background: Some("#445566".into()),
        selection: Some("#778899".into()),
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, cursor);
    assert_eq!(players.0[0].background, background);
    assert_eq!(players.0[0].selection, selection);
    assert_eq!(players.0[1], PlayerColors::dark().0[1]);
}

#[test]
fn merge_player_colors_keeps_unspecified_fields() {
    let mut players = PlayerColors::dark();
    let original = players.0[0];
    let cursor = theme::try_parse_color("#102030").unwrap();
    let overrides = vec![PlayerColorContent {
        cursor: Some("#102030".into()),
        background: None,
        selection: None,
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, cursor);
    assert_eq!(players.0[0].background, original.background);
    assert_eq!(players.0[0].selection, original.selection);
}

#[test]
fn merge_player_colors_ignores_invalid_colors() {
    let mut players = PlayerColors::dark();
    let original = players.0[0];
    let overrides = vec![PlayerColorContent {
        cursor: Some("not-a-color".into()),
        background: Some("#ffffff".into()),
        selection: Some("bad".into()),
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, original.cursor);
    assert_eq!(
        players.0[0].background,
        theme::try_parse_color("#ffffff").unwrap()
    );
    assert_eq!(players.0[0].selection, original.selection);
}

#[test]
fn merge_player_colors_appends_players_beyond_defaults() {
    let mut players = PlayerColors::dark();
    let default_len = players.0.len();
    let mut overrides: Vec<PlayerColorContent> = (0..default_len)
        .map(|_| PlayerColorContent {
            cursor: None,
            background: None,
            selection: None,
        })
        .collect();
    overrides.push(PlayerColorContent {
        cursor: Some("#abcdef".into()),
        background: Some("#123456".into()),
        selection: None,
    });
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0.len(), default_len + 1);
    let added = players.0[default_len];
    assert_eq!(added.cursor, theme::try_parse_color("#abcdef").unwrap());
    assert_eq!(added.background, theme::try_parse_color("#123456").unwrap());
    assert_eq!(added.selection, Hsla::default());
}

#[test]
fn merge_player_colors_appends_defaults_for_invalid_new_player() {
    let mut players = PlayerColors::dark();
    let default_len = players.0.len();
    let mut overrides: Vec<PlayerColorContent> = (0..default_len)
        .map(|_| PlayerColorContent {
            cursor: None,
            background: None,
            selection: None,
        })
        .collect();
    overrides.push(PlayerColorContent {
        cursor: Some("invalid".into()),
        background: Some("invalid".into()),
        selection: Some("invalid".into()),
    });
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0.len(), default_len + 1);
    assert_eq!(players.0[default_len], theme::PlayerColor::default());
}

#[test]
fn merge_accent_colors_does_nothing_for_empty_overrides() {
    let mut accents = theme::AccentColors::dark();
    let before = accents.clone();
    merge_accent_colors(&mut accents, &[]);
    assert_eq!(accents, before);
}

#[test]
fn merge_accent_colors_replaces_with_valid_colors() {
    let mut accents = theme::AccentColors::dark();
    let overrides = vec![
        AccentContent(Some("#ff0000".into())),
        AccentContent(Some("#00ff00".into())),
    ];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 2);
    assert_eq!(accents.0[0], theme::try_parse_color("#ff0000").unwrap());
    assert_eq!(accents.0[1], theme::try_parse_color("#00ff00").unwrap());
}

#[test]
fn merge_accent_colors_filters_invalid_and_missing_colors() {
    let mut accents = theme::AccentColors::dark();
    let overrides = vec![
        AccentContent(Some("#ff0000".into())),
        AccentContent(None),
        AccentContent(Some("bad".into())),
        AccentContent(Some("#0000ff".into())),
    ];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 2);
    assert_eq!(accents.0[0], theme::try_parse_color("#ff0000").unwrap());
    assert_eq!(accents.0[1], theme::try_parse_color("#0000ff").unwrap());
}

#[test]
fn merge_accent_colors_all_invalid_leaves_colors_unchanged() {
    let mut accents = theme::AccentColors::dark();
    let before = accents.clone();
    let overrides = vec![AccentContent(None), AccentContent(Some("invalid".into()))];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents, before);
}

#[test]
fn merge_accent_colors_can_grow_past_default_count() {
    let mut accents = theme::AccentColors::dark();
    let overrides: Vec<AccentContent> = (0..20)
        .map(|index| {
            let color = format!("#{:02x}1122", index * 10);
            AccentContent(Some(color.into()))
        })
        .collect();
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 20);
    assert_eq!(accents.0[19], theme::try_parse_color("#be1122").unwrap());
}

#[test]
fn apply_theme_overrides_applies_experimental_overrides() {
    let mut content = default_content();
    let mut style = ThemeStyleContent::default();
    style.colors.background = Some("#123456".into());
    content.theme.experimental_theme_overrides = Some(style);
    let settings = theme_settings_from(&content);
    let base = refine_theme(&ThemeContent {
        name: "Base".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    let overridden = settings.apply_theme_overrides(Arc::new(base.clone()));
    assert_eq!(
        overridden.styles.colors.background,
        theme::try_parse_color("#123456").unwrap()
    );
    assert_eq!(
        base.styles.colors.background,
        theme::ThemeColors::dark().background
    );
}

#[test]
fn apply_theme_overrides_applies_theme_specific_overrides_only_to_matching_name() {
    let content = default_content();
    let mut style = ThemeStyleContent::default();
    style.colors.text = Some("#abcdef".into());
    let settings = {
        let mut settings = theme_settings_from(&content);
        settings.theme_overrides.insert("Target".to_string(), style);
        settings
    };
    let target = refine_theme(&ThemeContent {
        name: "Target".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    let other = refine_theme(&ThemeContent {
        name: "Other".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    let overridden_target = settings.apply_theme_overrides(Arc::new(target));
    let overridden_other = settings.apply_theme_overrides(Arc::new(other.clone()));
    assert_eq!(
        overridden_target.styles.colors.text,
        theme::try_parse_color("#abcdef").unwrap()
    );
    assert_eq!(
        overridden_other.styles.colors.text,
        other.styles.colors.text
    );
}

#[test]
fn refine_theme_uses_light_defaults_for_light_content() {
    let theme = refine_theme(&ThemeContent {
        name: "Light".into(),
        appearance: theme::AppearanceContent::Light,
        style: ThemeStyleContent::default(),
    });
    assert_eq!(theme.appearance, Appearance::Light);
    assert_eq!(
        theme.styles.colors.background,
        theme::ThemeColors::light().background
    );
    assert_eq!(theme.styles.colors.text, theme::ThemeColors::light().text);
}

#[test]
fn refine_theme_uses_dark_defaults_for_dark_content() {
    let theme = refine_theme(&ThemeContent {
        name: "Dark".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    assert_eq!(theme.appearance, Appearance::Dark);
    assert_eq!(
        theme.styles.colors.background,
        theme::ThemeColors::dark().background
    );
    assert_eq!(theme.styles.colors.text, theme::ThemeColors::dark().text);
}

#[test]
fn refine_theme_applies_explicit_colors_and_status_colors() {
    let mut style = ThemeStyleContent::default();
    style.colors.text = Some("#112233".into());
    style.colors.background = Some("#445566".into());
    style.status.error = Some("#aa0000".into());
    let theme = refine_theme(&ThemeContent {
        name: "Custom".into(),
        appearance: theme::AppearanceContent::Dark,
        style,
    });
    assert_eq!(
        theme.styles.colors.text,
        theme::try_parse_color("#112233").unwrap()
    );
    assert_eq!(
        theme.styles.colors.background,
        theme::try_parse_color("#445566").unwrap()
    );
    assert_eq!(
        theme.styles.status.error,
        theme::try_parse_color("#aa0000").unwrap()
    );
}

#[test]
fn refine_theme_applies_syntax_overrides_into_syntax_theme() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "keyword".into(),
        HighlightStyleContent {
            color: Some("#ff00ff".into()),
            ..Default::default()
        },
    );
    let theme = refine_theme(&ThemeContent {
        name: "Syntax".into(),
        appearance: theme::AppearanceContent::Dark,
        style,
    });
    let highlight = theme.syntax().style_for_name("keyword").unwrap();
    assert_eq!(
        highlight.color,
        Some(theme::try_parse_color("#ff00ff").unwrap())
    );
}

#[test]
fn refine_theme_applies_player_and_accent_colors() {
    let mut style = ThemeStyleContent::default();
    style.players = vec![PlayerColorContent {
        cursor: Some("#123456".into()),
        background: Some("#234567".into()),
        selection: Some("#345678".into()),
    }];
    style.accents = vec![
        AccentContent(Some("#ff0000".into())),
        AccentContent(Some("#00ff00".into())),
    ];
    let theme = refine_theme(&ThemeContent {
        name: "Colors".into(),
        appearance: theme::AppearanceContent::Light,
        style,
    });
    assert_eq!(
        theme.styles.player.0[0].cursor,
        theme::try_parse_color("#123456").unwrap()
    );
    assert_eq!(
        theme.styles.player.0[0].background,
        theme::try_parse_color("#234567").unwrap()
    );
    assert_eq!(
        theme.styles.player.0[0].selection,
        theme::try_parse_color("#345678").unwrap()
    );
    assert_eq!(theme.styles.accents.0.len(), 2);
    assert_eq!(
        theme.styles.accents.0[1],
        theme::try_parse_color("#00ff00").unwrap()
    );
}

#[test]
fn refine_theme_keeps_default_player_and_accents_without_overrides() {
    let theme = refine_theme(&ThemeContent {
        name: "Default".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    assert_eq!(theme.styles.player, PlayerColors::dark());
    assert_eq!(theme.styles.accents, theme::AccentColors::dark());
}

#[test]
fn refine_theme_sets_window_background_appearance_from_content() {
    let mut style = ThemeStyleContent::default();
    style.window_background_appearance = Some(settings::WindowBackgroundContent::Transparent);
    let theme = refine_theme(&ThemeContent {
        name: "Transparent".into(),
        appearance: theme::AppearanceContent::Dark,
        style,
    });
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Transparent
    );
}

#[test]
fn refine_theme_defaults_window_background_to_opaque() {
    let theme = refine_theme(&ThemeContent {
        name: "Default".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Opaque
    );
}

macro_rules! status_field_case {
    ($name:ident, $field:ident, $color:expr) => {
        #[test]
        fn $name() {
            let mut content = settings::StatusColorsContent::default();
            content.$field = Some($color.into());
            let refinement = status_colors_refinement(&content);
            assert_eq!(
                refinement.$field,
                Some(theme::try_parse_color($color).unwrap())
            );
        }
    };
}

status_field_case!(status_conflict_parses, conflict, "#aa1111");
status_field_case!(
    status_conflict_background_parses,
    conflict_background,
    "#aa2222"
);
status_field_case!(status_conflict_border_parses, conflict_border, "#aa3333");
status_field_case!(status_created_parses, created, "#11aa11");
status_field_case!(
    status_created_background_parses,
    created_background,
    "#22aa22"
);
status_field_case!(status_created_border_parses, created_border, "#33aa33");
status_field_case!(status_deleted_parses, deleted, "#aa4444");
status_field_case!(
    status_deleted_background_parses,
    deleted_background,
    "#aa5555"
);
status_field_case!(status_deleted_border_parses, deleted_border, "#aa6666");
status_field_case!(status_error_parses, error, "#bb0000");
status_field_case!(status_error_background_parses, error_background, "#bb1111");
status_field_case!(status_error_border_parses, error_border, "#bb2222");
status_field_case!(status_hidden_parses, hidden, "#444444");
status_field_case!(
    status_hidden_background_parses,
    hidden_background,
    "#555555"
);
status_field_case!(status_hidden_border_parses, hidden_border, "#666666");
status_field_case!(status_hint_parses, hint, "#0011cc");
status_field_case!(status_hint_background_parses, hint_background, "#1122cc");
status_field_case!(status_hint_border_parses, hint_border, "#2233cc");
status_field_case!(status_ignored_parses, ignored, "#777777");
status_field_case!(
    status_ignored_background_parses,
    ignored_background,
    "#888888"
);
status_field_case!(status_ignored_border_parses, ignored_border, "#999999");
status_field_case!(status_info_parses, info, "#0044dd");
status_field_case!(status_info_background_parses, info_background, "#1155dd");
status_field_case!(status_info_border_parses, info_border, "#2266dd");
status_field_case!(status_modified_parses, modified, "#ccaa00");
status_field_case!(
    status_modified_background_parses,
    modified_background,
    "#ddbb11"
);
status_field_case!(status_modified_border_parses, modified_border, "#eebb22");
status_field_case!(status_predictive_parses, predictive, "#505050");
status_field_case!(
    status_predictive_background_parses,
    predictive_background,
    "#515151"
);
status_field_case!(
    status_predictive_border_parses,
    predictive_border,
    "#525252"
);
status_field_case!(status_renamed_parses, renamed, "#0033ee");
status_field_case!(
    status_renamed_background_parses,
    renamed_background,
    "#1144ee"
);
status_field_case!(status_renamed_border_parses, renamed_border, "#2255ee");
status_field_case!(status_success_parses, success, "#00aa44");
status_field_case!(
    status_success_background_parses,
    success_background,
    "#11bb55"
);
status_field_case!(status_success_border_parses, success_border, "#22cc66");
status_field_case!(status_unreachable_parses, unreachable, "#606060");
status_field_case!(
    status_unreachable_background_parses,
    unreachable_background,
    "#616161"
);
status_field_case!(
    status_unreachable_border_parses,
    unreachable_border,
    "#626262"
);
status_field_case!(status_warning_parses, warning, "#ddaa00");
status_field_case!(
    status_warning_background_parses,
    warning_background,
    "#eebb11"
);
status_field_case!(status_warning_border_parses, warning_border, "#ffcc22");

#[test]
fn status_colors_refinement_ignores_invalid_colors() {
    let content = settings::StatusColorsContent {
        conflict: Some("invalid".into()),
        created: Some("#xyz".into()),
        error: Some(String::new().into()),
        warning: Some("#12345".into()),
        ..Default::default()
    };
    let refinement = status_colors_refinement(&content);
    assert_eq!(refinement.conflict, None);
    assert_eq!(refinement.created, None);
    assert_eq!(refinement.error, None);
    assert_eq!(refinement.warning, None);
}

fn empty_status_refinement() -> theme::StatusColorsRefinement {
    status_colors_refinement(&settings::StatusColorsContent::default())
}

macro_rules! theme_color_field_case {
    ($name:ident, $field:ident) => {
        #[test]
        fn $name() {
            let color = "#336699";
            let mut content = settings::ThemeColorsContent::default();
            content.$field = Some(color.into());
            let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
            assert_eq!(
                refinement.$field,
                Some(theme::try_parse_color(color).unwrap())
            );
        }
    };
}

theme_color_field_case!(theme_color_border_parses, border);
theme_color_field_case!(theme_color_border_variant_parses, border_variant);
theme_color_field_case!(theme_color_border_focused_parses, border_focused);
theme_color_field_case!(
    theme_color_elevated_surface_parses,
    elevated_surface_background
);
theme_color_field_case!(theme_color_surface_background_parses, surface_background);
theme_color_field_case!(theme_color_background_parses, background);
theme_color_field_case!(theme_color_element_background_parses, element_background);
theme_color_field_case!(theme_color_element_hover_parses, element_hover);
theme_color_field_case!(theme_color_element_selected_parses, element_selected);
theme_color_field_case!(theme_color_element_disabled_parses, element_disabled);
theme_color_field_case!(theme_color_text_parses, text);
theme_color_field_case!(theme_color_text_muted_parses, text_muted);
theme_color_field_case!(theme_color_text_accent_parses, text_accent);
theme_color_field_case!(theme_color_icon_parses, icon);
theme_color_field_case!(theme_color_icon_accent_parses, icon_accent);
theme_color_field_case!(theme_color_status_bar_parses, status_bar_background);
theme_color_field_case!(theme_color_title_bar_parses, title_bar_background);
theme_color_field_case!(theme_color_toolbar_parses, toolbar_background);
theme_color_field_case!(theme_color_tab_bar_parses, tab_bar_background);
theme_color_field_case!(theme_color_panel_background_parses, panel_background);
theme_color_field_case!(
    theme_color_scrollbar_track_parses,
    scrollbar_track_background
);
theme_color_field_case!(theme_color_editor_foreground_parses, editor_foreground);
theme_color_field_case!(theme_color_code_lens_parses, editor_code_lens_foreground);
theme_color_field_case!(theme_color_editor_background_parses, editor_background);
theme_color_field_case!(theme_color_editor_line_number_parses, editor_line_number);
theme_color_field_case!(
    theme_color_diff_hunk_added_parses,
    editor_diff_hunk_added_background
);
theme_color_field_case!(theme_color_terminal_foreground_parses, terminal_foreground);
theme_color_field_case!(
    theme_color_version_control_added_parses,
    version_control_added
);
theme_color_field_case!(theme_color_link_text_hover_parses, link_text_hover);

#[test]
fn theme_colors_refinement_ignores_invalid_colors() {
    let content = settings::ThemeColorsContent {
        border: Some("bad".into()),
        background: Some("#12".into()),
        text: Some("rgb(0,0,0)".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), true);
    assert_eq!(refinement.border, None);
    assert_eq!(refinement.background, None);
    assert_eq!(refinement.text, None);
}

#[test]
fn deprecated_scrollbar_thumb_background_is_used_when_new_key_is_missing() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        deprecated_scrollbar_thumb_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_background,
        Some(theme::try_parse_color("#112233").unwrap())
    );
}

#[test]
fn new_scrollbar_thumb_background_wins_over_deprecated_key() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        deprecated_scrollbar_thumb_background: Some("#112233".into()),
        scrollbar_thumb_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_background,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn active_scrollbar_thumb_falls_back_to_thumb_background() {
    let content = settings::ThemeColorsContent {
        scrollbar_thumb_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_active_background,
        Some(theme::try_parse_color("#112233").unwrap())
    );
}

#[test]
fn active_scrollbar_thumb_explicit_color_wins() {
    let content = settings::ThemeColorsContent {
        scrollbar_thumb_background: Some("#112233".into()),
        scrollbar_thumb_active_background: Some("#aabbcc".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_active_background,
        Some(theme::try_parse_color("#aabbcc").unwrap())
    );
}

#[test]
fn active_search_match_falls_back_to_search_match_background() {
    let content = settings::ThemeColorsContent {
        search_match_background: Some("#224466".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.search_active_match_background,
        Some(theme::try_parse_color("#224466").unwrap())
    );
}

#[test]
fn pane_group_border_falls_back_to_border() {
    let content = settings::ThemeColorsContent {
        border: Some("#334455".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.pane_group_border,
        Some(theme::try_parse_color("#334455").unwrap())
    );
}

#[test]
fn document_highlight_bracket_falls_back_to_read_background() {
    let content = settings::ThemeColorsContent {
        editor_document_highlight_read_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.editor_document_highlight_bracket_background,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn elevated_surface_background_becomes_opaque_keeping_color() {
    let content = settings::ThemeColorsContent {
        elevated_surface_background: Some("#22272f99".into()),
        ..Default::default()
    };
    let parsed = theme::try_parse_color("#22272f99").unwrap();
    assert!(parsed.a < 1.0);
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.elevated_surface_background,
        Some(Hsla { a: 1.0, ..parsed })
    );
}

#[test]
fn panel_overlay_background_falls_back_to_opaque_panel_background() {
    let content = settings::ThemeColorsContent {
        panel_background: Some("#11223380".into()),
        ..Default::default()
    };
    let parsed = theme::try_parse_color("#11223380").unwrap();
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.panel_overlay_background,
        Some(Hsla { a: 1.0, ..parsed })
    );
}

#[test]
fn panel_overlay_hover_blends_panel_background_and_element_hover() {
    let content = settings::ThemeColorsContent {
        panel_background: Some("#112233".into()),
        element_hover: Some("#ffffff40".into()),
        ..Default::default()
    };
    let panel = theme::try_parse_color("#112233").unwrap();
    let hover = theme::try_parse_color("#ffffff40").unwrap();
    let expected = Hsla {
        a: 1.0,
        ..panel.blend(hover)
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(refinement.panel_overlay_hover, Some(expected));
}

#[test]
fn version_control_added_and_deleted_fall_back_to_status_colors() {
    let mut status = settings::StatusColorsContent::default();
    status.created = Some("#00aa00".into());
    status.deleted = Some("#aa0000".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_added,
        Some(theme::try_parse_color("#00aa00").unwrap())
    );
    assert_eq!(
        refinement.version_control_deleted,
        Some(theme::try_parse_color("#aa0000").unwrap())
    );
}

#[test]
fn version_control_modified_and_renamed_fall_back_to_modified_status() {
    let mut status = settings::StatusColorsContent::default();
    status.modified = Some("#ccaa00".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_modified,
        Some(theme::try_parse_color("#ccaa00").unwrap())
    );
    assert_eq!(
        refinement.version_control_renamed,
        Some(theme::try_parse_color("#ccaa00").unwrap())
    );
}

#[test]
fn version_control_conflict_and_ignored_fall_back_to_ignored_status() {
    let mut status = settings::StatusColorsContent::default();
    status.ignored = Some("#777777".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_conflict,
        Some(theme::try_parse_color("#777777").unwrap())
    );
    assert_eq!(
        refinement.version_control_ignored,
        Some(theme::try_parse_color("#777777").unwrap())
    );
}

#[test]
fn light_diff_hunk_fallbacks_use_light_opacities() {
    let content = settings::ThemeColorsContent {
        version_control_added: Some("#00ff00".into()),
        version_control_deleted: Some("#ff0000".into()),
        ..Default::default()
    };
    let added = theme::try_parse_color("#00ff00").unwrap();
    let deleted = theme::try_parse_color("#ff0000").unwrap();
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), true);
    assert_eq!(
        refinement.editor_diff_hunk_added_background,
        Some(added.opacity(0.16))
    );
    assert_eq!(
        refinement.editor_diff_hunk_added_hollow_background,
        Some(added.opacity(0.08))
    );
    assert_eq!(
        refinement.editor_diff_hunk_added_hollow_border,
        Some(added.opacity(0.48))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_background,
        Some(deleted.opacity(0.16))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_hollow_background,
        Some(deleted.opacity(0.08))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_hollow_border,
        Some(deleted.opacity(0.48))
    );
}

#[test]
fn dark_diff_hunk_fallbacks_use_dark_opacities() {
    let content = settings::ThemeColorsContent {
        version_control_added: Some("#00ff00".into()),
        version_control_deleted: Some("#ff0000".into()),
        ..Default::default()
    };
    let added = theme::try_parse_color("#00ff00").unwrap();
    let deleted = theme::try_parse_color("#ff0000").unwrap();
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.editor_diff_hunk_added_background,
        Some(added.opacity(0.12))
    );
    assert_eq!(
        refinement.editor_diff_hunk_added_hollow_background,
        Some(added.opacity(0.06))
    );
    assert_eq!(
        refinement.editor_diff_hunk_added_hollow_border,
        Some(added.opacity(0.36))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_background,
        Some(deleted.opacity(0.12))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_hollow_background,
        Some(deleted.opacity(0.06))
    );
    assert_eq!(
        refinement.editor_diff_hunk_deleted_hollow_border,
        Some(deleted.opacity(0.36))
    );
}

#[test]
fn explicit_diff_hunk_colors_win_over_fallbacks_in_light_and_dark() {
    let content = settings::ThemeColorsContent {
        version_control_added: Some("#00ff00".into()),
        editor_diff_hunk_added_background: Some("#111111".into()),
        editor_diff_hunk_deleted_hollow_border: Some("#222222".into()),
        ..Default::default()
    };
    let light = theme_colors_refinement(&content, &empty_status_refinement(), true);
    let dark = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        light.editor_diff_hunk_added_background,
        Some(theme::try_parse_color("#111111").unwrap())
    );
    assert_eq!(
        dark.editor_diff_hunk_deleted_hollow_border,
        Some(theme::try_parse_color("#222222").unwrap())
    );
}

#[test]
fn deprecated_conflict_marker_backgrounds_are_used_when_new_keys_are_missing() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        version_control_conflict_ours_background: Some("#112233".into()),
        version_control_conflict_theirs_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.version_control_conflict_marker_ours,
        Some(theme::try_parse_color("#112233").unwrap())
    );
    assert_eq!(
        refinement.version_control_conflict_marker_theirs,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn new_conflict_marker_colors_win_over_deprecated_ones() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        version_control_conflict_marker_ours: Some("#aa0000".into()),
        version_control_conflict_ours_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.version_control_conflict_marker_ours,
        Some(theme::try_parse_color("#aa0000").unwrap())
    );
}

#[test]
fn syntax_overrides_empty_style_produces_no_overrides() {
    let style = ThemeStyleContent::default();
    assert!(syntax_overrides(&style).is_empty());
}

#[test]
fn syntax_overrides_parses_color() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "keyword".into(),
        HighlightStyleContent {
            color: Some("#ff0000".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].0, "keyword");
    assert_eq!(
        overrides[0].1.color,
        Some(theme::try_parse_color("#ff0000").unwrap())
    );
    assert_eq!(overrides[0].1.background_color, None);
}

#[test]
fn syntax_overrides_parses_background_color() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "string".into(),
        HighlightStyleContent {
            background_color: Some("#00ff0080".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(
        overrides[0].1.background_color,
        Some(theme::try_parse_color("#00ff0080").unwrap())
    );
    assert_eq!(overrides[0].1.color, None);
}

#[test]
fn syntax_overrides_parses_both_colors() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "function".into(),
        HighlightStyleContent {
            color: Some("#123456".into()),
            background_color: Some("#abcdef".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(
        overrides[0].1.color,
        Some(theme::try_parse_color("#123456").unwrap())
    );
    assert_eq!(
        overrides[0].1.background_color,
        Some(theme::try_parse_color("#abcdef").unwrap())
    );
}

#[test]
fn syntax_overrides_parses_font_style_italic() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            font_style: Some(settings::FontStyleContent::Italic),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_style, Some(FontStyle::Italic));
}

#[test]
fn syntax_overrides_parses_font_style_oblique() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            font_style: Some(settings::FontStyleContent::Oblique),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_style, Some(FontStyle::Oblique));
}

#[test]
fn syntax_overrides_parses_font_weight() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "heading".into(),
        HighlightStyleContent {
            font_weight: Some(FontWeightContent(700.0)),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_weight, Some(FontWeight::BOLD));
}

#[test]
fn syntax_overrides_keeps_valid_fields_when_color_is_invalid() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "invalid".into(),
        HighlightStyleContent {
            color: Some("not-a-color".into()),
            background_color: Some("#xyz".into()),
            font_weight: Some(FontWeightContent(800.0)),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.color, None);
    assert_eq!(overrides[0].1.background_color, None);
    assert_eq!(overrides[0].1.font_weight, Some(FontWeight(800.0)));
}

#[test]
fn syntax_overrides_parses_short_hex_colors() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "short".into(),
        HighlightStyleContent {
            color: Some("#f0a".into()),
            background_color: Some("#0f08".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(
        overrides[0].1.color,
        Some(theme::try_parse_color("#ff00aa").unwrap())
    );
    assert!(overrides[0].1.background_color.is_some());
}

#[test]
fn syntax_overrides_preserves_multiple_token_order_and_names() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "keyword".into(),
        HighlightStyleContent {
            color: Some("#ff0000".into()),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "string".into(),
        HighlightStyleContent {
            color: Some("#00ff00".into()),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            color: Some("#0000ff".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    let names: Vec<&str> = overrides.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["keyword", "string", "comment"]);
    assert_eq!(
        overrides[2].1.color,
        Some(theme::try_parse_color("#0000ff").unwrap())
    );
}

#[test]
fn syntax_overrides_empty_highlight_style_yields_default_style() {
    let mut style = ThemeStyleContent::default();
    style
        .syntax
        .insert("plain".into(), HighlightStyleContent::default());
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].0, "plain");
    assert_eq!(overrides[0].1.color, None);
    assert_eq!(overrides[0].1.background_color, None);
    assert_eq!(overrides[0].1.font_style, None);
    assert_eq!(overrides[0].1.font_weight, None);
}
