use super::*;

fn vim_settings(initial_vim: Option<bool>, initial_helix: Option<bool>) -> SettingsContent {
    let mut settings = SettingsContent::default();
    settings.vim_mode = initial_vim;
    settings.helix_mode = initial_helix;
    settings
}

macro_rules! vim_write_case {
    ($name:ident, $initial_vim:expr, $initial_helix:expr, $value:expr, $expected_vim:expr, $expected_helix:expr) => {
        #[test]
        fn $name() {
            let mut settings = vim_settings($initial_vim, $initial_helix);
            write_vim_mode_inner(&mut settings, $value);
            assert_eq!(settings.vim_mode, $expected_vim);
            assert_eq!(settings.helix_mode, $expected_helix);
        }
    };
}

vim_write_case!(
    write_vim_none_clears_value,
    Some(true),
    None,
    None,
    None,
    None
);
vim_write_case!(
    write_vim_true_from_unset,
    None,
    None,
    Some(true),
    Some(true),
    None
);
vim_write_case!(
    write_vim_false_from_unset,
    None,
    None,
    Some(false),
    Some(false),
    None
);
vim_write_case!(
    write_vim_true_disables_helix,
    None,
    Some(true),
    Some(true),
    Some(true),
    Some(false)
);
vim_write_case!(
    write_vim_true_keeps_helix_false,
    None,
    Some(false),
    Some(true),
    Some(true),
    Some(false)
);
vim_write_case!(
    write_vim_false_keeps_helix_true,
    None,
    Some(true),
    Some(false),
    Some(false),
    Some(true)
);
vim_write_case!(
    write_vim_none_keeps_helix_true,
    None,
    Some(true),
    None,
    None,
    Some(true)
);
vim_write_case!(
    write_vim_true_overrides_vim_false,
    Some(false),
    None,
    Some(true),
    Some(true),
    None
);
vim_write_case!(
    write_vim_false_overrides_vim_true,
    Some(true),
    Some(true),
    Some(false),
    Some(false),
    Some(true)
);

macro_rules! helix_write_case {
    ($name:ident, $initial_vim:expr, $initial_helix:expr, $value:expr, $expected_vim:expr, $expected_helix:expr) => {
        #[test]
        fn $name() {
            let mut settings = vim_settings($initial_vim, $initial_helix);
            write_helix_mode_inner(&mut settings, $value);
            assert_eq!(settings.vim_mode, $expected_vim);
            assert_eq!(settings.helix_mode, $expected_helix);
        }
    };
}

helix_write_case!(
    write_helix_none_clears_value,
    None,
    Some(true),
    None,
    None,
    None
);
helix_write_case!(
    write_helix_true_from_unset,
    None,
    None,
    Some(true),
    None,
    Some(true)
);
helix_write_case!(
    write_helix_false_from_unset,
    None,
    None,
    Some(false),
    None,
    Some(false)
);
helix_write_case!(
    write_helix_true_disables_vim,
    Some(true),
    None,
    Some(true),
    Some(false),
    Some(true)
);
helix_write_case!(
    write_helix_true_keeps_vim_false,
    Some(false),
    None,
    Some(true),
    Some(false),
    Some(true)
);
helix_write_case!(
    write_helix_false_keeps_vim_true,
    Some(true),
    None,
    Some(false),
    Some(true),
    Some(false)
);
helix_write_case!(
    write_helix_none_keeps_vim_true,
    Some(true),
    None,
    None,
    Some(true),
    None
);
helix_write_case!(
    write_helix_true_overrides_helix_false,
    None,
    Some(false),
    Some(true),
    None,
    Some(true)
);
helix_write_case!(
    write_helix_false_overrides_helix_true,
    Some(true),
    Some(true),
    Some(false),
    Some(true),
    Some(false)
);

#[test]
fn clear_background_image_paths_without_image_is_noop() {
    let mut settings = SettingsContent::default();
    clear_background_image_paths(&mut settings);
    assert!(settings.project.background_image.is_none());
}

#[test]
fn clear_background_image_paths_clears_editor_layer() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    let layer = image.editor_and_tools.get_or_insert_default();
    layer.path = Some("~/editor.png".to_string());
    clear_background_image_paths(&mut settings);
    let layer = settings
        .project
        .background_image
        .as_ref()
        .and_then(|image| image.editor_and_tools.as_ref())
        .expect("layer kept");
    assert_eq!(layer.path, None);
}

#[test]
fn clear_background_image_paths_clears_empty_frame_layer() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    let layer = image.empty_frame.get_or_insert_default();
    layer.path = Some("~/frame.png".to_string());
    clear_background_image_paths(&mut settings);
    let layer = settings
        .project
        .background_image
        .as_ref()
        .and_then(|image| image.empty_frame.as_ref())
        .expect("layer kept");
    assert_eq!(layer.path, None);
}

#[test]
fn clear_background_image_paths_clears_both_layers() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    image.editor_and_tools.get_or_insert_default().path = Some("a.png".to_string());
    image.empty_frame.get_or_insert_default().path = Some("b.png".to_string());
    clear_background_image_paths(&mut settings);
    let image = settings
        .project
        .background_image
        .as_ref()
        .expect("image kept");
    assert_eq!(image.editor_and_tools.as_ref().expect("layer").path, None);
    assert_eq!(image.empty_frame.as_ref().expect("layer").path, None);
}

#[test]
fn clear_background_image_paths_keeps_layer_properties() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    let layer = image.editor_and_tools.get_or_insert_default();
    layer.path = Some("~/editor.png".to_string());
    layer.fill = Some(settings::BackgroundImageFill::Tile);
    layer.opacity = Some(settings::BackgroundImageOpacity(40));
    layer.flip_horizontal = Some(true);
    layer.flip_vertical = Some(true);
    clear_background_image_paths(&mut settings);
    let layer = settings
        .project
        .background_image
        .as_ref()
        .and_then(|image| image.editor_and_tools.as_ref())
        .expect("layer kept");
    assert_eq!(layer.path, None);
    assert_eq!(layer.fill, Some(settings::BackgroundImageFill::Tile));
    assert_eq!(layer.opacity, Some(settings::BackgroundImageOpacity(40)));
    assert_eq!(layer.flip_horizontal, Some(true));
    assert_eq!(layer.flip_vertical, Some(true));
}

#[test]
fn clear_background_image_paths_preserves_other_project_settings() {
    let mut settings = SettingsContent::default();
    settings.project.all_languages.defaults.tab_size = std::num::NonZeroU32::new(3);
    let image = settings.project.background_image.get_or_insert_default();
    image.editor_and_tools.get_or_insert_default().path = Some("a.png".to_string());
    clear_background_image_paths(&mut settings);
    assert_eq!(
        settings.project.all_languages.defaults.tab_size,
        std::num::NonZeroU32::new(3)
    );
}

#[test]
fn clear_background_image_paths_keeps_empty_layers_present() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    image.editor_and_tools.get_or_insert_default();
    clear_background_image_paths(&mut settings);
    let image = settings
        .project
        .background_image
        .as_ref()
        .expect("image kept");
    assert!(image.editor_and_tools.is_some());
    assert_eq!(image.editor_and_tools.as_ref().expect("layer").path, None);
}

#[test]
fn clear_background_image_paths_is_idempotent() {
    let mut settings = SettingsContent::default();
    let image = settings.project.background_image.get_or_insert_default();
    image.empty_frame.get_or_insert_default().path = Some("b.png".to_string());
    clear_background_image_paths(&mut settings);
    let first = settings.project.background_image.clone();
    clear_background_image_paths(&mut settings);
    assert_eq!(settings.project.background_image, first);
}

fn collect_json_paths(items: &[SettingsPageItem], paths: &mut Vec<&'static str>) {
    for item in items {
        match item {
            SettingsPageItem::SettingItem(setting) => {
                if let Some(path) = setting.field.json_path() {
                    paths.push(path);
                }
            }
            SettingsPageItem::DynamicItem(dynamic) => {
                if let Some(path) = dynamic.discriminant.field.json_path() {
                    paths.push(path);
                }
            }
            SettingsPageItem::SubPageLink(link) => {
                if let Some(path) = link.json_path {
                    paths.push(path);
                }
            }
            SettingsPageItem::SectionHeader(_) | SettingsPageItem::ActionLink(_) => {}
        }
    }
}

fn assert_no_duplicate_json_paths(page: &SettingsPage) {
    let mut paths = Vec::new();
    collect_json_paths(&page.items, &mut paths);
    let mut sorted = paths.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        paths.len(),
        "duplicate json paths in page {}: {:?}",
        page.title,
        paths
    );
}

macro_rules! page_duplicate_path_case {
    ($name:ident, $builder:expr) => {
        #[test]
        fn $name() {
            let page = $builder;
            assert!(!page.items.is_empty());
            assert_no_duplicate_json_paths(&page);
        }
    };
}

page_duplicate_path_case!(appearance_page_has_unique_json_paths, appearance_page());
page_duplicate_path_case!(keymap_page_has_unique_json_paths, keymap_page());
page_duplicate_path_case!(editor_page_has_unique_json_paths, editor_page());
page_duplicate_path_case!(
    search_and_files_page_has_unique_json_paths,
    search_and_files_page()
);
page_duplicate_path_case!(
    window_and_layout_page_has_unique_json_paths,
    window_and_layout_page()
);
page_duplicate_path_case!(panels_page_has_unique_json_paths, panels_page());
page_duplicate_path_case!(debugger_page_has_unique_json_paths, debugger_page());
page_duplicate_path_case!(terminal_page_has_unique_json_paths, terminal_page());
page_duplicate_path_case!(
    version_control_page_has_unique_json_paths,
    version_control_page()
);
page_duplicate_path_case!(network_page_has_unique_json_paths, network_page());

fn names_removed_setting(json_path: &str) -> bool {
    json_path.starts_with("islands")
        || json_path.starts_with("glass")
        || matches!(
            json_path,
            "tool_window_bars.show"
                | "tool_window_bars.show_names"
                | "tool_window_bars.icon_size"
                | "tool_window_bars.icon_style"
                | "tool_window_headers.show"
                | "title_bar.show_project_gradient"
                | "active_pane_modifiers.border_size"
                | "resize_all_panels_in_dock"
                | "project_panel.rounded_selection"
        )
}

#[gpui::test]
fn no_page_lists_a_removed_setting(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state, cx);

        let mut json_paths = Vec::new();
        for page in settings_data(cx) {
            collect_json_paths(&page.items, &mut json_paths);
            for item in page.items.iter() {
                match item {
                    SettingsPageItem::DynamicItem(dynamic) => json_paths.extend(
                        dynamic
                            .fields
                            .iter()
                            .flatten()
                            .filter_map(|setting| setting.field.json_path()),
                    ),
                    SettingsPageItem::SectionHeader(_)
                    | SettingsPageItem::SettingItem(_)
                    | SettingsPageItem::SubPageLink(_)
                    | SettingsPageItem::ActionLink(_) => {}
                }
            }
        }

        assert!(json_paths.contains(&"tool_window_headers.always_show_actions"));
        let removed_json_paths = json_paths
            .into_iter()
            .filter(|json_path| names_removed_setting(json_path))
            .collect::<Vec<_>>();
        assert_eq!(removed_json_paths, Vec::<&str>::new());
    });
}

#[test]
fn appearance_page_title_is_appearance() {
    assert_eq!(appearance_page().title, "Appearance");
}

#[test]
fn keymap_page_title_is_keymap() {
    assert_eq!(keymap_page().title, "Keymap");
}

#[test]
fn editor_page_title_is_editor() {
    assert_eq!(editor_page().title, "Editor");
}

#[test]
fn search_and_files_page_title_is_search_and_files() {
    assert_eq!(search_and_files_page().title, "Search & Files");
}

#[test]
fn window_and_layout_page_title_is_window_and_layout() {
    assert_eq!(window_and_layout_page().title, "Window & Layout");
}

#[test]
fn panels_page_title_is_panels() {
    assert_eq!(panels_page().title, "Panels");
}

#[test]
fn debugger_page_title_is_debugger() {
    assert_eq!(debugger_page().title, "Debugger");
}

#[test]
fn terminal_page_title_is_terminal() {
    assert_eq!(terminal_page().title, "Terminal");
}

#[test]
fn version_control_page_title_is_version_control() {
    assert_eq!(version_control_page().title, "Version Control");
}

#[test]
fn network_page_title_is_network() {
    assert_eq!(network_page().title, "Network");
}

fn all_non_cx_pages() -> Vec<SettingsPage> {
    vec![
        appearance_page(),
        keymap_page(),
        editor_page(),
        search_and_files_page(),
        window_and_layout_page(),
        panels_page(),
        debugger_page(),
        terminal_page(),
        version_control_page(),
        network_page(),
    ]
}

#[test]
fn every_non_cx_page_has_a_section_header() {
    for page in all_non_cx_pages() {
        assert!(
            page.items
                .iter()
                .any(|item| matches!(item, SettingsPageItem::SectionHeader(_))),
            "page {} has no section header",
            page.title
        );
    }
}

#[test]
fn every_non_cx_page_has_unique_page_title() {
    let titles: Vec<_> = all_non_cx_pages()
        .into_iter()
        .map(|page| page.title)
        .collect();
    let mut sorted = titles.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), titles.len());
}

#[test]
fn terminal_page_exposes_font_size_json_path() {
    let page = terminal_page();
    let has_path = page.items.iter().any(|item| match item {
        SettingsPageItem::SettingItem(setting) => {
            setting.field.json_path() == Some("terminal.font_size")
        }
        SettingsPageItem::DynamicItem(dynamic) => dynamic
            .fields
            .iter()
            .flatten()
            .any(|setting| setting.field.json_path() == Some("terminal.font_size")),
        _ => false,
    });
    assert!(has_path);
}

#[test]
fn appearance_page_lists_clear_background_images_action() {
    let page = appearance_page();
    let action = page.items.iter().find_map(|item| match item {
        SettingsPageItem::ActionLink(link) if link.title == "Clear Background Images" => Some(link),
        _ => None,
    });
    assert!(action.is_some());
}

#[test]
fn keymap_page_lists_vim_mode_setting() {
    let page = keymap_page();
    let has_vim = page.items.iter().any(|item| match item {
        SettingsPageItem::SettingItem(setting) => setting.field.json_path() == Some("vim_mode"),
        SettingsPageItem::DynamicItem(dynamic) => dynamic
            .fields
            .iter()
            .flatten()
            .any(|setting| setting.field.json_path() == Some("vim_mode")),
        _ => false,
    });
    assert!(has_vim);
}

#[test]
fn dynamic_variants_for_theme_selection_has_two_variants() {
    let variants = dynamic_variants::<settings::ThemeSelection>();
    assert_eq!(variants.len(), 2);
}

#[test]
fn dynamic_variants_for_icon_theme_selection_has_two_variants() {
    let variants = dynamic_variants::<settings::IconThemeSelection>();
    assert_eq!(variants.len(), 2);
}

#[test]
fn dynamic_variants_for_autosave_setting_has_four_variants() {
    let variants = dynamic_variants::<settings::AutosaveSetting>();
    assert_eq!(variants.len(), 4);
}

#[test]
fn dynamic_variants_for_shell_has_non_empty_variants() {
    assert!(!dynamic_variants::<settings::Shell>().is_empty());
}

/// Settings texts are read in the settings window, and on hovering a key in `settings.json`
/// or reading the default settings.
#[gpui::test]
fn test_settings_texts_name_flint(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        crate::test::register_settings(cx);
        // The page about languages lists those the app knows.
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state, cx);
    });
    let mut texts = cx.update(|cx| {
        let mut texts = Vec::new();
        for page in settings_data(cx) {
            texts.push(page.title.to_string());
            for item in &page.items {
                let settings: Vec<&SettingItem> = match item {
                    SettingsPageItem::SectionHeader(header) => {
                        texts.push(header.to_string());
                        Vec::new()
                    }
                    SettingsPageItem::SettingItem(setting) => vec![setting],
                    SettingsPageItem::DynamicItem(dynamic) => {
                        std::iter::once(&dynamic.discriminant)
                            .chain(dynamic.fields.iter().flatten())
                            .collect()
                    }
                    SettingsPageItem::SubPageLink(link) => {
                        texts.push(link.title.to_string());
                        texts.extend(link.description.as_ref().map(ToString::to_string));
                        Vec::new()
                    }
                    SettingsPageItem::ActionLink(link) => {
                        texts.push(link.title.to_string());
                        texts.push(link.button_text.to_string());
                        texts.extend(link.description.as_ref().map(ToString::to_string));
                        Vec::new()
                    }
                };
                for setting in settings {
                    texts.push(setting.title.to_string());
                    texts.push(setting.description.to_string());
                }
            }
        }
        texts
    });

    let schema =
        serde_json::to_value(schemars::schema_for!(SettingsContent)).expect("the schema is JSON");
    let mut values = vec![&schema];
    while let Some(value) = values.pop() {
        match value {
            serde_json::Value::Object(object) => {
                for (key, value) in object {
                    match value.as_str() {
                        Some(text) if key == "description" => texts.push(text.to_string()),
                        _ => values.push(value),
                    }
                }
            }
            serde_json::Value::Array(array) => values.extend(array),
            _ => {}
        }
    }

    texts.extend(
        settings::default_settings()
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("//"))
            .map(str::to_string),
    );

    // As a word of its own it is the name of the app. In paths, action names and quoted
    // values it isn't.
    let naming_upstream = texts
        .iter()
        .filter(|text| {
            text.split(|character: char| {
                character.is_whitespace() || matches!(character, '`' | '(' | ')')
            })
            .any(|word| {
                matches!(
                    word.trim_end_matches(['.', ',', '?', '!']),
                    "Zed" | "Zed's" | "zed"
                )
            })
        })
        .collect::<Vec<_>>();
    assert!(naming_upstream.is_empty(), "{naming_upstream:#?}");
}
