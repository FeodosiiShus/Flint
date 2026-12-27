#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1606 lines")
)]
use std::borrow::Cow;
use std::sync::Arc;

use ::settings::{SettingsContent, SettingsStore};
use collections::HashMap;
use gpui::{App, BorrowAppContext as _, SharedString, TestAppContext, px};

use crate::*;

fn default_theme_settings() -> ThemeSettings {
    let content: SettingsContent =
        ::settings::parse_json_with_comments(&::settings::default_settings())
            .expect("default settings");
    ThemeSettings::from_settings(&content)
}

fn settings_with(update: impl FnOnce(&mut SettingsContent)) -> SettingsContent {
    let mut content: SettingsContent =
        ::settings::parse_json_with_comments(&::settings::default_settings())
            .expect("default settings");
    update(&mut content);
    content
}

fn theme_settings_with(update: impl FnOnce(&mut SettingsContent)) -> ThemeSettings {
    ThemeSettings::from_settings(&settings_with(update))
}

fn style_with_background(color: &str) -> ThemeStyleContent {
    let mut style = ThemeStyleContent::default();
    style.colors.background = Some(color.into());
    style
}

fn style_with_border(color: &str) -> ThemeStyleContent {
    let mut style = ThemeStyleContent::default();
    style.colors.border = Some(color.into());
    style
}

fn base_theme() -> Arc<theme::Theme> {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    registry.get(theme::DEFAULT_DARK_THEME).unwrap()
}

fn minimal_theme_content(
    name: &str,
    appearance: theme::AppearanceContent,
    style: ThemeStyleContent,
) -> ThemeContent {
    ThemeContent {
        name: name.to_string(),
        appearance,
        style,
    }
}

fn minimal_family_content(name: &str, themes: Vec<ThemeContent>) -> ThemeFamilyContent {
    ThemeFamilyContent {
        name: name.to_string(),
        author: "Author".to_string(),
        themes,
    }
}

fn setup_app(cx: &mut App) {
    ::settings::init(cx);
    crate::init(theme::LoadThemes::JustBase, cx);
}

fn update_settings(cx: &mut App, update: impl FnOnce(&mut SettingsContent)) {
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, update);
    });
}

fn sample_icon_theme(name: &str) -> theme::IconTheme {
    theme::IconTheme {
        id: format!("id-{name}"),
        name: SharedString::from(name),
        appearance: theme::Appearance::Dark,
        directory_icons: theme::DirectoryIcons {
            collapsed: None,
            expanded: None,
        },
        named_directory_icons: HashMap::default(),
        chevron_icons: theme::ChevronIcons {
            collapsed: None,
            expanded: None,
        },
        file_stems: HashMap::default(),
        file_suffixes: HashMap::default(),
        file_icons: HashMap::default(),
    }
}

#[test]
fn refine_theme_family_preserves_metadata_and_theme_order() {
    let family = refine_theme_family(minimal_family_content(
        "Family",
        vec![
            minimal_theme_content(
                "Light",
                theme::AppearanceContent::Light,
                ThemeStyleContent::default(),
            ),
            minimal_theme_content(
                "Dark",
                theme::AppearanceContent::Dark,
                ThemeStyleContent::default(),
            ),
        ],
    ));
    assert_eq!(family.name.as_ref(), "Family");
    assert_eq!(family.author.as_ref(), "Author");
    assert!(!family.id.is_empty());
    assert_eq!(family.themes.len(), 2);
    assert_eq!(family.themes[0].name.as_ref(), "Light");
    assert_eq!(family.themes[0].appearance, theme::Appearance::Light);
    assert_eq!(family.themes[1].name.as_ref(), "Dark");
    assert_eq!(family.themes[1].appearance, theme::Appearance::Dark);
}

#[test]
fn refine_theme_family_assigns_fresh_ids_and_default_scales() {
    let content = || {
        minimal_family_content(
            "Family",
            vec![minimal_theme_content(
                "T",
                theme::AppearanceContent::Dark,
                ThemeStyleContent::default(),
            )],
        )
    };
    let first = refine_theme_family(content());
    let second = refine_theme_family(content());
    assert_ne!(first.id, second.id);
    assert!(!first.themes[0].id.is_empty());
    assert_ne!(first.themes[0].id, second.themes[0].id);
    assert_eq!(first.scales.gray.name().as_ref(), "Gray");
    assert_eq!(first.scales.white.name().as_ref(), "White");
}

#[test]
fn refine_theme_family_with_no_themes_produces_empty_themes() {
    let family = refine_theme_family(minimal_family_content("Empty", Vec::new()));
    assert!(family.themes.is_empty());
    assert_eq!(family.name.as_ref(), "Empty");
}

#[test]
fn refine_theme_sets_identity_and_appearance() {
    let content = minimal_theme_content(
        "Identity",
        theme::AppearanceContent::Light,
        ThemeStyleContent::default(),
    );
    let theme = refine_theme(&content);
    assert_eq!(theme.name.as_ref(), "Identity");
    assert_eq!(theme.appearance, theme::Appearance::Light);
    assert!(!theme.id.is_empty());
    assert_ne!(theme.id, "one_dark");
}

#[test]
fn refine_theme_generates_distinct_ids_for_repeated_calls() {
    let content = minimal_theme_content(
        "Same",
        theme::AppearanceContent::Dark,
        ThemeStyleContent::default(),
    );
    let first = refine_theme(&content);
    let second = refine_theme(&content);
    assert_eq!(first.name, second.name);
    assert_eq!(first.appearance, second.appearance);
    assert_ne!(first.id, second.id);
}

#[test]
fn refine_theme_defaults_system_colors_and_syntax() {
    let theme = refine_theme(&minimal_theme_content(
        "Defaults",
        theme::AppearanceContent::Dark,
        ThemeStyleContent::default(),
    ));
    assert_eq!(
        theme.system().transparent,
        theme::SystemColors::default().transparent
    );
    assert!(theme.syntax().style_for_name("keyword").is_none());
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Opaque
    );
}

#[test]
fn refine_theme_light_uses_light_status_defaults_and_dark_uses_dark() {
    let light = refine_theme(&minimal_theme_content(
        "Light",
        theme::AppearanceContent::Light,
        ThemeStyleContent::default(),
    ));
    let dark = refine_theme(&minimal_theme_content(
        "Dark",
        theme::AppearanceContent::Dark,
        ThemeStyleContent::default(),
    ));
    assert_eq!(light.status().error, theme::StatusColors::light().error);
    assert_eq!(dark.status().error, theme::StatusColors::dark().error);
    assert_eq!(
        light.players().local(),
        theme::PlayerColors::light().local()
    );
    assert_eq!(dark.players().local(), theme::PlayerColors::dark().local());
}

#[test]
fn refine_theme_applies_style_window_background_from_content() {
    let mut style = ThemeStyleContent::default();
    style.window_background_appearance = Some(WindowBackgroundContent::Blurred);
    let theme = refine_theme(&minimal_theme_content(
        "Blurred",
        theme::AppearanceContent::Dark,
        style,
    ));
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Blurred
    );
}

#[test]
fn refine_theme_ignores_invalid_syntax_colors_and_keeps_valid_styles() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "valid".to_string(),
        HighlightStyleContent {
            color: Some("#112233".into()),
            font_style: Some(FontStyleContent::Italic),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "invalid".to_string(),
        HighlightStyleContent {
            color: Some("not-a-color".into()),
            ..Default::default()
        },
    );
    let theme = refine_theme(&minimal_theme_content(
        "Syntax",
        theme::AppearanceContent::Dark,
        style,
    ));
    let valid = theme
        .syntax()
        .style_for_name("valid")
        .expect("valid syntax scope");
    assert_eq!(
        valid.color,
        Some(theme::try_parse_color("#112233").unwrap())
    );
    assert_eq!(valid.font_style, Some(gpui::FontStyle::Italic));
    let invalid = theme
        .syntax()
        .style_for_name("invalid")
        .expect("invalid syntax scope exists");
    assert_eq!(invalid.color, None);
}

#[test]
fn refine_theme_applies_explicit_status_color_with_default_background() {
    let mut style = ThemeStyleContent::default();
    style.status.created = Some("#123456".into());
    let theme = refine_theme(&minimal_theme_content(
        "Status",
        theme::AppearanceContent::Dark,
        style,
    ));
    let created = theme::try_parse_color("#123456").unwrap();
    assert_eq!(theme.status().created, created);
    assert_eq!(theme.status().created_background, created.opacity(0.25));
}

#[test]
fn refine_theme_applies_accent_and_player_overrides() {
    let mut style = ThemeStyleContent::default();
    style.accents = vec![::settings::AccentContent(Some("#112233".into()))];
    let mut player = ::settings::PlayerColorContent {
        cursor: Some("#445566".into()),
        background: None,
        selection: None,
    };
    player.cursor = Some("#445566".into());
    style.players = vec![player];
    let theme = refine_theme(&minimal_theme_content(
        "Colors",
        theme::AppearanceContent::Dark,
        style,
    ));
    let local = theme.players().local();
    assert_eq!(local.cursor, theme::try_parse_color("#445566").unwrap());
    assert_eq!(
        theme.accents().0[0],
        theme::try_parse_color("#112233").unwrap()
    );
}

#[test]
fn apply_theme_overrides_returns_same_arc_when_no_overrides_match() {
    let settings = default_theme_settings();
    let base = base_theme();
    let result = settings.apply_theme_overrides(base.clone());
    assert!(Arc::ptr_eq(&base, &result));
}

#[test]
fn apply_theme_overrides_creates_new_arc_for_experimental_override() {
    let settings = theme_settings_with(|content| {
        content.theme.experimental_theme_overrides = Some(style_with_background("#112233"));
        content.theme.theme_overrides.clear();
    });
    let base = base_theme();
    let base_background = base.colors().background;
    let result = settings.apply_theme_overrides(base.clone());
    assert!(!Arc::ptr_eq(&base, &result));
    assert_eq!(
        result.colors().background,
        theme::try_parse_color("#112233").unwrap()
    );
    assert_eq!(base.colors().background, base_background);
}

#[test]
fn apply_theme_overrides_matches_theme_specific_override_by_name() {
    let settings = theme_settings_with(|content| {
        content.theme.experimental_theme_overrides = None;
        content.theme.theme_overrides.clear();
        content.theme.theme_overrides.insert(
            theme::DEFAULT_DARK_THEME.to_string(),
            style_with_background("#234567"),
        );
    });
    let base = base_theme();
    let result = settings.apply_theme_overrides(base);
    assert_eq!(
        result.colors().background,
        theme::try_parse_color("#234567").unwrap()
    );
}

#[test]
fn apply_theme_overrides_skips_theme_specific_override_for_other_name() {
    let settings = theme_settings_with(|content| {
        content.theme.experimental_theme_overrides = None;
        content.theme.theme_overrides.clear();
        content
            .theme
            .theme_overrides
            .insert("Other Theme".to_string(), style_with_background("#234567"));
    });
    let base = base_theme();
    let result = settings.apply_theme_overrides(base.clone());
    assert!(Arc::ptr_eq(&base, &result));
}

#[test]
fn apply_theme_overrides_applies_experimental_before_theme_specific() {
    let settings = theme_settings_with(|content| {
        content.theme.experimental_theme_overrides = Some(style_with_background("#112233"));
        content.theme.theme_overrides.clear();
        let mut style = style_with_background("#445566");
        style.colors.border = Some("#abcdef".into());
        content
            .theme
            .theme_overrides
            .insert(theme::DEFAULT_DARK_THEME.to_string(), style);
    });
    let result = settings.apply_theme_overrides(base_theme());
    assert_eq!(
        result.colors().background,
        theme::try_parse_color("#445566").unwrap()
    );
    assert_eq!(
        result.colors().border,
        theme::try_parse_color("#abcdef").unwrap()
    );
}

#[test]
fn apply_theme_overrides_combines_experimental_and_per_theme_fields() {
    let settings = theme_settings_with(|content| {
        content.theme.experimental_theme_overrides = Some(style_with_background("#112233"));
        content.theme.theme_overrides.clear();
        content.theme.theme_overrides.insert(
            theme::DEFAULT_DARK_THEME.to_string(),
            style_with_border("#abcdef"),
        );
    });
    let result = settings.apply_theme_overrides(base_theme());
    assert_eq!(
        result.colors().background,
        theme::try_parse_color("#112233").unwrap()
    );
    assert_eq!(
        result.colors().border,
        theme::try_parse_color("#abcdef").unwrap()
    );
}

#[test]
fn deserialize_user_theme_minimal_family() {
    let bytes = br#"{"name":"My Family","author":"Me","themes":[{"name":"My Theme","appearance":"dark","style":{}}]}"#;
    let family = deserialize_user_theme(bytes).unwrap();
    assert_eq!(family.name, "My Family");
    assert_eq!(family.author, "Me");
    assert_eq!(family.themes.len(), 1);
    assert_eq!(family.themes[0].name, "My Theme");
    assert_eq!(family.themes[0].appearance, theme::AppearanceContent::Dark);
}

#[test]
fn deserialize_user_theme_accepts_lenient_comments_and_trailing_commas() {
    let bytes = br##"{
        // comment
        "name": "Lenient",
        "author": "Me",
        "themes": [
            {
                "name": "Theme",
                "appearance": "light",
                "style": { "background": "#101010", },
            },
        ],
    }"##;
    let family = deserialize_user_theme(bytes).unwrap();
    assert_eq!(family.name, "Lenient");
    assert_eq!(
        family.themes[0].style.colors.background.as_deref(),
        Some("#101010")
    );
}

#[test]
fn deserialize_user_theme_accepts_deprecated_scrollbar_key() {
    let bytes = br##"{
        "name": "Legacy",
        "author": "Me",
        "themes": [{
            "name": "Legacy Theme",
            "appearance": "dark",
            "style": { "scrollbar_thumb.background": "#112233" }
        }]
    }"##;
    let family = deserialize_user_theme(bytes).unwrap();
    #[allow(deprecated)]
    let thumb = family.themes[0]
        .style
        .colors
        .deprecated_scrollbar_thumb_background
        .as_ref();
    assert_eq!(
        thumb.map(|color| color.to_string()),
        Some("#112233".to_string())
    );
}

#[test]
fn deserialize_user_theme_rejects_invalid_json() {
    assert!(deserialize_user_theme(b"{not json").is_err());
    assert!(deserialize_user_theme(b"").is_err());
    assert!(deserialize_user_theme(b"[]").is_err());
}

#[test]
fn deserialize_user_theme_rejects_missing_family_fields() {
    assert!(deserialize_user_theme(br#"{"name":"F","author":"A"}"#).is_err());
    assert!(
        deserialize_user_theme(
            br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"dark"}]}"#
        )
        .is_err()
    );
    assert!(
        deserialize_user_theme(
            br#"{"name":"F","author":"A","themes":[{"name":"T","appearance":"neon","style":{}}]}"#
        )
        .is_err()
    );
}

#[test]
fn deserialize_user_theme_accepts_family_with_no_themes() {
    let family = deserialize_user_theme(br#"{"name":"Empty","author":"Me","themes":[]}"#).unwrap();
    assert!(family.themes.is_empty());
}

#[test]
fn theme_family_content_serde_roundtrip() {
    let content = minimal_family_content(
        "Roundtrip",
        vec![minimal_theme_content(
            "Dark",
            theme::AppearanceContent::Dark,
            style_with_background("#123456"),
        )],
    );
    let encoded = serde_json::to_value(&content).unwrap();
    let decoded: ThemeFamilyContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.name, "Roundtrip");
    assert_eq!(decoded.themes[0].name, "Dark");
    assert_eq!(
        decoded.themes[0].style.colors.background.as_deref(),
        Some("#123456")
    );
}

#[test]
fn theme_content_serde_roundtrip_preserves_style_fields() {
    let mut style = ThemeStyleContent::default();
    style.colors.background = Some("#112233".into());
    style.status.error = Some("#ff0000".into());
    style.syntax.insert(
        "keyword".into(),
        HighlightStyleContent {
            color: Some("#00ff00".into()),
            font_style: Some(FontStyleContent::Italic),
            ..Default::default()
        },
    );
    let content = minimal_theme_content("Styled", theme::AppearanceContent::Light, style);
    let encoded = serde_json::to_value(&content).unwrap();
    let decoded: ThemeContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.name, "Styled");
    assert_eq!(decoded.appearance, theme::AppearanceContent::Light);
    assert_eq!(decoded.style.colors.background.as_deref(), Some("#112233"));
    assert_eq!(decoded.style.status.error.as_deref(), Some("#ff0000"));
    assert_eq!(
        decoded.style.syntax["keyword"].font_style,
        Some(FontStyleContent::Italic)
    );
}

#[test]
fn schema_theme_family_and_theme_content_generate_json_schemas() {
    let family_schema = serde_json::to_value(schemars::schema_for!(ThemeFamilyContent)).unwrap();
    assert!(family_schema["properties"]["name"].is_object());
    assert!(family_schema["properties"]["themes"].is_object());
    let theme_schema = serde_json::to_value(schemars::schema_for!(ThemeContent)).unwrap();
    assert!(theme_schema["properties"]["name"].is_object());
    assert!(theme_schema["properties"]["appearance"].is_object());
    assert!(theme_schema["properties"]["style"].is_object());
}

#[test]
fn load_user_theme_inserts_refined_theme_into_registry() {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    let bytes = br##"{"name":"User Family","author":"Me","themes":[{"name":"User Light","appearance":"light","style":{"background":"#112233"}}]}"##;
    load_user_theme(&registry, bytes).unwrap();
    let theme = registry.get("User Light").unwrap();
    assert_eq!(theme.appearance, theme::Appearance::Light);
    assert_eq!(
        theme.colors().background,
        theme::try_parse_color("#112233").unwrap()
    );
    assert!(registry.get(theme::DEFAULT_DARK_THEME).is_ok());
}

#[test]
fn load_user_theme_rejects_invalid_bytes_without_changing_registry() {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    assert!(load_user_theme(&registry, b"{bad").is_err());
    assert_eq!(
        registry.list_names(),
        vec![SharedString::from(theme::DEFAULT_DARK_THEME)]
    );
}

#[test]
fn load_user_theme_accepts_family_without_themes() {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    let bytes = br#"{"name":"Empty","author":"Me","themes":[]}"#;
    load_user_theme(&registry, bytes).unwrap();
    assert_eq!(
        registry.list_names(),
        vec![SharedString::from(theme::DEFAULT_DARK_THEME)]
    );
}

#[test]
fn load_user_theme_overwrites_same_name_with_fresh_id() {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    let first =
        br#"{"name":"F","author":"A","themes":[{"name":"Shared","appearance":"dark","style":{}}]}"#;
    let second = br#"{"name":"F","author":"A","themes":[{"name":"Shared","appearance":"light","style":{}}]}"#;
    load_user_theme(&registry, first).unwrap();
    let first_id = registry.get("Shared").unwrap().id.clone();
    load_user_theme(&registry, second).unwrap();
    let theme = registry.get("Shared").unwrap();
    assert_eq!(theme.appearance, theme::Appearance::Light);
    assert_ne!(theme.id, first_id);
}

struct MemoryAssets(HashMap<String, Vec<u8>>);

impl gpui::AssetSource for MemoryAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(self.0.get(path).map(|bytes| Cow::Owned(bytes.clone())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(self
            .0
            .keys()
            .filter(|key| key.starts_with(path))
            .map(|key| SharedString::from(key.clone()))
            .collect())
    }
}

#[test]
fn load_bundled_themes_loads_valid_json_and_ignores_other_assets() {
    let mut assets = HashMap::default();
    assets.insert(
        "themes/family.json".to_string(),
        br##"{"name":"Family","author":"Author","themes":[{"name":"Bundled Dark","appearance":"dark","style":{"background":"#101010"}}]}"##.to_vec(),
    );
    assets.insert("themes/invalid.json".to_string(), b"{ not json }".to_vec());
    assets.insert("themes/readme.txt".to_string(), b"ignored".to_vec());
    let registry = theme::ThemeRegistry::new(Box::new(MemoryAssets(assets)));
    load_bundled_themes(&registry);
    let theme = registry.get("Bundled Dark").unwrap();
    assert_eq!(theme.appearance, theme::Appearance::Dark);
    assert_eq!(
        theme.colors().background,
        theme::try_parse_color("#101010").unwrap()
    );
    assert_eq!(registry.list_names().len(), 2);
}

#[test]
fn load_bundled_themes_with_empty_asset_source_is_noop() {
    let registry = theme::ThemeRegistry::new(Box::new(MemoryAssets(HashMap::default())));
    load_bundled_themes(&registry);
    assert_eq!(
        registry.list_names(),
        vec![SharedString::from(theme::DEFAULT_DARK_THEME)]
    );
}

#[test]
fn load_bundled_themes_only_loads_assets_under_themes_directory() {
    let mut assets = HashMap::default();
    assets.insert(
        "other/family.json".to_string(),
        br#"{"name":"Family","author":"Author","themes":[{"name":"Other Theme","appearance":"dark","style":{}}]}"#.to_vec(),
    );
    let registry = theme::ThemeRegistry::new(Box::new(MemoryAssets(assets)));
    load_bundled_themes(&registry);
    assert!(registry.get("Other Theme").is_err());
}

#[test]
fn load_bundled_themes_handles_multiple_files() {
    let mut assets = HashMap::default();
    assets.insert(
        "themes/a.json".to_string(),
        br#"{"name":"A","author":"Author","themes":[{"name":"Theme A","appearance":"dark","style":{}}]}"#.to_vec(),
    );
    assets.insert(
        "themes/b.json".to_string(),
        br#"{"name":"B","author":"Author","themes":[{"name":"Theme B","appearance":"light","style":{}}]}"#.to_vec(),
    );
    let registry = theme::ThemeRegistry::new(Box::new(MemoryAssets(assets)));
    load_bundled_themes(&registry);
    assert!(registry.get("Theme A").is_ok());
    assert!(registry.get("Theme B").is_ok());
    assert_eq!(registry.list_names().len(), 3);
}

#[gpui::test]
fn init_sets_theme_and_provider_globals(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(
            theme::GlobalTheme::theme(cx).name.as_ref(),
            theme::DEFAULT_DARK_THEME
        );
        let provider = theme::theme_settings(cx);
        assert_eq!(provider.ui_font(cx), &settings.ui_font);
        assert_eq!(provider.buffer_font(cx), &settings.buffer_font);
        assert_eq!(provider.ui_font_size(cx), settings.ui_font_size(cx));
        assert_eq!(provider.buffer_font_size(cx), settings.buffer_font_size(cx));
        assert_eq!(provider.ui_density(cx), settings.ui_density);
        assert_eq!(provider.chrome_sizes(cx), theme::ChromeSizes::default());
    });
}

#[gpui::test]
fn init_uses_user_configured_fonts_sizes_density_and_fade(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.theme.ui_font_size = Some(::settings::FontSize(22.0));
            content.theme.buffer_font_size = Some(::settings::FontSize(18.0));
            content.theme.buffer_font_family =
                Some(::settings::FontFamilyName(Arc::from("Fira Code")));
            content.theme.ui_font_weight = Some(FontWeightContent(600.0));
            content.theme.unnecessary_code_fade = Some(::settings::CodeFade(0.5));
            content.theme.ui_density = Some(::settings::UiDensity::Compact);
            content.theme.buffer_line_height = Some(::settings::BufferLineHeight::Custom(1.4));
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(settings.ui_font_size(cx), px(22.0));
        assert_eq!(settings.buffer_font_size(cx), px(18.0));
        assert_eq!(settings.buffer_font.family.as_ref(), "Fira Code");
        assert_eq!(settings.ui_font.weight, gpui::FontWeight(600.0));
        assert_eq!(settings.unnecessary_code_fade, 0.5);
        assert_eq!(settings.ui_density, theme::UiDensity::Compact);
        assert!((settings.line_height() - 1.4).abs() < 1e-6);
        let provider = theme::theme_settings(cx);
        assert_eq!(provider.ui_font_size(cx), px(22.0));
        assert_eq!(provider.buffer_font_size(cx), px(18.0));
        assert_eq!(provider.ui_density(cx), theme::UiDensity::Compact);
    });
}

#[gpui::test]
fn init_applies_user_theme_and_override_settings(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.theme.theme = Some(::settings::ThemeSelection::Static(::settings::ThemeName(
                Arc::from(theme::DEFAULT_DARK_THEME),
            )));
            let mut style = style_with_background("#112233");
            style.status.error = Some("#aa0000".into());
            content.theme.experimental_theme_overrides = Some(style_with_background("#445566"));
            content
                .theme
                .theme_overrides
                .insert(theme::DEFAULT_DARK_THEME.to_string(), style);
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        let active = theme::GlobalTheme::theme(cx);
        assert_eq!(active.name.as_ref(), theme::DEFAULT_DARK_THEME);
        assert_eq!(
            active.colors().background,
            theme::try_parse_color("#112233").unwrap()
        );
        assert_eq!(
            active.status().error,
            theme::try_parse_color("#aa0000").unwrap()
        );
    });
}

#[gpui::test]
fn reload_theme_uses_selected_registered_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let family = refine_theme_family(minimal_family_content(
            "Family",
            vec![minimal_theme_content(
                "Deep Light",
                theme::AppearanceContent::Light,
                style_with_background("#334455"),
            )],
        ));
        theme::ThemeRegistry::global(cx).register_test_themes([family]);
        update_settings(cx, |content| {
            content.theme.theme = Some(::settings::ThemeSelection::Static(::settings::ThemeName(
                Arc::from("Deep Light"),
            )));
        });
        crate::reload_theme(cx);
        let active = theme::GlobalTheme::theme(cx);
        assert_eq!(active.name.as_ref(), "Deep Light");
        assert_eq!(active.appearance, theme::Appearance::Light);
        assert_eq!(
            active.colors().background,
            theme::try_parse_color("#334455").unwrap()
        );
    });
}

#[gpui::test]
fn reload_theme_falls_back_to_default_when_theme_is_missing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        update_settings(cx, |content| {
            content.theme.theme = Some(::settings::ThemeSelection::Static(::settings::ThemeName(
                Arc::from("Missing Theme"),
            )));
        });
        crate::reload_theme(cx);
        assert_eq!(
            theme::GlobalTheme::theme(cx).name.as_ref(),
            theme::DEFAULT_DARK_THEME
        );
    });
}

#[gpui::test]
fn reload_icon_theme_uses_selected_registered_icon_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        theme::ThemeRegistry::global(cx)
            .register_test_icon_themes([sample_icon_theme("Custom Icons")]);
        update_settings(cx, |content| {
            content.theme.icon_theme = Some(::settings::IconThemeSelection::Static(
                ::settings::IconThemeName(Arc::from("Custom Icons")),
            ));
        });
        crate::reload_icon_theme(cx);
        assert_eq!(
            theme::GlobalTheme::icon_theme(cx).name.as_ref(),
            "Custom Icons"
        );
    });
}

#[gpui::test]
fn reload_icon_theme_falls_back_to_default_when_missing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        update_settings(cx, |content| {
            content.theme.icon_theme = Some(::settings::IconThemeSelection::Static(
                ::settings::IconThemeName(Arc::from("Missing Icons")),
            ));
        });
        crate::reload_icon_theme(cx);
        assert_eq!(
            theme::GlobalTheme::icon_theme(cx).name.as_ref(),
            theme::DEFAULT_ICON_THEME_NAME
        );
    });
}

#[gpui::test]
fn settings_observer_reloads_theme_when_theme_overrides_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.theme = Some(::settings::ThemeSelection::Static(::settings::ThemeName(
                Arc::from(theme::DEFAULT_DARK_THEME),
            )));
            content.theme.theme_overrides.insert(
                theme::DEFAULT_DARK_THEME.to_string(),
                style_with_background("#123456"),
            );
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            theme::GlobalTheme::theme(cx).colors().background,
            theme::try_parse_color("#123456").unwrap()
        );
    });
}

#[gpui::test]
fn settings_observer_reloads_icon_theme_when_icon_theme_selection_changes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        theme::ThemeRegistry::global(cx)
            .register_test_icon_themes([sample_icon_theme("Observed Icons")]);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.icon_theme = Some(::settings::IconThemeSelection::Static(
                ::settings::IconThemeName(Arc::from("Observed Icons")),
            ));
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            theme::GlobalTheme::icon_theme(cx).name.as_ref(),
            "Observed Icons"
        );
    });
}

#[gpui::test]
fn settings_observer_resets_buffer_font_size_override_on_setting_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            ThemeSettings::get_global(cx).buffer_font_size_settings() + px(1.0)
        );
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.buffer_font_size = Some(::settings::FontSize(20.0));
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), px(20.0));
    });
}

#[gpui::test]
fn settings_observer_resets_ui_font_size_override_on_setting_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(2.0));
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size(cx),
            ThemeSettings::get_global(cx).ui_font_size_settings() + px(2.0)
        );
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.ui_font_size = Some(::settings::FontSize(19.0));
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(19.0));
    });
}

#[gpui::test]
fn settings_observer_resets_markdown_preview_font_size_override_on_setting_change(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_markdown_preview_font_size(cx, |size| size + px(3.0));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.markdown_preview = Some(::settings::MarkdownPreviewSettingsContent {
                font_size: Some(::settings::FontSize(21.0)),
                ..Default::default()
            });
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(21.0)
        );
    });
}

#[gpui::test]
fn settings_observer_keeps_font_size_override_when_setting_is_unchanged(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        let adjusted = ThemeSettings::get_global(cx).buffer_font_size(cx);
        update_settings(cx, |content| {
            content.terminal.get_or_insert_default().copy_on_select = Some(true);
        });
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), adjusted);
    });
}

#[gpui::test]
fn increase_and_decrease_buffer_font_size_step_by_one_pixel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(1.0)
        );
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(2.0)
        );
        crate::decrease_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(1.0)
        );
        crate::decrease_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn buffer_font_size_adjustment_clamps_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::settings::adjust_buffer_font_size(cx, |size| size + px(500.0));
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            px(100.0)
        );
        crate::settings::adjust_buffer_font_size(cx, |_| px(-500.0));
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), px(6.0));
        crate::reset_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn reset_buffer_font_size_without_override_is_noop(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::reset_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn adjusted_font_size_tracks_buffer_font_adjustment_and_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let base_size = ThemeSettings::get_global(cx).buffer_font_size_settings();
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(12.0));
        crate::settings::adjust_buffer_font_size(cx, |size| size + px(4.0));
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(16.0));
        crate::settings::adjust_buffer_font_size(cx, |_| px(100.0));
        assert_eq!(crate::adjusted_font_size(base_size, cx), px(100.0));
        crate::settings::adjust_buffer_font_size(cx, |_| px(6.0));
        assert_eq!(crate::adjusted_font_size(px(0.0), cx), px(6.0));
        crate::reset_buffer_font_size(cx);
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(12.0));
    });
}

#[gpui::test]
fn ui_font_size_adjustment_updates_ui_font_size_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(3.0));
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size(cx),
            default_size + px(3.0)
        );
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size_settings(),
            default_size
        );
        crate::reset_ui_font_size(cx);
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), default_size);
    });
}

#[gpui::test]
fn ui_font_size_adjustment_clamps_at_bounds(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |_| px(1000.0));
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(100.0));
        crate::adjust_ui_font_size(cx, |_| px(0.0));
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(6.0));
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn ui_font_size_adjustment_does_not_affect_adjusted_font_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(5.0));
        assert_eq!(crate::adjusted_font_size(px(10.0), cx), px(10.0));
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn reset_ui_font_size_without_override_is_noop(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        crate::reset_ui_font_size(cx);
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), default_size);
    });
}

#[gpui::test]
fn markdown_preview_font_size_overrides_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).markdown_preview_font_size(cx);
        assert_eq!(
            default_size,
            ThemeSettings::get_global(cx).ui_font_size_settings()
        );
        crate::adjust_markdown_preview_font_size(cx, |size| size + px(4.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_size + px(4.0)
        );
        crate::reset_markdown_preview_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn markdown_preview_font_size_ignores_temporary_ui_zoom(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_preview = ThemeSettings::get_global(cx).markdown_preview_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(5.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_preview
        );
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn markdown_preview_font_size_uses_explicit_setting_and_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.markdown_preview = Some(::settings::MarkdownPreviewSettingsContent {
                font_size: Some(::settings::FontSize(24.0)),
                ..Default::default()
            });
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(24.0)
        );
        crate::adjust_markdown_preview_font_size(cx, |_| px(1000.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(100.0)
        );
        crate::reset_markdown_preview_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(24.0)
        );
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_falls_back_to_buffer_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = theme_settings_with(|content| {
            content.theme.git_commit_buffer_font_size = None;
            content.theme.buffer_font_size = Some(::settings::FontSize(17.0));
        });
        assert_eq!(settings.git_commit_buffer_font_size_settings(), None);
        assert_eq!(settings.git_commit_buffer_font_size(cx), px(17.0));
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_uses_explicit_setting_and_adjusts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.theme.git_commit_buffer_font_size = Some(::settings::FontSize(18.0));
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size_settings(),
            Some(px(18.0))
        );
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(18.0)
        );
        crate::adjust_git_commit_buffer_font_size(cx, |size| size + px(2.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(20.0)
        );
        crate::reset_git_commit_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(18.0)
        );
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_adjustment_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_git_commit_buffer_font_size(cx, |_| px(500.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(100.0)
        );
        crate::adjust_git_commit_buffer_font_size(cx, |_| px(0.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(6.0)
        );
        crate::reset_git_commit_buffer_font_size(cx);
    });
}

#[gpui::test]
fn setup_ui_font_returns_configured_font_and_sets_rem_size(cx: &mut TestAppContext) {
    cx.update(|cx| setup_app(cx));
    let window = cx.add_empty_window();
    window.update(|window, cx| {
        let font = crate::setup_ui_font(window, cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(font, settings.ui_font);
        assert_eq!(window.rem_size(), settings.ui_font_size(cx));
    });
}

#[gpui::test]
fn provider_reflects_adjusted_font_sizes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(2.0));
        let provider = theme::theme_settings(cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(provider.buffer_font_size(cx), settings.buffer_font_size(cx));
        assert_eq!(provider.ui_font_size(cx), settings.ui_font_size(cx));
    });
}

#[test]
fn clamp_font_size_leaves_interior_values_unchanged() {
    for value in [6.0, 7.0, 14.0, 24.0, 99.0, 100.0] {
        assert_eq!(clamp_font_size(px(value)), px(value));
    }
}

macro_rules! explicit_theme_color_case {
    ($name:ident, $field:ident) => {
        #[test]
        fn $name() {
            const COLOR: &str = "#336699";
            let mut content = ThemeColorsContent::default();
            content.$field = Some(COLOR.into());
            let refinement = theme_colors_refinement(
                &content,
                &status_colors_refinement(&StatusColorsContent::default()),
                false,
            );
            assert_eq!(
                refinement.$field,
                Some(theme::try_parse_color(COLOR).unwrap())
            );
        }
    };
}

explicit_theme_color_case!(explicit_theme_color_border_selected, border_selected);
explicit_theme_color_case!(explicit_theme_color_border_transparent, border_transparent);
explicit_theme_color_case!(explicit_theme_color_border_disabled, border_disabled);
explicit_theme_color_case!(explicit_theme_color_element_active, element_active);
explicit_theme_color_case!(
    explicit_theme_color_element_selection_background,
    element_selection_background
);
explicit_theme_color_case!(
    explicit_theme_color_drop_target_background,
    drop_target_background
);
explicit_theme_color_case!(explicit_theme_color_drop_target_border, drop_target_border);
explicit_theme_color_case!(
    explicit_theme_color_ghost_element_background,
    ghost_element_background
);
explicit_theme_color_case!(
    explicit_theme_color_ghost_element_hover,
    ghost_element_hover
);
explicit_theme_color_case!(
    explicit_theme_color_ghost_element_active,
    ghost_element_active
);
explicit_theme_color_case!(
    explicit_theme_color_ghost_element_selected,
    ghost_element_selected
);
explicit_theme_color_case!(
    explicit_theme_color_ghost_element_disabled,
    ghost_element_disabled
);
explicit_theme_color_case!(explicit_theme_color_text_placeholder, text_placeholder);
explicit_theme_color_case!(explicit_theme_color_text_disabled, text_disabled);
explicit_theme_color_case!(explicit_theme_color_icon_muted, icon_muted);
explicit_theme_color_case!(explicit_theme_color_icon_disabled, icon_disabled);
explicit_theme_color_case!(explicit_theme_color_icon_placeholder, icon_placeholder);
explicit_theme_color_case!(explicit_theme_color_debugger_accent, debugger_accent);
explicit_theme_color_case!(
    explicit_theme_color_title_bar_inactive_background,
    title_bar_inactive_background
);
explicit_theme_color_case!(
    explicit_theme_color_tab_inactive_background,
    tab_inactive_background
);
explicit_theme_color_case!(
    explicit_theme_color_tab_active_background,
    tab_active_background
);
explicit_theme_color_case!(
    explicit_theme_color_tab_test_file_background,
    tab_test_file_background
);
explicit_theme_color_case!(
    explicit_theme_color_search_match_background,
    search_match_background
);
explicit_theme_color_case!(
    explicit_theme_color_search_active_match_background,
    search_active_match_background
);
explicit_theme_color_case!(
    explicit_theme_color_panel_focused_border,
    panel_focused_border
);
explicit_theme_color_case!(explicit_theme_color_panel_indent_guide, panel_indent_guide);
explicit_theme_color_case!(
    explicit_theme_color_panel_indent_guide_hover,
    panel_indent_guide_hover
);
explicit_theme_color_case!(
    explicit_theme_color_panel_indent_guide_active,
    panel_indent_guide_active
);
explicit_theme_color_case!(
    explicit_theme_color_panel_overlay_background,
    panel_overlay_background
);
explicit_theme_color_case!(
    explicit_theme_color_panel_overlay_hover,
    panel_overlay_hover
);
explicit_theme_color_case!(
    explicit_theme_color_pane_focused_border,
    pane_focused_border
);
explicit_theme_color_case!(explicit_theme_color_pane_group_border, pane_group_border);
explicit_theme_color_case!(
    explicit_theme_color_scrollbar_thumb_background,
    scrollbar_thumb_background
);
explicit_theme_color_case!(
    explicit_theme_color_scrollbar_thumb_hover_background,
    scrollbar_thumb_hover_background
);
explicit_theme_color_case!(
    explicit_theme_color_scrollbar_thumb_active_background,
    scrollbar_thumb_active_background
);
explicit_theme_color_case!(
    explicit_theme_color_scrollbar_thumb_border,
    scrollbar_thumb_border
);
explicit_theme_color_case!(
    explicit_theme_color_scrollbar_track_border,
    scrollbar_track_border
);
explicit_theme_color_case!(
    explicit_theme_color_editor_gutter_background,
    editor_gutter_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_subheader_background,
    editor_subheader_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_active_line_background,
    editor_active_line_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_highlighted_line_background,
    editor_highlighted_line_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_debugger_active_line_background,
    editor_debugger_active_line_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_active_line_number,
    editor_active_line_number
);
explicit_theme_color_case!(
    explicit_theme_color_editor_hover_line_number,
    editor_hover_line_number
);
explicit_theme_color_case!(explicit_theme_color_editor_invisible, editor_invisible);
explicit_theme_color_case!(explicit_theme_color_editor_wrap_guide, editor_wrap_guide);
explicit_theme_color_case!(
    explicit_theme_color_editor_active_wrap_guide,
    editor_active_wrap_guide
);
explicit_theme_color_case!(
    explicit_theme_color_editor_indent_guide,
    editor_indent_guide
);
explicit_theme_color_case!(
    explicit_theme_color_editor_indent_guide_active,
    editor_indent_guide_active
);
explicit_theme_color_case!(
    explicit_theme_color_editor_document_highlight_read_background,
    editor_document_highlight_read_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_document_highlight_write_background,
    editor_document_highlight_write_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_document_highlight_bracket_background,
    editor_document_highlight_bracket_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_diff_hunk_added_hollow_background,
    editor_diff_hunk_added_hollow_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_diff_hunk_added_hollow_border,
    editor_diff_hunk_added_hollow_border
);
explicit_theme_color_case!(
    explicit_theme_color_editor_diff_hunk_deleted_background,
    editor_diff_hunk_deleted_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_diff_hunk_deleted_hollow_background,
    editor_diff_hunk_deleted_hollow_background
);
explicit_theme_color_case!(
    explicit_theme_color_editor_diff_hunk_deleted_hollow_border,
    editor_diff_hunk_deleted_hollow_border
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_background,
    terminal_background
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_bright_foreground,
    terminal_bright_foreground
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_dim_foreground,
    terminal_dim_foreground
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_background,
    terminal_ansi_background
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_black,
    terminal_ansi_black
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_black,
    terminal_ansi_bright_black
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_black,
    terminal_ansi_dim_black
);
explicit_theme_color_case!(explicit_theme_color_terminal_ansi_red, terminal_ansi_red);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_red,
    terminal_ansi_bright_red
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_red,
    terminal_ansi_dim_red
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_green,
    terminal_ansi_green
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_green,
    terminal_ansi_bright_green
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_green,
    terminal_ansi_dim_green
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_yellow,
    terminal_ansi_yellow
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_yellow,
    terminal_ansi_bright_yellow
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_yellow,
    terminal_ansi_dim_yellow
);
explicit_theme_color_case!(explicit_theme_color_terminal_ansi_blue, terminal_ansi_blue);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_blue,
    terminal_ansi_bright_blue
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_blue,
    terminal_ansi_dim_blue
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_magenta,
    terminal_ansi_magenta
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_magenta,
    terminal_ansi_bright_magenta
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_magenta,
    terminal_ansi_dim_magenta
);
explicit_theme_color_case!(explicit_theme_color_terminal_ansi_cyan, terminal_ansi_cyan);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_cyan,
    terminal_ansi_bright_cyan
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_cyan,
    terminal_ansi_dim_cyan
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_white,
    terminal_ansi_white
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_bright_white,
    terminal_ansi_bright_white
);
explicit_theme_color_case!(
    explicit_theme_color_terminal_ansi_dim_white,
    terminal_ansi_dim_white
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_deleted,
    version_control_deleted
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_modified,
    version_control_modified
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_renamed,
    version_control_renamed
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_conflict,
    version_control_conflict
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_ignored,
    version_control_ignored
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_word_added,
    version_control_word_added
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_word_deleted,
    version_control_word_deleted
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_conflict_marker_ours,
    version_control_conflict_marker_ours
);
explicit_theme_color_case!(
    explicit_theme_color_version_control_conflict_marker_theirs,
    version_control_conflict_marker_theirs
);
