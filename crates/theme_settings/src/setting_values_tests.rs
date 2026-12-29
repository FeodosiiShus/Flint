use std::sync::Arc;

use gpui::FontWeight;
use settings::{
    self, CodeFade, FontFamilyName, FontSize, FontWeightContent, IconThemeName,
    IconThemeSelection as SettingsIconThemeSelection, MarkdownPreviewSettingsContent,
    Settings as _, SettingsContent, ThemeAppearanceMode, ThemeName,
    ThemeSelection as SettingsThemeSelection,
};

use crate::{
    BufferLineHeight, IconThemeSelection, ThemeSelection, ThemeSettings, ThemeStyleContent,
    buffer_line_height_from_settings,
};

fn default_content() -> SettingsContent {
    settings::parse_json_with_comments(&settings::default_settings())
        .expect("default settings parse")
}

fn theme_settings_from(content: &SettingsContent) -> ThemeSettings {
    ThemeSettings::from_settings(content)
}

#[test]
fn font_sizes_and_code_fade_are_kept_within_their_bounds() {
    for (input, expected) in [
        (-20., 6.),
        (0., 6.),
        (5.5, 6.),
        (6., 6.),
        (13.5, 13.5),
        (100., 100.),
        (100.1, 100.),
        (1000., 100.),
    ] {
        let mut content = default_content();
        content.theme.ui_font_size = Some(FontSize(input));
        content.theme.buffer_font_size = Some(FontSize(input));
        let settings = theme_settings_from(&content);
        assert_eq!(
            settings.ui_font_size_settings(),
            gpui::px(expected),
            "{input}"
        );
        assert_eq!(
            settings.buffer_font_size_settings(),
            gpui::px(expected),
            "{input}"
        );
    }

    for (input, expected) in [(-1.0, 0.), (0.0, 0.), (0.5, 0.5), (0.9, 0.9), (2.0, 0.9)] {
        let mut content = default_content();
        content.theme.unnecessary_code_fade = Some(CodeFade(input));
        let settings = theme_settings_from(&content);
        assert_eq!(settings.unnecessary_code_fade, expected, "{input}");
    }
}

#[test]
fn the_ui_density_setting_is_used() {
    for (setting, expected) in [
        (settings::UiDensity::Compact, theme::UiDensity::Compact),
        (settings::UiDensity::Default, theme::UiDensity::Default),
        (
            settings::UiDensity::Comfortable,
            theme::UiDensity::Comfortable,
        ),
    ] {
        let mut content = default_content();
        content.theme.ui_density = Some(setting);
        assert_eq!(theme_settings_from(&content).ui_density, expected);
    }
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
