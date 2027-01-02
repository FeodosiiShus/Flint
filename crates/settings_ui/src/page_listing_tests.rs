use super::*;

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

#[test]
fn no_page_lists_a_setting_twice() {
    for page in [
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
    ] {
        assert_no_duplicate_json_paths(&page);
    }
}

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

#[test]
fn concat_sections_tolerates_sections_growing_between_passes() {
    let mut calls = 0;
    let mut section = || {
        calls += 1;
        if calls == 2 {
            vec!["Раздел", "😀"]
        } else {
            vec!["Раздел"]
        }
    };

    let sections = concat_sections!(section());

    assert_eq!(sections.as_ref(), &["Раздел", "😀"][..]);
}
