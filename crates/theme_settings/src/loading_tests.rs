use std::borrow::Cow;
use std::sync::Arc;

use ::settings::{SettingsContent, SettingsStore};
use collections::HashMap;
use gpui::{App, BorrowAppContext as _, SharedString, TestAppContext, px};

use crate::refinement_tests::{minimal_family_content, minimal_theme_content};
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
fn apply_theme_overrides_returns_same_arc_when_no_overrides_match() {
    let settings = default_theme_settings();
    let base = base_theme();
    let result = settings.apply_theme_overrides(base.clone());
    assert!(Arc::ptr_eq(&base, &result));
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

#[test]
fn colors_a_theme_leaves_out_are_taken_from_related_ones() {
    let registry = theme::ThemeRegistry::new(Box::new(()));
    let bytes = br##"{"name":"Sparse","author":"Me","themes":[{"name":"Sparse","appearance":"dark","style":{
        "scrollbar_thumb.background":"#111111",
        "search.match_background":"#222222",
        "created":"#333333",
        "deleted":"#444444"
    }}]}"##;
    load_user_theme(&registry, bytes).expect("the theme loads");
    let theme = registry.get("Sparse").expect("the theme is registered");
    let colors = theme.colors();
    for (color, expected) in [
        (colors.scrollbar_thumb_background, "#111111"),
        (colors.scrollbar_thumb_active_background, "#111111"),
        (colors.search_active_match_background, "#222222"),
        (colors.version_control_added, "#333333"),
        (colors.version_control_deleted, "#444444"),
    ] {
        assert_eq!(
            Some(color),
            theme::try_parse_color(expected).ok(),
            "{expected}"
        );
    }
}
