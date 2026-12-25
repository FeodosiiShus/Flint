use std::path::PathBuf;
use std::sync::Arc;

use ec4rs::property::IndentSize;
use gpui::{App, px};
use util::rel_path::{RelPath, rel_path};

use crate::*;

fn arc_path(path: &str) -> Arc<RelPath> {
    Arc::from(RelPath::from_unix_str(path).expect("valid relative path"))
}

fn editorconfig_store_with(content: &str) -> EditorconfigStore {
    let mut store = EditorconfigStore::default();
    store
        .set_configs(
            WorktreeId::from_usize(1),
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some(content),
        )
        .expect("valid editorconfig");
    store
}

fn vscode(content: &str) -> SettingsContent {
    VsCodeSettings::from_str(content, VsCodeSettingsSource::VsCode)
        .expect("valid vscode json")
        .settings_content()
}

fn platform_env_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "freebsd"
    }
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
fn local_settings_path_equality_and_hash_distinguish_variants() {
    use std::collections::HashSet;
    let mut set = HashSet::new();
    set.insert(LocalSettingsPath::InWorktree(arc_path("a")));
    set.insert(LocalSettingsPath::OutsideWorktree(
        PathBuf::from("/a").into(),
    ));
    set.insert(LocalSettingsPath::InWorktree(arc_path("a")));
    assert_eq!(set.len(), 2);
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
fn settings_file_clone_and_debug_format() {
    let file = SettingsFile::Project((WorktreeId::from_usize(1), arc_path("root")));
    let cloned = file.clone();
    assert_eq!(file, cloned);
    assert!(format!("{file:?}").contains("Project"));
}

#[test]
fn settings_parse_result_default_is_success_without_migration() {
    let result = SettingsParseResult::default();
    assert_eq!(result.parse_status, ParseStatus::Success);
    assert_eq!(result.migration_status, MigrationStatus::NotNeeded);
    assert!(!result.requires_user_action());
    assert_eq!(result.parse_error(), None);
    assert_eq!(result.clone().result().unwrap(), false);
    assert_eq!(result.ok(), Some(false));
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

#[test]
fn invalid_settings_error_display_messages() {
    let cases = [
        (
            InvalidSettingsError::LocalSettings {
                path: arc_path("a"),
                message: "local".into(),
            },
            "local",
        ),
        (
            InvalidSettingsError::UserSettings {
                message: "user".into(),
            },
            "user",
        ),
        (
            InvalidSettingsError::ServerSettings {
                message: "server".into(),
            },
            "server",
        ),
        (
            InvalidSettingsError::DefaultSettings {
                message: "default".into(),
            },
            "default",
        ),
        (
            InvalidSettingsError::Editorconfig {
                path: LocalSettingsPath::InWorktree(arc_path("a")),
                message: "editor".into(),
            },
            "editor",
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn editorconfig_invalid_ancestor_config_does_not_block_parent_config() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n\n[*]\nindent_size = 4\n"),
        )
        .unwrap();
    assert!(
        store
            .set_configs(
                worktree,
                LocalSettingsPath::InWorktree(arc_path("src")),
                Some("[unterminated\nindent_size = 4\n"),
            )
            .is_err()
    );
    let properties = store.properties(worktree, rel_path("src/main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(4))
    );
}

#[test]
fn editorconfig_internal_root_config_blocks_external_config() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/external").into()),
            Some("[*]\nindent_size = 2\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n\n[*]\nindent_size = 6\n"),
        )
        .unwrap();
    let properties = store.properties(worktree, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(6))
    );
}

#[test]
fn editorconfig_external_root_config_resets_previous_external_properties() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/a").into()),
            Some("[*]\nindent_size = 4\nmax_line_length = 100\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/a/b").into()),
            Some("root = true\n\n[*]\nindent_size = 8\n"),
        )
        .unwrap();
    let properties = store.properties(worktree, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(8))
    );
    assert!(
        properties
            .get_raw_for_key("max_line_length")
            .into_option()
            .is_none()
    );
}

#[test]
fn editorconfig_shared_external_config_survives_one_worktree_removal() {
    let mut store = EditorconfigStore::default();
    let first = WorktreeId::from_usize(1);
    let second = WorktreeId::from_usize(2);
    let external = LocalSettingsPath::OutsideWorktree(PathBuf::from("/external").into());
    for worktree in [first, second] {
        store
            .set_configs(worktree, external.clone(), Some("[*]\nindent_size = 3\n"))
            .unwrap();
    }
    store.remove_for_worktree(first);
    assert!(store.properties(first, rel_path("main.rs")).is_none());
    let properties = store.properties(second, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(3))
    );
    store.remove_for_worktree(second);
    let (worktrees, external_paths, _) = store.test_state();
    assert!(worktrees.is_empty());
    assert!(external_paths.is_empty());
}

#[test]
fn editorconfig_local_editorconfig_settings_lists_external_and_internal() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/ext").into()),
            Some("[*]\nindent_size = 2\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(arc_path("project")),
            Some("[*]\nindent_size = 4\n"),
        )
        .unwrap();
    let entries = store
        .local_editorconfig_settings(worktree)
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|(path, _, _)| path.is_outside_worktree())
    );
    assert!(
        entries
            .iter()
            .any(|(path, _, _)| !path.is_outside_worktree())
    );
}

#[test]
fn editorconfig_repeated_same_config_is_accepted_and_cached_content_matches() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    let path = LocalSettingsPath::InWorktree(arc_path("project"));
    store
        .set_configs(worktree, path.clone(), Some("[*]\nindent_size = 2\n"))
        .unwrap();
    store
        .set_configs(worktree, path, Some("[*]\nindent_size = 2\n"))
        .unwrap();
    let entries = store
        .local_editorconfig_settings(worktree)
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].1, "[*]\nindent_size = 2\n");
}

#[test]
fn editorconfig_remove_missing_config_is_noop() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(arc_path("project")),
            None,
        )
        .unwrap();
    assert!(store.properties(worktree, rel_path("main.rs")).is_none());
}

#[test]
fn editorconfig_invalid_external_config_returns_error_with_path() {
    let mut store = EditorconfigStore::default();
    let error = store
        .set_configs(
            WorktreeId::from_usize(1),
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/ext").into()),
            Some("[unterminated\nindent_size = 4\n"),
        )
        .unwrap_err();
    match error {
        InvalidSettingsError::Editorconfig { path, .. } => assert!(path.is_outside_worktree()),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn editorconfig_root_only_config_yields_some_properties() {
    let store = editorconfig_store_with("root = true\n");
    let properties = store
        .properties(WorktreeId::from_usize(1), rel_path("main.rs"))
        .unwrap();
    assert!(
        properties
            .get_raw_for_key("indent_size")
            .into_option()
            .is_none()
    );
}

#[test]
fn font_weight_content_into_gpui_clamps_to_supported_range() {
    for (input, expected) in [
        (-100.0, 100.0),
        (0.0, 100.0),
        (99.0, 100.0),
        (100.0, 100.0),
        (500.0, 500.0),
        (900.0, 900.0),
        (950.0, 900.0),
        (1000.0, 900.0),
    ] {
        let converted = FontWeightContent(input).into_gpui();
        assert_eq!(converted.0, expected, "input {input}");
    }
}

#[test]
fn font_size_and_pixel_setting_into_gpui_preserve_fractional_pixels() {
    assert_eq!(FontSize(12.5).into_gpui(), px(12.5));
    assert_eq!(PixelSetting(1.25).into_gpui(), px(1.25));
    assert_eq!(FontSize(-2.0).into_gpui(), px(-2.0));
    assert_eq!(PixelSetting(0.0).into_gpui(), px(0.0));
}

#[test]
fn font_style_content_into_gpui_maps_every_variant() {
    assert_eq!(
        FontStyleContent::Normal.into_gpui(),
        gpui::FontStyle::Normal
    );
    assert_eq!(
        FontStyleContent::Italic.into_gpui(),
        gpui::FontStyle::Italic
    );
    assert_eq!(
        FontStyleContent::Oblique.into_gpui(),
        gpui::FontStyle::Oblique
    );
}

#[test]
fn modifiers_content_into_gpui_preserves_flag_combinations() {
    let modifiers = ModifiersContent {
        control: true,
        alt: false,
        shift: true,
        platform: false,
        function: true,
    };
    assert_eq!(
        modifiers.into_gpui(),
        gpui::Modifiers {
            control: true,
            alt: false,
            shift: true,
            platform: false,
            function: true
        }
    );
}

#[test]
fn font_family_name_into_gpui_produces_matching_shared_string() {
    let converted = FontFamilyName("JetBrains Mono".into()).into_gpui();
    assert_eq!(converted.as_ref(), "JetBrains Mono");
}

#[test]
fn base_keymap_content_roundtrips_through_base_keymap() {
    let pairs = [
        (BaseKeymapContent::Zed, BaseKeymap::Zed),
        (BaseKeymapContent::VSCode, BaseKeymap::VSCode),
        (BaseKeymapContent::JetBrains, BaseKeymap::JetBrains),
        (BaseKeymapContent::SublimeText, BaseKeymap::SublimeText),
        (BaseKeymapContent::Atom, BaseKeymap::Atom),
        (BaseKeymapContent::TextMate, BaseKeymap::TextMate),
        (BaseKeymapContent::Emacs, BaseKeymap::Emacs),
        (BaseKeymapContent::Cursor, BaseKeymap::Cursor),
        (BaseKeymapContent::None, BaseKeymap::None),
    ];
    for (content, keymap) in pairs {
        assert_eq!(BaseKeymap::from(content), keymap);
        let roundtripped: BaseKeymapContent = keymap.into();
        assert_eq!(roundtripped, content);
    }
}

#[test]
fn base_keymap_names_are_unique_and_complete() {
    let names = BaseKeymap::names().collect::<Vec<_>>();
    assert_eq!(names.len(), BaseKeymap::OPTIONS.len());
    assert!(names.iter().all(|name| !name.is_empty()));
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len());
}

#[test]
fn base_keymap_default_is_zed() {
    assert_eq!(BaseKeymap::default(), BaseKeymap::Zed);
}

#[test]
fn test_settings_sets_ui_font_fallbacks_in_canonical_key() {
    let content: SettingsContent = parse_json_with_comments(test_settings()).unwrap();
    assert_eq!(content.theme.ui_font_fallbacks, Some(Vec::new()));
    assert_eq!(content.theme.buffer_font_fallbacks, Some(Vec::new()));
    assert_eq!(content.theme.ui_font_size, Some(FontSize(14.0)));
    assert_eq!(content.theme.buffer_font_size, Some(FontSize(14.0)));
}

#[test]
fn test_settings_font_families_are_platform_specific() {
    let content: SettingsContent = parse_json_with_comments(test_settings()).unwrap();
    let expected = if cfg!(target_os = "windows") {
        "Courier New"
    } else {
        "Courier"
    };
    assert_eq!(
        content.theme.ui_font_family.as_ref().map(|f| f.0.as_ref()),
        Some(expected)
    );
    assert_eq!(
        content
            .theme
            .buffer_font_family
            .as_ref()
            .map(|f| f.0.as_ref()),
        Some(expected)
    );
}

#[test]
fn visual_test_settings_sets_ui_and_buffer_fonts_and_fallbacks() {
    let content: SettingsContent = parse_json_with_comments(&visual_test_settings()).unwrap();
    assert_eq!(
        content.theme.ui_font_family.as_ref().map(|f| f.0.as_ref()),
        Some(".SystemUIFont")
    );
    assert_eq!(
        content
            .theme
            .buffer_font_family
            .as_ref()
            .map(|f| f.0.as_ref()),
        Some("Menlo")
    );
    assert_eq!(content.theme.ui_font_fallbacks, Some(Vec::new()));
    assert_eq!(content.theme.buffer_font_fallbacks, Some(Vec::new()));
}

#[test]
fn visual_test_settings_uses_empty_theme_name() {
    let content: SettingsContent = parse_json_with_comments(&visual_test_settings()).unwrap();
    match content.theme.theme {
        Some(settings_content::ThemeSelection::Static(name)) => {
            assert_eq!(name.0.as_ref(), EMPTY_THEME_NAME)
        }
        other => panic!("unexpected theme selection: {other:?}"),
    }
}

#[test]
fn vscode_import_rejects_invalid_root_values() {
    assert!(VsCodeSettings::from_str("[1, 2]", VsCodeSettingsSource::VsCode).is_err());
    assert!(VsCodeSettings::from_str("not json", VsCodeSettingsSource::Cursor).is_err());
}

#[test]
fn vscode_import_workspace_flags() {
    let content = vscode(
        r#"{
            "workbench.editor.restoreViewState": true,
            "workbench.editor.revealIfOpen": false,
            "window.nativeTabs": true,
            "window.titleSeparator": " — "
        }"#,
    );
    assert_eq!(content.workspace.restore_on_file_reopen, Some(true));
    assert_eq!(content.workspace.reveal_if_open, Some(false));
    assert_eq!(content.workspace.use_system_window_tabs, Some(true));
    assert_eq!(
        content.workspace.window_title_separator.as_deref(),
        Some(" — ")
    );
}

#[test]
fn vscode_import_workspace_flags_false_values() {
    let content = vscode(
        r#"{
            "workbench.editor.restoreViewState": false,
            "workbench.editor.revealIfOpen": true,
            "window.nativeTabs": false
        }"#,
    );
    assert_eq!(content.workspace.restore_on_file_reopen, Some(false));
    assert_eq!(content.workspace.reveal_if_open, Some(true));
    assert_eq!(content.workspace.use_system_window_tabs, Some(false));
}

#[test]
fn vscode_import_terminal_env_stringifies_non_string_values() {
    let key = platform_env_key();
    let content = vscode(&format!(
        r#"{{
            "terminal.integrated.env.{key}": {{
                "STR": "value",
                "NUM": 42,
                "FLOAT": 1.5,
                "BOOL": true,
                "NULL": null,
                "ARR": [1, 2],
                "OBJ": {{ "a": 1 }},
                "SUB": "$HOME/bin"
            }}
        }}"#
    ));
    let terminal = content.terminal.expect("terminal settings");
    let env = terminal.project.env.expect("env map");
    assert_eq!(env.get("STR").map(String::as_str), Some("value"));
    assert_eq!(env.get("NUM").map(String::as_str), Some("42"));
    assert_eq!(env.get("FLOAT").map(String::as_str), Some("1.5"));
    assert_eq!(env.get("BOOL").map(String::as_str), Some("true"));
    assert_eq!(env.get("NULL").map(String::as_str), Some("null"));
    assert_eq!(env.get("ARR").map(String::as_str), Some("[1,2]"));
    assert_eq!(env.get("OBJ").map(String::as_str), Some("{\"a\":1}"));
    assert!(!env.contains_key("SUB"));
}

#[test]
fn vscode_import_terminal_env_filters_all_substitution_values() {
    let key = platform_env_key();
    let content = vscode(&format!(
        r#"{{ "terminal.integrated.env.{key}": {{ "A": "$FOO", "B": "plain" }} }}"#
    ));
    let env = content.terminal.unwrap().project.env.unwrap();
    assert_eq!(env.len(), 1);
    assert_eq!(env.get("B").map(String::as_str), Some("plain"));
}

#[test]
fn vscode_import_terminal_env_empty_object_is_preserved_as_some() {
    let key = platform_env_key();
    let content = vscode(&format!(r#"{{ "terminal.integrated.env.{key}": {{}} }}"#));
    let env = content.terminal.expect("terminal").project.env;
    assert!(matches!(env, Some(map) if map.is_empty()));
}

#[test]
fn vscode_import_files_exclude_enabled_patterns() {
    let content = vscode(
        r#"{
            "files.exclude": {
                "**/node_modules": true,
                "**/dist": false,
                "": true,
                "...": true
            }
        }"#,
    );
    let exclusion = content
        .project
        .worktree
        .file_scan_exclusions
        .expect("exclusions");
    assert!(exclusion.0.contains(&"**/node_modules".to_string()));
    assert!(!exclusion.0.contains(&"**/dist".to_string()));
    assert!(!exclusion.0.contains(&String::new()));
    assert_eq!(
        exclusion
            .0
            .iter()
            .filter(|p| *p == SplicingVec::REST)
            .count(),
        1
    );
    assert_eq!(
        exclusion.0.last().map(String::as_str),
        Some(SplicingVec::REST)
    );
}

#[test]
fn vscode_import_files_exclude_all_disabled_is_none() {
    let content = vscode(r#"{ "files.exclude": { "**/dist": false } }"#);
    assert!(content.project.worktree.file_scan_exclusions.is_none());
}

#[test]
fn vscode_import_files_readonly_include_imports_patterns() {
    let content = vscode(r#"{ "files.readonlyInclude": { "**/generated/**": true } }"#);
    let patterns = content.project.worktree.read_only_files.expect("patterns");
    assert!(patterns.0.contains(&"**/generated/**".to_string()));
    assert_eq!(
        patterns.0.last().map(String::as_str),
        Some(SplicingVec::REST)
    );
}

#[test]
fn vscode_import_files_readonly_exclude_disables_include_import() {
    let content = vscode(
        r#"{
            "files.readonlyInclude": { "**/generated/**": true },
            "files.readonlyExclude": { "**/generated/editable.rs": true }
        }"#,
    );
    assert!(content.project.worktree.read_only_files.is_none());
}

#[test]
fn vscode_import_files_readonly_exclude_false_keeps_include() {
    let content = vscode(
        r#"{
            "files.readonlyInclude": { "**/generated/**": true },
            "files.readonlyExclude": { "**/generated/editable.rs": false }
        }"#,
    );
    assert!(content.project.worktree.read_only_files.is_some());
}

#[test]
fn vscode_import_terminal_bell_from_accessibility_signal() {
    let on = vscode(r#"{ "accessibility.signals.terminalBell": { "sound": "on" } }"#);
    assert_eq!(on.terminal.unwrap().bell, Some(TerminalBell::System));
    let off = vscode(r#"{ "accessibility.signals.terminalBell": { "sound": "off" } }"#);
    assert_eq!(off.terminal.unwrap().bell, Some(TerminalBell::Off));
}

#[test]
fn vscode_import_terminal_bell_signal_missing_sound_uses_legacy_setting() {
    let content = vscode(
        r#"{
            "accessibility.signals.terminalBell": {},
            "terminal.integrated.enableBell": "both"
        }"#,
    );
    assert_eq!(content.terminal.unwrap().bell, Some(TerminalBell::System));
}

#[test]
fn vscode_import_cursor_blink_modes() {
    for (value, expected) in [
        ("solid", false),
        ("blink", true),
        ("phase", true),
        ("expand", true),
        ("smooth", true),
    ] {
        let content = vscode(&format!(r#"{{ "editor.cursorBlinking": "{value}" }}"#));
        assert_eq!(content.editor.cursor_blink, Some(expected), "mode {value}");
    }
}

#[test]
fn vscode_import_cursor_blinking_unknown_is_ignored() {
    let content = vscode(r#"{ "editor.cursorBlinking": "wobble" }"#);
    assert_eq!(content.editor.cursor_blink, None);
}

#[test]
fn vscode_import_cursor_style_variants() {
    for (value, expected) in [
        ("block", CursorShape::Block),
        ("block-outline", CursorShape::Hollow),
        ("line", CursorShape::Bar),
        ("line-thin", CursorShape::Bar),
        ("underline", CursorShape::Underline),
        ("underline-thin", CursorShape::Underline),
    ] {
        let content = vscode(&format!(r#"{{ "editor.cursorStyle": "{value}" }}"#));
        assert_eq!(content.editor.cursor_shape, Some(expected), "style {value}");
    }
}

#[test]
fn vscode_import_cursor_style_unknown_is_ignored() {
    let content = vscode(r#"{ "editor.cursorStyle": "beam" }"#);
    assert_eq!(content.editor.cursor_shape, None);
}

#[test]
fn vscode_import_current_line_highlight_modes() {
    for (value, expected) in [
        ("gutter", CurrentLineHighlight::Gutter),
        ("line", CurrentLineHighlight::Line),
        ("all", CurrentLineHighlight::All),
    ] {
        let content = vscode(&format!(r#"{{ "editor.renderLineHighlight": "{value}" }}"#));
        assert_eq!(
            content.editor.current_line_highlight,
            Some(expected),
            "highlight {value}"
        );
    }
}

#[test]
fn vscode_import_reduce_motion_auto_maps_to_system() {
    let content = vscode(r#"{ "workbench.reduceMotion": "auto" }"#);
    assert_eq!(content.reduce_motion, Some(ReduceMotionMode::System));
}

#[test]
fn vscode_import_parameter_hints_enabled() {
    assert_eq!(
        vscode(r#"{ "editor.parameterHints.enabled": true }"#)
            .editor
            .auto_signature_help,
        Some(true)
    );
    assert_eq!(
        vscode(r#"{ "editor.parameterHints.enabled": false }"#)
            .editor
            .auto_signature_help,
        Some(false)
    );
}

#[test]
fn vscode_import_window_title_unclosed_placeholder_is_kept_verbatim() {
    let content = vscode(r#"{ "window.title": "prefix ${projectName" }"#);
    assert_eq!(
        content.workspace.window_title_format.as_deref(),
        Some("prefix ${projectName")
    );
}

#[test]
fn vscode_import_window_title_only_unknown_placeholder_is_ignored() {
    let content = vscode(r#"{ "window.title": "${unknownPlaceholder}" }"#);
    assert_eq!(content.workspace.window_title_format, None);
}

#[test]
fn vscode_import_font_family_with_unclosed_quote_keeps_single_font() {
    let content = vscode(r#"{ "editor.fontFamily": "My 'Font" }"#);
    assert_eq!(
        content
            .theme
            .buffer_font_family
            .as_ref()
            .map(|f| f.0.as_ref()),
        Some("My Font")
    );
}

#[test]
fn vscode_import_ignores_watcher_includes() {
    let content = vscode(r#"{ "files.watcherInclude": ["src/**"] }"#);
    assert!(content.project.worktree.file_scan_inclusions.is_none());
}

#[derive(Debug, PartialEq)]
struct DeepLineLength(u32);

impl Settings for DeepLineLength {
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
struct DeepVimMode(bool);

impl Settings for DeepVimMode {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(content.vim_mode.expect("vim_mode default"))
    }
}

#[gpui::test]
fn settings_store_removing_local_settings_clears_stale_local_values(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<DeepLineLength>();
    let default = store.get::<DeepLineLength>(None).0;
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
    assert_eq!(store.get::<DeepLineLength>(Some(location)).0, 80);
    store
        .set_local_settings(worktree, root, LocalSettingsKind::Settings, None, cx)
        .unwrap();
    assert_eq!(store.get::<DeepLineLength>(Some(location)).0, default);
    assert_eq!(store.local_settings(worktree).count(), 0);
}

#[gpui::test]
fn settings_store_removing_parent_local_settings_keeps_child_override(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<DeepLineLength>();
    let default = store.get::<DeepLineLength>(None).0;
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
    assert_eq!(store.get::<DeepLineLength>(Some(root_file)).0, 70);
    assert_eq!(store.get::<DeepLineLength>(Some(child_file)).0, 90);
    store
        .set_local_settings(worktree, root, LocalSettingsKind::Settings, None, cx)
        .unwrap();
    assert_eq!(store.get::<DeepLineLength>(Some(root_file)).0, default);
    assert_eq!(store.get::<DeepLineLength>(Some(child_file)).0, 90);
    assert_eq!(store.local_settings(worktree).count(), 1);
}

#[gpui::test]
fn settings_store_whitespace_local_settings_removes_existing_entry(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<DeepLineLength>();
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
    store.register_setting::<DeepLineLength>();
    let default = store.get::<DeepLineLength>(None).0;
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
    assert_eq!(store.get::<DeepLineLength>(Some(location)).0, 70);
    store.clear_local_settings(worktree, cx).unwrap();
    assert_eq!(store.get::<DeepLineLength>(Some(location)).0, default);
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
    store.register_setting::<DeepVimMode>();
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("valid user settings");
    let result = store.set_user_settings("{", cx);
    assert!(result.result().is_err());
    assert_eq!(store.get::<DeepVimMode>(None), &DeepVimMode(true));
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
fn settings_store_new_text_for_update_rejects_invalid_json(cx: &mut App) {
    let store = SettingsStore::new(cx, &default_settings());
    assert!(store.new_text_for_update("{".to_string(), |_| {}).is_err());
}

#[gpui::test]
fn settings_store_platform_override_merges_over_user_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<DeepLineLength>();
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
    assert_eq!(store.get::<DeepLineLength>(None).0, 85);
}
