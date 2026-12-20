use std::path::Path;
use std::sync::Arc;

use gpui::{App, Font, Pixels, SharedString, TestAppContext, px};

use crate::fallback_themes::{zed_default_dark, zed_default_themes};
use crate::*;

fn theme_named(name: &str, appearance: Appearance) -> Theme {
    let mut theme = zed_default_dark();
    theme.id = format!("id-{name}");
    theme.name = SharedString::from(name);
    theme.appearance = appearance;
    theme
}

fn family_with_themes(themes: Vec<Theme>) -> ThemeFamily {
    let mut family = zed_default_themes();
    family.themes = themes;
    family
}

fn icon_theme_named(name: &str, appearance: Appearance) -> IconTheme {
    IconTheme {
        id: format!("icon-{name}"),
        name: SharedString::from(name),
        appearance,
        directory_icons: DirectoryIcons {
            collapsed: None,
            expanded: None,
        },
        named_directory_icons: std::collections::HashMap::default(),
        chevron_icons: ChevronIcons {
            collapsed: None,
            expanded: None,
        },
        file_stems: std::collections::HashMap::default(),
        file_suffixes: std::collections::HashMap::default(),
        file_icons: std::collections::HashMap::default(),
    }
}

fn icon_theme_content(name: &str, appearance: AppearanceContent) -> IconThemeContent {
    IconThemeContent {
        name: name.to_string(),
        appearance,
        directory_icons: DirectoryIconsContent::default(),
        named_directory_icons: std::collections::HashMap::default(),
        chevron_icons: ChevronIconsContent::default(),
        file_stems: std::collections::HashMap::default(),
        file_suffixes: std::collections::HashMap::default(),
        file_icons: std::collections::HashMap::default(),
    }
}

fn icon_family_content(themes: Vec<IconThemeContent>) -> IconThemeFamilyContent {
    IconThemeFamilyContent {
        name: "Family".to_string(),
        author: "Author".to_string(),
        themes,
    }
}

#[test]
fn new_registry_contains_default_theme_and_icon_theme() {
    let registry = ThemeRegistry::new(Box::new(()));
    let theme = registry.get(DEFAULT_DARK_THEME).unwrap();
    assert_eq!(theme.name.as_ref(), DEFAULT_DARK_THEME);
    assert_eq!(theme.appearance, Appearance::Dark);
    assert_eq!(
        registry.list_names(),
        vec![SharedString::from(DEFAULT_DARK_THEME)]
    );
    let icon_theme = registry.default_icon_theme().unwrap();
    assert_eq!(icon_theme.name.as_ref(), DEFAULT_ICON_THEME_NAME);
    assert!(Arc::ptr_eq(&icon_theme, &default_icon_theme()));
}

#[test]
fn default_registry_matches_new_registry_contents() {
    let registry = ThemeRegistry::default();
    assert!(registry.get(DEFAULT_DARK_THEME).is_ok());
    assert!(registry.get_icon_theme(DEFAULT_ICON_THEME_NAME).is_ok());
    assert_eq!(registry.list_icon_themes().len(), 1);
}

#[test]
fn list_names_is_sorted_alphabetically() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([
        theme_named("Zulu", Appearance::Light),
        theme_named("Alpha", Appearance::Dark),
        theme_named("Mike", Appearance::Light),
    ]);
    let names = registry
        .list_names()
        .into_iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["Alpha", "Mike", "One Dark", "Zulu"]);
}

#[test]
fn list_metadata_reports_names_and_appearances() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([
        theme_named("Light", Appearance::Light),
        theme_named("Dark", Appearance::Dark),
    ]);
    let mut metadata = registry.list();
    metadata.sort_by(|left, right| left.name.cmp(&right.name));
    let summary = metadata
        .into_iter()
        .map(|meta| (meta.name.to_string(), meta.appearance))
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        vec![
            ("Dark".to_string(), Appearance::Dark),
            ("Light".to_string(), Appearance::Light),
            ("One Dark".to_string(), Appearance::Dark),
        ]
    );
}

#[test]
fn get_missing_theme_returns_not_found_error_with_name() {
    let registry = ThemeRegistry::new(Box::new(()));
    let error = registry.get("Missing Theme").unwrap_err();
    assert_eq!(error.to_string(), "theme not found: Missing Theme");
    let ThemeNotFoundError(name) = error;
    assert_eq!(name.as_ref(), "Missing Theme");
}

#[test]
fn insert_themes_with_existing_name_overwrites_previous_theme() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([theme_named("Custom", Appearance::Dark)]);
    assert_eq!(registry.get("Custom").unwrap().appearance, Appearance::Dark);
    registry.insert_themes([theme_named("Custom", Appearance::Light)]);
    assert_eq!(
        registry.get("Custom").unwrap().appearance,
        Appearance::Light
    );
    assert_eq!(
        registry
            .list_names()
            .iter()
            .filter(|name| name.as_ref() == "Custom")
            .count(),
        1
    );
}

#[test]
fn remove_user_themes_only_removes_listed_names() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([
        theme_named("Keep", Appearance::Dark),
        theme_named("Drop", Appearance::Light),
    ]);
    registry.remove_user_themes(&[SharedString::from("Drop")]);
    assert!(registry.get("Drop").is_err());
    assert!(registry.get("Keep").is_ok());
    assert!(registry.get(DEFAULT_DARK_THEME).is_ok());
}

#[test]
fn remove_user_themes_accepts_empty_slice() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([theme_named("Keep", Appearance::Dark)]);
    registry.remove_user_themes(&[]);
    assert!(registry.get("Keep").is_ok());
}

#[test]
fn clear_removes_themes_but_keeps_icon_themes() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.register_test_icon_themes([icon_theme_named("Icons", Appearance::Light)]);
    registry.clear();
    assert!(registry.list_names().is_empty());
    assert!(registry.get(DEFAULT_DARK_THEME).is_err());
    assert!(registry.get_icon_theme(DEFAULT_ICON_THEME_NAME).is_ok());
    assert!(registry.get_icon_theme("Icons").is_ok());
}

#[test]
fn extensions_loaded_flag_transitions_from_false_to_true() {
    let registry = ThemeRegistry::new(Box::new(()));
    assert!(!registry.extensions_loaded());
    registry.set_extensions_loaded();
    assert!(registry.extensions_loaded());
    registry.set_extensions_loaded();
    assert!(registry.extensions_loaded());
}

#[test]
fn register_test_themes_inserts_every_theme_in_family() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.register_test_themes([family_with_themes(vec![
        theme_named("Light", Appearance::Light),
        theme_named("Dark", Appearance::Dark),
    ])]);
    assert_eq!(registry.get("Light").unwrap().appearance, Appearance::Light);
    assert_eq!(registry.get("Dark").unwrap().appearance, Appearance::Dark);
}

#[test]
fn register_test_icon_themes_inserts_and_overwrites_by_name() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.register_test_icon_themes([
        icon_theme_named("Icons", Appearance::Dark),
        icon_theme_named("Light Icons", Appearance::Light),
    ]);
    assert_eq!(
        registry.get_icon_theme("Icons").unwrap().appearance,
        Appearance::Dark
    );
    registry.register_test_icon_themes([icon_theme_named("Icons", Appearance::Light)]);
    assert_eq!(
        registry.get_icon_theme("Icons").unwrap().appearance,
        Appearance::Light
    );
    assert_eq!(registry.list_icon_themes().len(), 3);
}

#[test]
fn list_icon_themes_reports_default_and_custom_appearances() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.register_test_icon_themes([icon_theme_named("Light Icons", Appearance::Light)]);
    let mut metadata = registry.list_icon_themes();
    metadata.sort_by(|left, right| left.name.cmp(&right.name));
    let summary = metadata
        .into_iter()
        .map(|meta| (meta.name.to_string(), meta.appearance))
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        vec![
            ("Light Icons".to_string(), Appearance::Light),
            (DEFAULT_ICON_THEME_NAME.to_string(), Appearance::Dark),
        ]
    );
}

#[test]
fn get_missing_icon_theme_returns_not_found_error_with_name() {
    let registry = ThemeRegistry::new(Box::new(()));
    let error = registry.get_icon_theme("Missing Icons").unwrap_err();
    assert_eq!(error.to_string(), "icon theme not found: Missing Icons");
    let IconThemeNotFoundError(name) = error;
    assert_eq!(name.as_ref(), "Missing Icons");
}

#[test]
fn remove_icon_themes_only_removes_listed_names() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.register_test_icon_themes([
        icon_theme_named("Keep", Appearance::Dark),
        icon_theme_named("Drop", Appearance::Light),
    ]);
    registry.remove_icon_themes(&[SharedString::from("Drop")]);
    assert!(registry.get_icon_theme("Drop").is_err());
    assert!(registry.get_icon_theme("Keep").is_ok());
    assert!(registry.get_icon_theme(DEFAULT_ICON_THEME_NAME).is_ok());
}

#[test]
fn removing_default_icon_theme_makes_default_lookup_fail() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.remove_icon_themes(&[SharedString::from(DEFAULT_ICON_THEME_NAME)]);
    assert!(registry.default_icon_theme().is_err());
}

#[test]
fn load_icon_theme_resolves_directory_chevron_and_file_paths() {
    let registry = ThemeRegistry::new(Box::new(()));
    let root = Path::new("/tmp/icon-root");
    let content = IconThemeContent {
        name: "Custom Light".to_string(),
        appearance: AppearanceContent::Light,
        directory_icons: DirectoryIconsContent {
            collapsed: Some("dir_c.svg".into()),
            expanded: Some("dir_e.svg".into()),
        },
        named_directory_icons: std::collections::HashMap::from_iter([(
            "src".to_string(),
            DirectoryIconsContent {
                collapsed: Some("src_c.svg".into()),
                expanded: None,
            },
        )]),
        chevron_icons: ChevronIconsContent {
            collapsed: Some("chev_c.svg".into()),
            expanded: Some("chev_e.svg".into()),
        },
        file_stems: std::collections::HashMap::from_iter([(
            "Makefile".to_string(),
            "make".to_string(),
        )]),
        file_suffixes: std::collections::HashMap::from_iter([(
            "rs".to_string(),
            "my-rust".to_string(),
        )]),
        file_icons: std::collections::HashMap::from_iter([(
            "my-rust".to_string(),
            IconDefinitionContent {
                path: "my_rust.svg".into(),
            },
        )]),
    };
    registry
        .load_icon_theme(icon_family_content(vec![content]), root)
        .unwrap();
    let theme = registry.get_icon_theme("Custom Light").unwrap();
    let expected_dir_c = root.join("dir_c.svg").to_string_lossy().to_string();
    let expected_dir_e = root.join("dir_e.svg").to_string_lossy().to_string();
    let expected_src_c = root.join("src_c.svg").to_string_lossy().to_string();
    let expected_chev_c = root.join("chev_c.svg").to_string_lossy().to_string();
    let expected_chev_e = root.join("chev_e.svg").to_string_lossy().to_string();
    let expected_rust = root.join("my_rust.svg").to_string_lossy().to_string();
    assert_eq!(theme.name.as_ref(), "Custom Light");
    assert_eq!(theme.appearance, Appearance::Light);
    assert!(!theme.id.is_empty());
    assert_eq!(
        theme.directory_icons.collapsed.as_deref(),
        Some(expected_dir_c.as_str())
    );
    assert_eq!(
        theme.directory_icons.expanded.as_deref(),
        Some(expected_dir_e.as_str())
    );
    let src = theme.named_directory_icons.get("src").unwrap();
    assert_eq!(src.collapsed.as_deref(), Some(expected_src_c.as_str()));
    assert!(src.expanded.is_none());
    assert_eq!(
        theme.chevron_icons.collapsed.as_deref(),
        Some(expected_chev_c.as_str())
    );
    assert_eq!(
        theme.chevron_icons.expanded.as_deref(),
        Some(expected_chev_e.as_str())
    );
    assert_eq!(
        theme.file_icons.get("my-rust").unwrap().path.as_ref(),
        expected_rust.as_str()
    );
}

#[test]
fn load_icon_theme_merges_default_stems_and_suffixes() {
    let registry = ThemeRegistry::new(Box::new(()));
    let mut content = icon_theme_content("Merged", AppearanceContent::Dark);
    content.file_stems =
        std::collections::HashMap::from_iter([("Makefile".to_string(), "make".to_string())]);
    content.file_suffixes =
        std::collections::HashMap::from_iter([("rs".to_string(), "my-rust".to_string())]);
    registry
        .load_icon_theme(icon_family_content(vec![content]), Path::new("/icons"))
        .unwrap();
    let theme = registry.get_icon_theme("Merged").unwrap();
    assert_eq!(
        theme.file_stems.get("Dockerfile").map(String::as_str),
        Some("docker")
    );
    assert_eq!(
        theme.file_stems.get("Makefile").map(String::as_str),
        Some("make")
    );
    assert_eq!(
        theme.file_suffixes.get("ts").map(String::as_str),
        Some("typescript")
    );
    assert_eq!(
        theme.file_suffixes.get("rs").map(String::as_str),
        Some("my-rust")
    );
}

#[test]
fn load_icon_theme_merges_default_named_directories() {
    let registry = ThemeRegistry::new(Box::new(()));
    let mut content = icon_theme_content("Folders", AppearanceContent::Dark);
    content.named_directory_icons = std::collections::HashMap::from_iter([(
        "src".to_string(),
        DirectoryIconsContent {
            collapsed: Some("src.svg".into()),
            expanded: Some("src_open.svg".into()),
        },
    )]);
    registry
        .load_icon_theme(icon_family_content(vec![content]), Path::new("/icons"))
        .unwrap();
    let theme = registry.get_icon_theme("Folders").unwrap();
    assert!(theme.named_directory_icons.contains_key(".github"));
    assert_eq!(
        theme.named_directory_icons[".github"].collapsed.as_deref(),
        Some("images/file_icons/folder_github.svg")
    );
    assert_eq!(
        theme.named_directory_icons["src"].collapsed.as_deref(),
        Some("/icons/src.svg")
    );
    assert_eq!(
        theme.named_directory_icons["src"].expanded.as_deref(),
        Some("/icons/src_open.svg")
    );
}

#[test]
fn load_icon_theme_maps_content_appearance_to_appearance() {
    let registry = ThemeRegistry::new(Box::new(()));
    let family = icon_family_content(vec![
        icon_theme_content("Light", AppearanceContent::Light),
        icon_theme_content("Dark", AppearanceContent::Dark),
    ]);
    registry
        .load_icon_theme(family, Path::new("/icons"))
        .unwrap();
    assert_eq!(
        registry.get_icon_theme("Light").unwrap().appearance,
        Appearance::Light
    );
    assert_eq!(
        registry.get_icon_theme("Dark").unwrap().appearance,
        Appearance::Dark
    );
}

#[test]
fn load_icon_theme_generates_distinct_non_empty_ids() {
    let registry = ThemeRegistry::new(Box::new(()));
    let family = icon_family_content(vec![
        icon_theme_content("One", AppearanceContent::Dark),
        icon_theme_content("Two", AppearanceContent::Dark),
    ]);
    registry
        .load_icon_theme(family, Path::new("/icons"))
        .unwrap();
    let first = registry.get_icon_theme("One").unwrap();
    let second = registry.get_icon_theme("Two").unwrap();
    assert!(!first.id.is_empty());
    assert!(!second.id.is_empty());
    assert_ne!(first.id, second.id);
    assert_ne!(first.id, "zed");
}

#[test]
fn load_icon_theme_with_no_themes_leaves_registry_unchanged() {
    let registry = ThemeRegistry::new(Box::new(()));
    let before = registry.list_icon_themes().len();
    registry
        .load_icon_theme(icon_family_content(Vec::new()), Path::new("/icons"))
        .unwrap();
    assert_eq!(registry.list_icon_themes().len(), before);
}

#[test]
fn load_icon_theme_overwrites_existing_theme_with_same_name() {
    let registry = ThemeRegistry::new(Box::new(()));
    let first = icon_theme_content("Replaceable", AppearanceContent::Light);
    let mut second = icon_theme_content("Replaceable", AppearanceContent::Dark);
    second.file_stems =
        std::collections::HashMap::from_iter([("Makefile".to_string(), "make".to_string())]);
    registry
        .load_icon_theme(icon_family_content(vec![first]), Path::new("/first"))
        .unwrap();
    let first_id = registry.get_icon_theme("Replaceable").unwrap().id.clone();
    registry
        .load_icon_theme(icon_family_content(vec![second]), Path::new("/second"))
        .unwrap();
    let theme = registry.get_icon_theme("Replaceable").unwrap();
    assert_eq!(theme.appearance, Appearance::Dark);
    assert_ne!(theme.id, first_id);
    assert_eq!(
        theme.file_stems.get("Makefile").map(String::as_str),
        Some("make")
    );
    assert_eq!(
        registry
            .list_icon_themes()
            .iter()
            .filter(|meta| meta.name.as_ref() == "Replaceable")
            .count(),
        1
    );
}

#[test]
fn load_icon_theme_empty_content_resolves_to_empty_directories_and_icons() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry
        .load_icon_theme(
            icon_family_content(vec![icon_theme_content("Empty", AppearanceContent::Dark)]),
            Path::new("/icons"),
        )
        .unwrap();
    let theme = registry.get_icon_theme("Empty").unwrap();
    assert!(theme.directory_icons.collapsed.is_none());
    assert!(theme.directory_icons.expanded.is_none());
    assert!(theme.chevron_icons.collapsed.is_none());
    assert!(theme.chevron_icons.expanded.is_none());
    assert!(theme.file_icons.is_empty());
    assert_eq!(
        theme.file_stems.get("Dockerfile").map(String::as_str),
        Some("docker")
    );
    assert_eq!(
        theme.file_suffixes.get("rs").map(String::as_str),
        Some("rust")
    );
}

#[test]
fn load_icon_theme_does_not_change_extensions_loaded_flag() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.set_extensions_loaded();
    registry
        .load_icon_theme(
            icon_family_content(vec![icon_theme_content("Theme", AppearanceContent::Dark)]),
            Path::new("/icons"),
        )
        .unwrap();
    assert!(registry.extensions_loaded());
}

#[test]
fn load_icon_theme_joins_relative_root_paths() {
    let registry = ThemeRegistry::new(Box::new(()));
    let mut content = icon_theme_content("Relative", AppearanceContent::Dark);
    content.file_icons = std::collections::HashMap::from_iter([(
        "x".to_string(),
        IconDefinitionContent {
            path: "icons/x.svg".into(),
        },
    )]);
    registry
        .load_icon_theme(icon_family_content(vec![content]), Path::new("assets"))
        .unwrap();
    let theme = registry.get_icon_theme("Relative").unwrap();
    assert_eq!(
        theme.file_icons.get("x").unwrap().path.as_ref(),
        "assets/icons/x.svg"
    );
}

#[test]
fn load_icon_theme_does_not_touch_regular_themes() {
    let registry = ThemeRegistry::new(Box::new(()));
    registry.insert_themes([theme_named("Keep", Appearance::Light)]);
    registry
        .load_icon_theme(
            icon_family_content(vec![icon_theme_content("Icons", AppearanceContent::Dark)]),
            Path::new("/icons"),
        )
        .unwrap();
    assert_eq!(registry.get("Keep").unwrap().appearance, Appearance::Light);
    assert_eq!(registry.list_names().len(), 2);
}

#[test]
fn registry_new_with_default_asset_source_keeps_default_theme() {
    let registry = ThemeRegistry::new(Box::new(()));
    assert!(registry.get(DEFAULT_DARK_THEME).is_ok());
    assert!(registry.get_icon_theme(DEFAULT_ICON_THEME_NAME).is_ok());
}

#[test]
fn registry_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ThemeRegistry>();
}

#[gpui::test]
fn try_global_is_none_until_default_global_is_created(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(ThemeRegistry::try_global(cx).is_none());
        let registry = ThemeRegistry::default_global(cx);
        assert!(registry.get(DEFAULT_DARK_THEME).is_ok());
        let from_try = ThemeRegistry::try_global(cx).expect("global exists now");
        assert!(Arc::ptr_eq(&registry, &from_try));
        assert!(Arc::ptr_eq(&registry, &ThemeRegistry::global(cx)));
    });
}

#[gpui::test]
fn init_sets_up_global_theme_registry_system_appearance_and_font_cache(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::JustBase, cx);
        let registry = ThemeRegistry::try_global(cx).expect("registry initialized");
        assert!(registry.get(DEFAULT_DARK_THEME).is_ok());
        assert_eq!(GlobalTheme::theme(cx).name.as_ref(), DEFAULT_DARK_THEME);
        assert_eq!(GlobalTheme::theme(cx).appearance, Appearance::Dark);
        assert_eq!(
            GlobalTheme::icon_theme(cx).name.as_ref(),
            DEFAULT_ICON_THEME_NAME
        );
        let expected = Appearance::from(cx.window_appearance());
        assert_eq!(SystemAppearance::global(cx).0, expected);
        let first = FontFamilyCache::global(cx);
        let second = FontFamilyCache::global(cx);
        assert!(Arc::ptr_eq(&first, &second));
    });
}

#[gpui::test]
fn init_with_all_assets_still_loads_fallback_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::All(Box::new(())), cx);
        assert!(ThemeRegistry::global(cx).get(DEFAULT_DARK_THEME).is_ok());
        assert_eq!(GlobalTheme::theme(cx).name.as_ref(), DEFAULT_DARK_THEME);
        assert_eq!(
            GlobalTheme::icon_theme(cx).name.as_ref(),
            DEFAULT_ICON_THEME_NAME
        );
    });
}

#[gpui::test]
fn init_is_idempotent(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::JustBase, cx);
        init(LoadThemes::JustBase, cx);
        assert!(ThemeRegistry::global(cx).get(DEFAULT_DARK_THEME).is_ok());
        assert_eq!(GlobalTheme::theme(cx).name.as_ref(), DEFAULT_DARK_THEME);
    });
}

#[gpui::test]
fn global_theme_update_theme_replaces_active_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::JustBase, cx);
        let custom = Arc::new(theme_named("Custom", Appearance::Light));
        GlobalTheme::update_theme(cx, custom.clone());
        assert!(Arc::ptr_eq(GlobalTheme::theme(cx), &custom));
        assert_eq!(cx.theme().name.as_ref(), "Custom");
        assert_eq!(cx.theme().appearance, Appearance::Light);
    });
}

#[gpui::test]
fn global_theme_update_icon_theme_replaces_active_icon_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::JustBase, cx);
        let theme_before = GlobalTheme::theme(cx).clone();
        let custom_icon = Arc::new(icon_theme_named("Custom Icons", Appearance::Light));
        GlobalTheme::update_icon_theme(cx, custom_icon.clone());
        assert!(Arc::ptr_eq(GlobalTheme::icon_theme(cx), &custom_icon));
        assert!(Arc::ptr_eq(GlobalTheme::theme(cx), &theme_before));
        assert_eq!(GlobalTheme::icon_theme(cx).name.as_ref(), "Custom Icons");
    });
}

#[gpui::test]
fn global_theme_new_can_be_installed_and_read(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let theme = Arc::new(theme_named("Installed", Appearance::Dark));
        let icon = Arc::new(icon_theme_named("Installed Icons", Appearance::Dark));
        cx.set_global(GlobalTheme::new(theme.clone(), icon.clone()));
        assert!(Arc::ptr_eq(GlobalTheme::theme(cx), &theme));
        assert!(Arc::ptr_eq(GlobalTheme::icon_theme(cx), &icon));
        assert!(Arc::ptr_eq(cx.theme(), &theme));
    });
}

#[gpui::test]
fn system_appearance_global_mut_updates_reported_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SystemAppearance::init(cx);
        assert_eq!(
            SystemAppearance::global(cx).0,
            Appearance::from(cx.window_appearance())
        );
        *SystemAppearance::global_mut(cx) = SystemAppearance(Appearance::Light);
        assert_eq!(SystemAppearance::global(cx).0, Appearance::Light);
        *SystemAppearance::global_mut(cx) = SystemAppearance(Appearance::Dark);
        assert_eq!(SystemAppearance::global(cx).0, Appearance::Dark);
    });
}

#[gpui::test]
fn system_appearance_derefs_to_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SystemAppearance::init(cx);
        let appearance = SystemAppearance::global(cx);
        assert_eq!(appearance.is_light(), appearance.0.is_light());
    });
}

#[gpui::test]
fn color_scale_set_step_uses_active_theme_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| {
        init(LoadThemes::JustBase, cx);
        let light = (1..=12)
            .map(|i| gpui::hsla(i as f32 / 12.0, 0.1, 0.2, 1.0))
            .collect();
        let light_alpha = (1..=12)
            .map(|i| gpui::hsla(i as f32 / 12.0, 0.1, 0.2, 0.5))
            .collect();
        let dark = (1..=12)
            .map(|i| gpui::hsla(i as f32 / 12.0, 0.3, 0.4, 1.0))
            .collect();
        let dark_alpha = (1..=12)
            .map(|i| gpui::hsla(i as f32 / 12.0, 0.3, 0.4, 0.5))
            .collect();
        let set = ColorScaleSet::new("Test", light, light_alpha, dark, dark_alpha);
        assert_eq!(set.step(cx, ColorScaleStep::ONE), dark_step(0.3, 0.4, 1.0));
        assert_eq!(
            set.step_alpha(cx, ColorScaleStep::ONE),
            gpui::hsla(1.0 / 12.0, 0.3, 0.4, 0.5)
        );
        let light_theme = Arc::new(theme_named("Active Light", Appearance::Light));
        GlobalTheme::update_theme(cx, light_theme);
        assert_eq!(
            set.step(cx, ColorScaleStep::ONE),
            gpui::hsla(1.0 / 12.0, 0.1, 0.2, 1.0)
        );
        assert_eq!(
            set.step_alpha(cx, ColorScaleStep::ONE),
            gpui::hsla(1.0 / 12.0, 0.1, 0.2, 0.5)
        );
    });
}

fn dark_step(saturation: f32, lightness: f32, alpha: f32) -> gpui::Hsla {
    gpui::hsla(1.0 / 12.0, saturation, lightness, alpha)
}

struct FakeProvider {
    ui_font: Font,
    buffer_font: Font,
    ui_font_size: Pixels,
    buffer_font_size: Pixels,
    ui_density: UiDensity,
    chrome_sizes: ChromeSizes,
}

impl ThemeSettingsProvider for FakeProvider {
    fn ui_font<'a>(&'a self, _cx: &'a App) -> &'a Font {
        &self.ui_font
    }

    fn buffer_font<'a>(&'a self, _cx: &'a App) -> &'a Font {
        &self.buffer_font
    }

    fn ui_font_size(&self, _cx: &App) -> Pixels {
        self.ui_font_size
    }

    fn buffer_font_size(&self, _cx: &App) -> Pixels {
        self.buffer_font_size
    }

    fn ui_density(&self, _cx: &App) -> UiDensity {
        self.ui_density
    }

    fn chrome_sizes(&self, _cx: &App) -> ChromeSizes {
        self.chrome_sizes
    }
}

fn fake_provider(tag: &str, density: UiDensity, chrome_sizes: ChromeSizes) -> FakeProvider {
    FakeProvider {
        ui_font: Font {
            family: SharedString::from(format!("{tag} UI")),
            ..Default::default()
        },
        buffer_font: Font {
            family: SharedString::from(format!("{tag} Buffer")),
            ..Default::default()
        },
        ui_font_size: px(14.0),
        buffer_font_size: px(15.0),
        ui_density: density,
        chrome_sizes,
    }
}

#[gpui::test]
fn registered_provider_returns_fonts_sizes_density_and_chrome(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let chrome = ChromeSizes {
            title_bar_height: Some(px(32.0)),
            title_bar_icon_size: Some(px(16.0)),
            tab_bar_height: Some(px(28.0)),
            tab_bar_icon_size: None,
            toolbar_height: Some(px(30.0)),
            toolbar_icon_size: Some(px(14.0)),
            panel_height: None,
            panel_icon_size: Some(px(12.0)),
        };
        set_theme_settings_provider(Box::new(fake_provider("A", UiDensity::Compact, chrome)), cx);
        let provider = theme_settings(cx);
        assert_eq!(provider.ui_font(cx).family.as_ref(), "A UI");
        assert_eq!(provider.buffer_font(cx).family.as_ref(), "A Buffer");
        assert_eq!(provider.ui_font_size(cx), px(14.0));
        assert_eq!(provider.buffer_font_size(cx), px(15.0));
        assert_eq!(provider.ui_density(cx), UiDensity::Compact);
        assert_eq!(provider.chrome_sizes(cx), chrome);
    });
}

#[gpui::test]
fn replacing_provider_changes_reported_settings(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let first_chrome = ChromeSizes {
            title_bar_height: Some(px(24.0)),
            ..Default::default()
        };
        set_theme_settings_provider(
            Box::new(fake_provider("First", UiDensity::Compact, first_chrome)),
            cx,
        );
        assert_eq!(theme_settings(cx).ui_font(cx).family.as_ref(), "First UI");
        let second_chrome = ChromeSizes {
            title_bar_height: Some(px(48.0)),
            ..Default::default()
        };
        set_theme_settings_provider(
            Box::new(fake_provider(
                "Second",
                UiDensity::Comfortable,
                second_chrome,
            )),
            cx,
        );
        let provider = theme_settings(cx);
        assert_eq!(provider.ui_font(cx).family.as_ref(), "Second UI");
        assert_eq!(provider.buffer_font(cx).family.as_ref(), "Second Buffer");
        assert_eq!(provider.ui_density(cx), UiDensity::Comfortable);
        assert_eq!(provider.chrome_sizes(cx).title_bar_height, Some(px(48.0)));
    });
}

#[gpui::test]
fn provider_font_sizes_are_independent(cx: &mut TestAppContext) {
    cx.update(|cx| {
        set_theme_settings_provider(
            Box::new(fake_provider(
                "Sizes",
                UiDensity::Default,
                ChromeSizes::default(),
            )),
            cx,
        );
        let provider = theme_settings(cx);
        assert_ne!(provider.ui_font_size(cx), provider.buffer_font_size(cx));
        assert_eq!(provider.ui_font_size(cx), px(14.0));
        assert_eq!(provider.buffer_font_size(cx), px(15.0));
    });
}

#[test]
fn theme_meta_holds_name_and_appearance() {
    let meta = ThemeMeta {
        name: SharedString::from("Meta"),
        appearance: Appearance::Light,
    };
    assert_eq!(meta.name.as_ref(), "Meta");
    assert_eq!(meta.appearance, Appearance::Light);
}

#[test]
fn theme_not_found_error_is_clone_and_debug() {
    let error = ThemeNotFoundError(SharedString::from("X"));
    let cloned = error.clone();
    assert_eq!(error.to_string(), cloned.to_string());
    assert!(format!("{error:?}").contains("X"));
}

#[test]
fn icon_theme_not_found_error_is_clone_and_debug() {
    let error = IconThemeNotFoundError(SharedString::from("Y"));
    let cloned = error.clone();
    assert_eq!(error.to_string(), cloned.to_string());
    assert!(format!("{error:?}").contains("Y"));
}

#[test]
fn color_scale_steps_cover_all_twelve_accessors_with_distinct_values() {
    let scale: ColorScale = (0..12)
        .map(|index| gpui::hsla(index as f32 / 12.0, 0.5, 0.5, 1.0))
        .collect();
    let steps = [
        scale.step_1(),
        scale.step_2(),
        scale.step_3(),
        scale.step_4(),
        scale.step_5(),
        scale.step_6(),
        scale.step_7(),
        scale.step_8(),
        scale.step_9(),
        scale.step_10(),
        scale.step_11(),
        scale.step_12(),
    ];
    for (index, step) in steps.iter().enumerate() {
        assert_eq!(*step, gpui::hsla(index as f32 / 12.0, 0.5, 0.5, 1.0));
    }
    assert_eq!(ColorScaleStep::ALL.into_iter().count(), 12);
}

#[test]
fn color_scale_step_repr_orders_correctly() {
    let mut steps = ColorScaleStep::ALL.to_vec();
    steps.reverse();
    steps.sort();
    assert_eq!(steps, ColorScaleStep::ALL.to_vec());
    let mut unique = steps.clone();
    unique.dedup();
    assert_eq!(unique.len(), 12);
}
