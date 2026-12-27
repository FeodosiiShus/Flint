use std::sync::Arc;

use gpui::{AnyElement, TestAppContext, div};
use util::rel_path::RelPath;

use super::*;
use crate::AnySettingField;
use crate::components::input_field::confirmed_value as input_confirmed_value;

fn rel_path(path: &str) -> Arc<RelPath> {
    Arc::from(RelPath::from_unix_str(path).expect("valid relative path"))
}

fn bool_setting_item(
    title: &'static str,
    json_path: Option<&'static str>,
    files: FileMask,
) -> SettingItem {
    SettingItem {
        title,
        description: "",
        field: Box::new(SettingField::<bool> {
            json_path,
            pick: |content| content.vim_mode.as_ref(),
            write: |content, value, _| content.vim_mode = value,
        }),
        metadata: None,
        files,
    }
}

fn section_page(title: &'static str, items: Vec<SettingsPageItem>) -> SettingsPage {
    SettingsPage {
        title,
        items: items.into_boxed_slice(),
    }
}

fn sub_page_link(
    title: &'static str,
    json_path: Option<&'static str>,
    files: FileMask,
) -> SubPageLink {
    fn render(
        _: &SettingsWindow,
        _: &ScrollHandle,
        _: &mut Window,
        _: &mut Context<SettingsWindow>,
    ) -> AnyElement {
        div().into_any_element()
    }
    SubPageLink {
        title: title.into(),
        r#type: SubPageType::Other,
        description: None,
        search_aliases: &[],
        json_path,
        in_json: true,
        files,
        render,
    }
}

fn install_settings_store(cx: &mut App) {
    let store = settings::SettingsStore::test(cx);
    cx.set_global(store);
}

#[test]
fn file_mask_zero_is_empty_under_all_operations() {
    let empty = FileMask(0);
    assert!(!empty.contains(USER));
    assert!(!empty.contains(PROJECT));
    assert_eq!(format!("{empty:?}"), "FileMask()");
    assert_eq!(empty | empty, empty);
    assert_eq!(empty & USER, empty);
}

#[test]
fn file_mask_bitwise_operations_preserve_expected_bits() {
    let combined = USER | PROJECT;
    assert!(combined.contains(USER));
    assert!(combined.contains(PROJECT));
    assert_eq!(combined & USER, USER);
    assert_eq!(combined & PROJECT, PROJECT);
    assert_eq!(combined | USER, combined);
}

#[test]
fn file_mask_contains_is_disjoint_bit_test() {
    let combined = USER | PROJECT;
    assert!(combined.contains(USER | PROJECT));
    assert!(!USER.contains(PROJECT));
    assert!(!PROJECT.contains(USER));
}

#[test]
fn file_mask_debug_lists_all_extra_bits_as_both_known_masks() {
    let mask = FileMask(0b1111_1111);
    assert_eq!(format!("{mask:?}"), "FileMask(USER | LOCAL)");
}

#[test]
fn settings_ui_file_debug_and_clone_preserve_variant() {
    let user = SettingsUiFile::User;
    assert!(format!("{user:?}").contains("User"));
    assert_eq!(user.clone(), user);
    let project = SettingsUiFile::Project((settings::WorktreeId::from_usize(3), rel_path("root")));
    assert!(format!("{project:?}").contains("Project"));
    assert_eq!(project.clone(), project);
    assert_ne!(user, project);
}

#[test]
fn settings_ui_file_project_paths_compare_by_location() {
    let first = SettingsUiFile::Project((settings::WorktreeId::from_usize(1), rel_path("root")));
    let second = SettingsUiFile::Project((settings::WorktreeId::from_usize(1), rel_path("other")));
    assert_ne!(first, second);
    assert_eq!(
        SettingsUiFile::Project((settings::WorktreeId::from_usize(1), rel_path("root"))),
        first
    );
}

#[test]
fn settings_ui_file_project_mask_is_local_only() {
    let file = SettingsUiFile::Project((settings::WorktreeId::from_usize(1), rel_path("root")));
    let mask = file.mask();
    assert!(mask.contains(PROJECT));
    assert!(!mask.contains(USER));
}

#[test]
fn settings_page_item_debug_formats_all_variants() {
    let setting =
        SettingsPageItem::SettingItem(bool_setting_item("Setting", Some("vim_mode"), USER));
    assert_eq!(format!("{setting:?}"), "SettingItem(Setting)");
    let sub_page = SettingsPageItem::SubPageLink(sub_page_link(
        "Sub Page",
        Some("languages.Foo"),
        USER | PROJECT,
    ));
    assert_eq!(format!("{sub_page:?}"), "SubPageLink(Sub Page)");
    let action = SettingsPageItem::ActionLink(ActionLink {
        title: "Action".into(),
        description: None,
        button_text: "Run".into(),
        on_click: Arc::new(|_, _, _| {}),
        files: USER,
    });
    assert_eq!(format!("{action:?}"), "ActionLink(Action)");
}

#[test]
fn settings_page_item_header_text_is_none_for_links_and_settings() {
    let setting =
        SettingsPageItem::SettingItem(bool_setting_item("Setting", Some("vim_mode"), USER));
    assert_eq!(setting.header_text(), None);
    let sub_page = SettingsPageItem::SubPageLink(sub_page_link("Page", None, USER));
    assert_eq!(sub_page.header_text(), None);
}

#[test]
fn settings_page_item_equality_compares_titles_for_action_links() {
    let first = SettingsPageItem::ActionLink(ActionLink {
        title: "Clear".into(),
        description: Some("one".into()),
        button_text: "A".into(),
        on_click: Arc::new(|_, _, _| {}),
        files: USER,
    });
    let second = SettingsPageItem::ActionLink(ActionLink {
        title: "Clear".into(),
        description: Some("two".into()),
        button_text: "B".into(),
        on_click: Arc::new(|_, _, _| {}),
        files: USER,
    });
    assert_eq!(first, second);
}

#[test]
fn settings_page_item_equality_distinguishes_section_headers() {
    assert_eq!(
        SettingsPageItem::SectionHeader("A"),
        SettingsPageItem::SectionHeader("A")
    );
    assert_ne!(
        SettingsPageItem::SectionHeader("A"),
        SettingsPageItem::SectionHeader("B")
    );
}

#[gpui::test]
fn settings_window_test_has_expected_initial_state(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        assert_eq!(settings_window.current_file, SettingsUiFile::User);
        assert_eq!(settings_window.pages.len(), 1);
        assert_eq!(settings_window.pages[0].title, "Test");
        assert!(settings_window.pages[0].items.is_empty());
        assert!(settings_window.navbar_entries.is_empty());
        assert!(settings_window.sub_page_stack.is_empty());
        assert!(!settings_window.has_query);
        assert!(settings_window.filter_table.is_empty());
        assert_eq!(settings_window.current_page_index(), 0);
        assert_eq!(settings_window.current_page().title, "Test");
    });
}

#[gpui::test]
fn settings_window_build_navbar_creates_roots_and_section_entries(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, cx| {
        settings_window.pages = vec![
            section_page(
                "General",
                vec![
                    SettingsPageItem::SectionHeader("Section A"),
                    SettingsPageItem::SectionHeader("Section B"),
                ],
            ),
            section_page(
                "Editor",
                vec![SettingsPageItem::SectionHeader("Editor Section")],
            ),
        ];
        settings_window.build_navbar(cx);
        let entries = &settings_window.navbar_entries;
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].title, "General");
        assert!(entries[0].is_root);
        assert_eq!(entries[0].page_index, 0);
        assert_eq!(entries[0].item_index, None);
        assert_eq!(entries[1].title, "Section A");
        assert!(!entries[1].is_root);
        assert_eq!(entries[1].item_index, Some(0));
        assert_eq!(entries[2].title, "Section B");
        assert_eq!(entries[2].item_index, Some(1));
        assert_eq!(entries[3].title, "Editor");
        assert!(entries[3].is_root);
        assert_eq!(entries[3].page_index, 1);
        assert_eq!(entries[4].title, "Editor Section");
    });
}

#[gpui::test]
fn settings_window_toggle_navbar_entry_only_toggles_roots(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![SettingsPageItem::SectionHeader("Section")],
        )];
        settings_window.build_navbar(cx);
        settings_window.build_filter_table();
        settings_window.navbar_entry = 0;
        settings_window.toggle_navbar_entry(1);
        assert!(!settings_window.navbar_entries[1].expanded);
        assert_eq!(settings_window.navbar_entry, 0);
        settings_window.toggle_navbar_entry(0);
        assert!(settings_window.navbar_entries[0].expanded);
        assert_eq!(settings_window.navbar_entry, 0);
        settings_window.toggle_navbar_entry(0);
        assert!(!settings_window.navbar_entries[0].expanded);
    });
}

#[gpui::test]
fn settings_window_visible_navbar_entries_hides_children_when_collapsed(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, cx| {
        settings_window.pages = vec![
            section_page("General", vec![SettingsPageItem::SectionHeader("Section")]),
            section_page("Editor", vec![]),
        ];
        settings_window.build_navbar(cx);
        settings_window.build_filter_table();
        let visible = settings_window
            .visible_navbar_entries()
            .map(|(_, entry)| entry.title)
            .collect::<Vec<_>>();
        assert_eq!(visible, vec!["General", "Editor"]);
        settings_window.navbar_entries[0].expanded = true;
        let visible = settings_window
            .visible_navbar_entries()
            .map(|(_, entry)| entry.title)
            .collect::<Vec<_>>();
        assert_eq!(visible, vec!["General", "Section", "Editor"]);
    });
}

#[gpui::test]
fn settings_window_visible_navbar_entries_shows_children_while_searching(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![SettingsPageItem::SectionHeader("Section")],
        )];
        settings_window.build_navbar(cx);
        settings_window.build_filter_table();
        settings_window.has_query = true;
        let visible = settings_window
            .visible_navbar_entries()
            .map(|(_, entry)| entry.title)
            .collect::<Vec<_>>();
        assert_eq!(visible, vec!["General", "Section"]);
    });
}

#[gpui::test]
fn settings_window_filter_matches_to_file_filters_project_items_for_user(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![
                SettingsPageItem::SectionHeader("User"),
                SettingsPageItem::SettingItem(bool_setting_item(
                    "User Setting",
                    Some("vim_mode"),
                    USER,
                )),
                SettingsPageItem::SectionHeader("Local"),
                SettingsPageItem::SettingItem(bool_setting_item("Local Setting", None, PROJECT)),
            ],
        )];
        settings_window.build_filter_table();
        settings_window.current_file = SettingsUiFile::User;
        settings_window.filter_matches_to_file();
        assert_eq!(
            settings_window.filter_table[0],
            vec![true, true, false, false]
        );
    });
}

#[gpui::test]
fn settings_window_filter_matches_to_file_filters_user_items_for_project(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![
                SettingsPageItem::SectionHeader("User"),
                SettingsPageItem::SettingItem(bool_setting_item(
                    "User Setting",
                    Some("vim_mode"),
                    USER,
                )),
                SettingsPageItem::SectionHeader("Local"),
                SettingsPageItem::SettingItem(bool_setting_item("Local Setting", None, PROJECT)),
            ],
        )];
        settings_window.build_filter_table();
        settings_window.current_file =
            SettingsUiFile::Project((settings::WorktreeId::from_usize(1), rel_path("root")));
        settings_window.filter_matches_to_file();
        assert_eq!(
            settings_window.filter_table[0],
            vec![false, false, true, true]
        );
    });
}

#[gpui::test]
fn settings_window_filter_matches_to_file_marks_empty_section_header_hidden(
    cx: &mut TestAppContext,
) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![
                SettingsPageItem::SectionHeader("Empty"),
                SettingsPageItem::SettingItem(bool_setting_item("Local Setting", None, PROJECT)),
            ],
        )];
        settings_window.build_filter_table();
        settings_window.current_file = SettingsUiFile::User;
        settings_window.filter_matches_to_file();
        assert_eq!(settings_window.filter_table[0], vec![false, false]);
    });
}

#[gpui::test]
fn settings_window_filter_by_json_path_matches_segment_prefix(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![
                SettingsPageItem::SettingItem(bool_setting_item("Vim", Some("vim_mode"), USER)),
                SettingsPageItem::SettingItem(bool_setting_item(
                    "Cursor",
                    Some("editor.cursor_blink"),
                    USER,
                )),
            ],
        )];
        settings_window.build_filter_table();
        settings_window.build_search_index();
        assert_eq!(settings_window.filter_by_json_path("#vim_mode").len(), 1);
        assert_eq!(settings_window.filter_by_json_path("#editor").len(), 1);
        assert_eq!(
            settings_window
                .filter_by_json_path("#editor.cursor_blink")
                .len(),
            1
        );
        assert!(settings_window.filter_by_json_path("#vim").is_empty());
    });
}

#[gpui::test]
fn settings_window_filter_by_json_path_requires_hash_prefix(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        settings_window.pages = vec![section_page(
            "General",
            vec![SettingsPageItem::SettingItem(bool_setting_item(
                "Vim",
                Some("vim_mode"),
                USER,
            ))],
        )];
        settings_window.build_search_index();
        assert!(settings_window.filter_by_json_path("vim_mode").is_empty());
        assert!(settings_window.filter_by_json_path("#nothing").is_empty());
    });
}

#[gpui::test]
fn settings_window_filter_by_json_path_without_index_is_empty(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        assert!(settings_window.filter_by_json_path("#vim_mode").is_empty());
    });
}

#[gpui::test]
fn settings_window_navbar_navigation_helpers_use_entries(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, cx| {
        settings_window.pages = vec![
            section_page("A", vec![]),
            section_page("B", vec![]),
            section_page("C", vec![]),
        ];
        settings_window.build_navbar(cx);
        settings_window.navbar_entry = 2;
        assert_eq!(settings_window.current_page_index(), 2);
        assert_eq!(settings_window.current_page().title, "C");
        assert!(settings_window.is_navbar_entry_selected(2));
        assert!(!settings_window.is_navbar_entry_selected(0));
        assert_eq!(settings_window.root_entry_containing(2), 2);
        assert_eq!(settings_window.root_entry_containing(0), 0);
    });
}

#[gpui::test]
fn settings_window_sub_page_file_mask_intersects_stack(cx: &mut TestAppContext) {
    let (settings_window, cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        SettingsWindow::test(window, cx)
    });
    settings_window.update(cx, |settings_window, _cx| {
        assert_eq!(settings_window.sub_page_file_mask(), USER | PROJECT);
        settings_window.sub_page_stack.push(SubPage::new(
            sub_page_link("User", None, USER),
            "Header".into(),
        ));
        assert_eq!(settings_window.sub_page_file_mask(), USER);
        settings_window.sub_page_stack.push(SubPage::new(
            sub_page_link("Project", None, USER | PROJECT),
            "Header".into(),
        ));
        assert_eq!(settings_window.sub_page_file_mask(), USER);
        settings_window.sub_page_stack.push(SubPage::new(
            sub_page_link("Project Only", None, PROJECT),
            "Header".into(),
        ));
        assert_eq!(settings_window.sub_page_file_mask(), FileMask(0));
    });
}

#[gpui::test]
fn settings_window_test_methods_can_be_reset_to_initial_state(cx: &mut TestAppContext) {
    let (_settings_window, _cx) = cx.add_window_view(|window, cx| {
        crate::test::register_settings(cx);
        let mut settings_window = SettingsWindow::test(window, cx);
        settings_window.has_query = true;
        settings_window.last_copied_link_path = Some("vim_mode");
        assert!(settings_window.has_query);
        let fresh = SettingsWindow::test(window, cx);
        assert!(!fresh.has_query);
        assert_eq!(fresh.last_copied_link_path, None);
        settings_window
    });
}

#[gpui::test]
fn setting_field_reports_default_file_before_override(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    window.update(|_window, cx| {
        crate::test::register_settings(cx);
        install_settings_store(cx);
        let field = Box::new(SettingField::<bool> {
            json_path: Some("vim_mode"),
            pick: |content| content.vim_mode.as_ref(),
            write: |content, value, _| content.vim_mode = value,
        });
        let (file, found) = field.file_set_in(SettingsUiFile::User, cx);
        assert_eq!(file, settings::SettingsFile::Default);
        assert!(found);
        assert_eq!(field.json_path(), Some("vim_mode"));
    });
}

#[gpui::test]
fn setting_field_reports_user_file_and_reset_when_overridden(cx: &mut TestAppContext) {
    use gpui::BorrowAppContext as _;
    let window = cx.add_empty_window();
    window.update(|_window, cx| {
        crate::test::register_settings(cx);
        install_settings_store(cx);
        let field = Box::new(SettingField::<bool> {
            json_path: Some("vim_mode"),
            pick: |content| content.vim_mode.as_ref(),
            write: |content, value, _| content.vim_mode = value,
        });
        cx.update_global::<settings::SettingsStore, _>(|store, cx| {
            store
                .set_user_settings(r#"{"vim_mode": true}"#, cx)
                .expect("user settings");
        });
        let (file, found) = field.file_set_in(SettingsUiFile::User, cx);
        assert_eq!(file, settings::SettingsFile::User);
        assert!(found);
        assert!(
            field
                .reset_to_default_fn(&SettingsUiFile::User, &file, cx)
                .is_some()
        );
    });
}

#[gpui::test]
fn setting_field_reset_is_hidden_when_value_matches_default(cx: &mut TestAppContext) {
    use gpui::BorrowAppContext as _;
    let window = cx.add_empty_window();
    window.update(|_window, cx| {
        crate::test::register_settings(cx);
        install_settings_store(cx);
        let field = Box::new(SettingField::<bool> {
            json_path: Some("vim_mode"),
            pick: |content| content.vim_mode.as_ref(),
            write: |content, value, _| content.vim_mode = value,
        });
        cx.update_global::<settings::SettingsStore, _>(|store, cx| {
            store
                .set_user_settings(r#"{"vim_mode": false}"#, cx)
                .expect("user settings");
        });
        let (file, found) = field.file_set_in(SettingsUiFile::User, cx);
        assert_eq!(file, settings::SettingsFile::User);
        assert!(found);
        assert!(
            field
                .reset_to_default_fn(&SettingsUiFile::User, &file, cx)
                .is_none()
        );
    });
}

#[gpui::test]
fn setting_field_file_set_in_project_local_override(cx: &mut TestAppContext) {
    use gpui::BorrowAppContext as _;
    let window = cx.add_empty_window();
    window.update(|_window, cx| {
        crate::test::register_settings(cx);
        install_settings_store(cx);
        let field = Box::new(SettingField::<std::num::NonZeroU32> {
            json_path: Some("tab_size"),
            pick: |content| content.project.all_languages.defaults.tab_size.as_ref(),
            write: |content, value, _| content.project.all_languages.defaults.tab_size = value,
        });
        let worktree = settings::WorktreeId::from_usize(1);
        let root = rel_path("root");
        cx.update_global::<settings::SettingsStore, _>(|store, cx| {
            store
                .set_local_settings(
                    worktree,
                    settings::LocalSettingsPath::InWorktree(root.clone()),
                    settings::LocalSettingsKind::Settings,
                    Some(r#"{"tab_size": 2}"#),
                    cx,
                )
                .expect("local settings");
        });
        let project_file = SettingsUiFile::Project((worktree, root));
        let (file, found) = field.file_set_in(project_file.clone(), cx);
        assert_eq!(
            file,
            settings::SettingsFile::Project((
                settings::WorktreeId::from_usize(1),
                Arc::from(RelPath::from_unix_str("root").unwrap())
            ))
        );
        assert!(found);
        assert!(
            field
                .reset_to_default_fn(&project_file, &file, cx)
                .is_some()
        );
    });
}

#[gpui::test]
fn settings_window_exposes_unimplemented_field_unreachable_writer(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    window.update(|_window, cx| {
        crate::test::register_settings(cx);
        install_settings_store(cx);
        let field = SettingField::<bool> {
            json_path: Some("vim_mode"),
            pick: |content| content.vim_mode.as_ref(),
            write: |content, value, _| content.vim_mode = value,
        };
        let unimplemented = field.unimplemented();
        assert_eq!(unimplemented.json_path(), Some("vim_mode"));
        assert_eq!(
            unimplemented.type_name(),
            std::any::type_name::<UnimplementedSettingField>()
        );
    });
}

#[test]
fn input_confirmed_value_normalizes_empty() {
    assert_eq!(input_confirmed_value(String::new()), None);
    assert_eq!(
        input_confirmed_value("hello".to_string()),
        Some("hello".to_string())
    );
}

struct KeepFileHistoryRow;

impl Render for KeepFileHistoryRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = SettingField::<bool> {
            json_path: Some("keep_file_history"),
            pick: |content| content.keep_file_history.as_ref(),
            write: |content, value, _| content.keep_file_history = value,
        };
        let shown = crate::page_data::settings_data(cx)
            .iter()
            .flat_map(|page| page.items.iter())
            .any(|item| {
                matches!(item, SettingsPageItem::SettingItem(setting)
                    if setting.field.json_path() == field.json_path)
            });
        assert!(shown, "the window lists the setting");
        div().size_full().child(render_checkbox(
            field,
            SettingsUiFile::User,
            None,
            "Keep File History",
            "",
            window,
            cx,
        ))
    }
}

#[gpui::test]
async fn clicking_keep_file_history_switches_it_off(cx: &mut TestAppContext) {
    let fs = fs::FakeFs::new(cx.executor());
    fs::Fs::create_dir(fs.as_ref(), paths::config_dir())
        .await
        .expect("a directory");
    cx.update(|cx| {
        crate::test::register_settings(cx);
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state, cx);
        <dyn fs::Fs>::set_global(fs.clone(), cx);
    });
    let (_row, cx) = cx.add_window_view(|_, _| KeepFileHistoryRow);
    cx.run_until_parked();

    cx.simulate_click(gpui::point(px(8.), px(8.)), gpui::Modifiers::none());
    cx.run_until_parked();

    let written = fs::Fs::load(fs.as_ref(), paths::settings_file())
        .await
        .expect("the settings are written");
    assert!(
        written.contains("\"keep_file_history\": false"),
        "{written}"
    );
}
