use std::path::PathBuf;
use std::sync::Arc;

use ec4rs::property::IndentSize;
use gpui::App;
use serde_json::{Value, json};
use util::rel_path::{RelPath, rel_path};

use crate::*;

fn arc_path(path: &str) -> Arc<RelPath> {
    Arc::from(RelPath::from_unix_str(path).expect("valid relative path"))
}

#[derive(Debug, PartialEq)]
struct LineLength(u32);

impl Settings for LineLength {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(
            content
                .project
                .all_languages
                .defaults
                .preferred_line_length
                .expect("preferred_line_length default"),
        )
    }
}

#[derive(Debug, PartialEq)]
struct VimMode(bool);

impl Settings for VimMode {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(content.vim_mode.expect("vim_mode default"))
    }
}

#[test]
fn every_shipped_settings_file_parses() {
    for (name, content) in [
        (
            "default semantic token rules",
            default_semantic_token_rules(),
        ),
        ("initial user settings", initial_user_settings_content()),
        (
            "initial project settings",
            initial_project_settings_content(),
        ),
        ("visual test settings", visual_test_settings().into()),
    ] {
        let parsed = parse_json_with_comments::<serde_json::Value>(&content);
        assert!(parsed.is_ok(), "{name}: {parsed:?}");
    }
    KeymapFile::parse(&initial_keymap_content()).expect("initial keymap");
}

#[test]
fn settings_file_order_puts_projects_before_user_global_default() {
    let project = SettingsFile::Project((WorktreeId::from_usize(0), arc_path("a")));
    assert!(project < SettingsFile::User);
    assert!(SettingsFile::User < SettingsFile::Global);
    assert!(SettingsFile::Global < SettingsFile::Default);
    assert!(project < SettingsFile::Default);
}

#[test]
fn settings_file_projects_order_by_worktree_then_reverse_path() {
    let w1_a = SettingsFile::Project((WorktreeId::from_usize(1), arc_path("a")));
    let w1_b = SettingsFile::Project((WorktreeId::from_usize(1), arc_path("b")));
    let w2 = SettingsFile::Project((WorktreeId::from_usize(2), arc_path("a")));
    assert_eq!(w1_a.cmp(&w1_a), std::cmp::Ordering::Equal);
    assert_eq!(w1_b.cmp(&w1_a), std::cmp::Ordering::Less);
    assert_eq!(w1_a.cmp(&w2), std::cmp::Ordering::Less);
}

#[test]
fn local_settings_path_in_worktree_proto_roundtrip() {
    let path = LocalSettingsPath::InWorktree(arc_path("a/b"));
    assert_eq!(path.to_proto(), "a/b");
    assert!(!path.is_outside_worktree());
    assert_eq!(LocalSettingsPath::from_proto("a/b", false).unwrap(), path);
}

#[test]
fn local_settings_path_outside_worktree_proto_roundtrip() {
    let path = LocalSettingsPath::OutsideWorktree(PathBuf::from("/tmp/project").into());
    assert_eq!(path.to_proto(), "/tmp/project");
    assert!(path.is_outside_worktree());
    assert_eq!(
        LocalSettingsPath::from_proto("/tmp/project", true).unwrap(),
        path
    );
}

#[test]
fn local_settings_path_from_proto_rejects_invalid_relative_path() {
    assert!(LocalSettingsPath::from_proto("/absolute/path", false).is_err());
}

#[test]
fn settings_parse_result_reports_parse_failure() {
    let result = SettingsParseResult {
        parse_status: ParseStatus::Failed {
            error: "bad value".into(),
        },
        migration_status: MigrationStatus::NotNeeded,
    };
    assert!(result.requires_user_action());
    assert_eq!(result.parse_error().as_deref(), Some("bad value"));
    let error = result.clone().result().unwrap_err();
    assert!(format!("{error:#}").contains("bad value"));
    assert!(result.ok().is_none());
}

#[test]
fn settings_parse_result_migration_succeeded_requires_action() {
    let result = SettingsParseResult {
        parse_status: ParseStatus::Success,
        migration_status: MigrationStatus::Succeeded,
    };
    assert!(result.requires_user_action());
    assert_eq!(result.parse_error(), None);
    assert_eq!(result.result().unwrap(), true);
}

#[test]
fn settings_parse_result_migration_failure_is_reported() {
    let result = SettingsParseResult {
        parse_status: ParseStatus::Success,
        migration_status: MigrationStatus::Failed {
            error: "migration broke".into(),
        },
    };
    assert!(result.requires_user_action());
    let error = result.result().unwrap_err();
    assert!(format!("{error:#}").contains("migration broke"));
}

#[test]
fn settings_parse_result_unchanged_is_success() {
    let result = SettingsParseResult {
        parse_status: ParseStatus::Unchanged,
        migration_status: MigrationStatus::NotNeeded,
    };
    assert_eq!(result.clone().result().unwrap(), false);
    assert!(!result.requires_user_action());
    assert_eq!(result.parse_error(), None);
}

#[derive(Debug, PartialEq)]
struct NeverRegistered(u32);

impl Settings for NeverRegistered {
    fn from_settings(_content: &SettingsContent) -> Self {
        Self(0)
    }
}

#[gpui::test]
fn settings_store_unregistered_setting_type_does_not_panic(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    // A caller that never registered the type: `try_get` and `get_all_locals`
    // report nothing found, and `override_global` leaves the store unchanged.
    assert_eq!(store.try_get::<NeverRegistered>(None), None);
    assert!(store.get_all_locals::<NeverRegistered>().is_empty());
    store.override_global(NeverRegistered(42));
    assert_eq!(store.try_get::<NeverRegistered>(None), None);
}

#[gpui::test]
fn settings_store_override_global_after_registration(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    store.override_global(LineLength(42));
    assert_eq!(store.get::<LineLength>(None).0, 42);
}

#[gpui::test]
fn settings_store_removing_local_settings_clears_stale_local_values(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let default = store.get::<LineLength>(None).0;
    let worktree = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(arc_path("root"));
    store
        .set_local_settings(
            worktree,
            root.clone(),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 80}"#),
            cx,
        )
        .unwrap();
    let location = SettingsLocation {
        worktree_id: worktree,
        path: rel_path("root/file.rs"),
    };
    assert_eq!(store.get::<LineLength>(Some(location)).0, 80);
    store
        .set_local_settings(worktree, root, LocalSettingsKind::Settings, None, cx)
        .unwrap();
    assert_eq!(store.get::<LineLength>(Some(location)).0, default);
    assert_eq!(store.local_settings(worktree).count(), 0);
}

#[gpui::test]
fn settings_store_removing_parent_local_settings_keeps_child_override(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let default = store.get::<LineLength>(None).0;
    let worktree = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(arc_path("root"));
    let child = LocalSettingsPath::InWorktree(arc_path("root/sub"));
    store
        .set_local_settings(
            worktree,
            root.clone(),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 70}"#),
            cx,
        )
        .unwrap();
    store
        .set_local_settings(
            worktree,
            child,
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 90}"#),
            cx,
        )
        .unwrap();
    let root_file = SettingsLocation {
        worktree_id: worktree,
        path: rel_path("root/file.rs"),
    };
    let child_file = SettingsLocation {
        worktree_id: worktree,
        path: rel_path("root/sub/file.rs"),
    };
    assert_eq!(store.get::<LineLength>(Some(root_file)).0, 70);
    assert_eq!(store.get::<LineLength>(Some(child_file)).0, 90);
    store
        .set_local_settings(worktree, root, LocalSettingsKind::Settings, None, cx)
        .unwrap();
    assert_eq!(store.get::<LineLength>(Some(root_file)).0, default);
    assert_eq!(store.get::<LineLength>(Some(child_file)).0, 90);
    assert_eq!(store.local_settings(worktree).count(), 1);
}

#[gpui::test]
fn settings_store_whitespace_local_settings_removes_existing_entry(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let worktree = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(arc_path("root"));
    store
        .set_local_settings(
            worktree,
            root.clone(),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 80}"#),
            cx,
        )
        .unwrap();
    store
        .set_local_settings(
            worktree,
            root,
            LocalSettingsKind::Settings,
            Some("   \n"),
            cx,
        )
        .unwrap();
    assert_eq!(store.local_settings(worktree).count(), 0);
}

#[gpui::test]
fn settings_store_clear_local_settings_removes_worktree_entries(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let default = store.get::<LineLength>(None).0;
    let worktree = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree,
            LocalSettingsPath::InWorktree(arc_path("root")),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 70}"#),
            cx,
        )
        .unwrap();
    let location = SettingsLocation {
        worktree_id: worktree,
        path: rel_path("root/file.rs"),
    };
    assert_eq!(store.get::<LineLength>(Some(location)).0, 70);
    store.clear_local_settings(worktree, cx).unwrap();
    assert_eq!(store.get::<LineLength>(Some(location)).0, default);
    assert_eq!(store.local_settings(worktree).count(), 0);
}

#[gpui::test]
fn settings_store_invalid_local_settings_reports_error_and_keeps_store_unchanged(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    let worktree = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(arc_path("root"));
    let error = store
        .set_local_settings(
            worktree,
            root,
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": "wide"}"#),
            cx,
        )
        .unwrap_err();
    assert!(matches!(error, InvalidSettingsError::LocalSettings { .. }));
    assert_eq!(store.local_settings(worktree).count(), 0);
    let file = SettingsFile::Project((worktree, arc_path("root")));
    assert!(store.error_for_file(file).is_some());
}

#[gpui::test]
fn settings_store_outside_worktree_zed_settings_are_ignored(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    let worktree = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/tmp/outside").into()),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 70}"#),
            cx,
        )
        .unwrap();
    assert_eq!(store.local_settings(worktree).count(), 0);
}

#[gpui::test]
fn settings_store_editorconfig_local_settings_reach_properties(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    let worktree = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            LocalSettingsKind::Editorconfig,
            Some("root = true\n\n[*]\nindent_size = 2\n"),
            cx,
        )
        .unwrap();
    let props = store
        .editorconfig_store
        .update(cx, |store, _| {
            store.properties(worktree, rel_path("src/main.rs"))
        })
        .expect("properties");
    assert_eq!(props.get::<IndentSize>().ok(), Some(IndentSize::Value(2)));
}

#[gpui::test]
fn settings_store_get_value_from_file_and_up_to_file(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store
        .set_user_settings(r#"{"preferred_line_length": 90}"#, cx)
        .expect("user settings");
    let worktree = WorktreeId::from_usize(1);
    let root = arc_path("root");
    store
        .set_local_settings(
            worktree,
            LocalSettingsPath::InWorktree(root.clone()),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 80}"#),
            cx,
        )
        .unwrap();
    let project_file = SettingsFile::Project((worktree, root));
    let (file, value) = store.get_value_from_file(project_file.clone(), |content| {
        content.project.all_languages.defaults.preferred_line_length
    });
    assert_eq!(file, project_file);
    assert_eq!(value, Some(80));
    let (file, value) = store.get_value_up_to_file(project_file, |content| {
        content.project.all_languages.defaults.preferred_line_length
    });
    assert_eq!(file, SettingsFile::User);
    assert_eq!(value, Some(90));
}

#[gpui::test]
fn settings_store_reports_all_files_in_precedence_order(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("user settings");
    let worktree = WorktreeId::from_usize(1);
    let root = arc_path("root");
    store
        .set_local_settings(
            worktree,
            LocalSettingsPath::InWorktree(root.clone()),
            LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 80}"#),
            cx,
        )
        .unwrap();
    let project_file = SettingsFile::Project((worktree, root));
    assert_eq!(
        store.get_all_files(),
        vec![
            project_file.clone(),
            SettingsFile::User,
            SettingsFile::Default
        ]
    );
    assert!(store.get_content_for_file(project_file).is_some());
    assert!(store.get_content_for_file(SettingsFile::User).is_some());
    assert!(store.get_content_for_file(SettingsFile::Default).is_some());
    assert!(store.get_content_for_file(SettingsFile::Global).is_none());
    assert!(store.raw_user_settings().is_some());
    assert!(store.raw_default_settings().theme.ui_font_size.is_some());
}

#[gpui::test]
fn settings_store_unchanged_user_and_global_settings_report_unchanged(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    assert_eq!(
        store
            .set_user_settings(r#"{"vim_mode": true}"#, cx)
            .parse_status,
        ParseStatus::Success
    );
    assert_eq!(
        store
            .set_user_settings(r#"{"vim_mode": true}"#, cx)
            .parse_status,
        ParseStatus::Unchanged
    );
    assert_eq!(
        store
            .set_global_settings(r#"{"vim_mode": false}"#, cx)
            .parse_status,
        ParseStatus::Success
    );
    assert_eq!(
        store
            .set_global_settings(r#"{"vim_mode": false}"#, cx)
            .parse_status,
        ParseStatus::Unchanged
    );
}

#[gpui::test]
fn settings_store_invalid_user_json_keeps_previous_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<VimMode>();
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("valid user settings");
    let result = store.set_user_settings("{", cx);
    assert!(result.result().is_err());
    assert_eq!(store.get::<VimMode>(None), &VimMode(true));
}

#[gpui::test]
fn settings_store_language_semantic_token_rules_add_and_remove(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    assert!(store.language_semantic_token_rules("Rust").is_none());
    store.set_language_semantic_token_rules("Rust".into(), SemanticTokenRules::default(), cx);
    assert!(store.language_semantic_token_rules("Rust").is_some());
    store.remove_language_semantic_token_rules("Rust", cx);
    assert!(store.language_semantic_token_rules("Rust").is_none());
}

#[gpui::test]
fn settings_store_new_text_for_update_preserves_existing_keys(cx: &mut App) {
    let store = SettingsStore::new(cx, &default_settings());
    let updated = store
        .new_text_for_update(r#"{"vim_mode": true}"#.to_string(), |content| {
            content.editor.cursor_blink = Some(false);
        })
        .expect("update succeeds");
    let parsed: SettingsContent = parse_json_with_comments(&updated).expect("valid updated json");
    assert_eq!(parsed.vim_mode, Some(true));
    assert_eq!(parsed.editor.cursor_blink, Some(false));
}

#[gpui::test]
fn settings_store_platform_override_merges_over_user_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let platform = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    let json = format!(
        r#"{{"preferred_line_length": 70, "{platform}": {{"preferred_line_length": 85}}}}"#
    );
    store.set_user_settings(&json, cx).expect("user settings");
    assert_eq!(store.get::<LineLength>(None).0, 85);
}

#[gpui::test]
fn settings_store_user_setting_reset_to_default(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<VimMode>();
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("user settings parse");
    store
        .set_user_settings(r#"{}"#, cx)
        .expect("empty settings parse");
    assert_eq!(store.get::<VimMode>(None), &VimMode(false));
}

#[gpui::test]
fn settings_store_user_settings_with_comments_parse(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<VimMode>();
    store
        .set_user_settings(
            r#"{
                // enable vim mode
                "vim_mode": true,
            }"#,
            cx,
        )
        .expect("commented settings parse");
    assert_eq!(store.get::<VimMode>(None), &VimMode(true));
}

#[gpui::test]
fn settings_store_invalid_setting_type_is_error(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    assert!(
        store
            .set_user_settings(r#"{"vim_mode": "not a bool"}"#, cx)
            .result()
            .is_err()
    );
}

#[gpui::test]
fn settings_store_local_settings_inherit_from_ancestor(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<LineLength>();
    let worktree_id = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(util::rel_path::rel_path("root").into()),
            crate::LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 90}"#),
            cx,
        )
        .expect("root local settings parse");
    store
        .set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(util::rel_path::rel_path("root/sub").into()),
            crate::LocalSettingsKind::Settings,
            Some(r#"{}"#),
            cx,
        )
        .expect("child local settings parse");
    let location = crate::SettingsLocation {
        worktree_id,
        path: util::rel_path::rel_path("root/sub/file.rs"),
    };
    assert_eq!(store.get::<LineLength>(Some(location)), &LineLength(90));
}

#[gpui::test]
fn settings_store_ignores_removed_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store
        .set_user_settings("{}", cx)
        .result()
        .expect("empty user settings parse");
    let without_removed_settings = store.merged_settings().clone();

    let result = store.set_user_settings(
        r#"{
            "glass": { "tint": 80, "native": true, "blur_radius": 4, "refraction": 12 },
            "islands": {
                "enabled": false,
                "gap": 16,
                "corner_radius": 24,
                "dim_inactive_window": false
            },
            "tool_window_bars": { "show": false, "icon_size": 32, "icon_style": "zed" },
            "tool_window_headers": { "show": false },
            "title_bar": { "show_project_gradient": true },
            "active_pane_modifiers": { "border_size": 4.0 },
            "resize_all_panels_in_dock": ["bottom"],
            "project_panel": { "rounded_selection": false }
        }"#,
        cx,
    );

    assert_eq!(result.parse_status, ParseStatus::Success);
    assert_eq!(result.migration_status, MigrationStatus::NotNeeded);
    assert_eq!(store.merged_settings(), &without_removed_settings);
}

#[gpui::test]
fn settings_store_new_text_for_update_adds_nested_key(cx: &mut App) {
    let store = SettingsStore::new(cx, &test_settings());
    let updated = store
        .new_text_for_update("{}".to_string(), |content| {
            content.title_bar.get_or_insert_default().show_branch_name = Some(true);
        })
        .expect("updated text");
    let value: Value = serde_json::from_str(&updated).expect("valid json");
    assert_eq!(value["title_bar"]["show_branch_name"], json!(true));
}

#[gpui::test]
fn a_broken_settings_file_is_not_rewritten(cx: &mut App) {
    let store = SettingsStore::new(cx, &default_settings());
    for content in ["{", "{ nope"] {
        let result = store.new_text_for_update(content.into(), |content| {
            content.vim_mode = Some(true);
        });
        assert!(result.is_err(), "{content:?}: {result:?}");
    }
}
