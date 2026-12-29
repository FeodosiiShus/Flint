use super::*;
use serde_json::{Value, json};

type Migration = fn(&mut Value) -> Result<()>;

#[test]
fn a_value_that_cannot_be_migrated_is_reported_with_its_place() {
    let cases: [(Migration, Value, &str); 9] = [
        (
            migrations::m_2025_01_27::make_auto_indent_an_enum,
            json!({"languages": {"Rust": {"auto_indent": 2}}}),
            "Expected auto_indent to be",
        ),
        (
            migrations::m_2025_10_02::remove_formatters_on_save,
            json!({"languages": {"Rust": {"format_on_save": "a", "formatter": "b"}}}),
            "languages.Rust.format_on_save",
        ),
        (
            migrations::m_2025_10_16::restore_code_actions_on_format,
            json!({"macos": {"code_actions_on_format": true, "formatter": {"code_action": "a"}}}),
            "macos.code_actions_on_format",
        ),
        (
            migrations::m_2025_10_16::restore_code_actions_on_format,
            json!({"profiles": {"work": {"formatter": {"code_action": 42}}}}),
            "profiles.work.formatter",
        ),
        (
            migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum,
            json!({"file_finder": true}),
            "Expected file_finder to be an object",
        ),
        (
            migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum,
            json!({"file_finder": {"include_ignored": "everything"}}),
            "Expected include_ignored to be",
        ),
        (
            migrations::m_2025_10_21::make_relative_line_numbers_an_enum,
            json!({"relative_line_numbers": "sometimes"}),
            "Expected relative_line_numbers to be",
        ),
        (
            migrations::m_2026_02_04::migrate_tool_permission_defaults,
            json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": []}}),
            "agent.tool_permissions should be an object",
        ),
        (
            migrations::m_2026_03_30::make_play_sound_when_agent_done_an_enum,
            json!({"agent": {"play_sound_when_agent_done": "sometimes"}}),
            "Expected play_sound_when_agent_done to be",
        ),
    ];
    for (migration, mut value, reason) in cases {
        let input = value.to_string();
        let error = migration(&mut value).map_err(|error| error.to_string());
        assert!(
            matches!(&error, Err(message) if message.contains(reason)),
            "{input}: {error:?}"
        );
    }
}

#[test]
fn unusual_values_are_migrated_or_left_to_the_user() {
    let cases: [(Migration, Value, Value); 8] = [
        (
            migrations::m_2025_01_27::make_auto_indent_an_enum,
            json!({"auto_indent": "preserve_indent"}),
            json!({"auto_indent": "preserve_indent"}),
        ),
        (
            migrations::m_2025_10_01::flatten_code_actions_formatters,
            json!({"formatter": ["prettier", {"code_actions": {"a": "yes", "b": false}}, 5]}),
            json!({"formatter": ["prettier", {"code_action": "a"}, 5]}),
        ),
        (
            migrations::m_2025_10_02::remove_formatters_on_save,
            json!({"format_on_save": "modifications_if_available"}),
            json!({"format_on_save": "modifications_if_available"}),
        ),
        (
            migrations::m_2025_10_16::restore_code_actions_on_format,
            json!({"formatter": {"code_action": "a"}, "code_actions_on_format": {"a": false, "b": true}}),
            json!({"formatter": [], "code_actions_on_format": {"a": true, "b": true}}),
        ),
        (
            migrations::m_2025_10_16::restore_code_actions_on_format,
            json!({"formatter": [{"code_action": "a"}, "prettier"]}),
            json!({"formatter": [{"code_action": "a"}, "prettier"]}),
        ),
        (
            migrations::m_2026_02_04::migrate_tool_permission_defaults,
            json!({"agent": {"always_allow_tool_actions": "yes"}}),
            json!({"agent": {"always_allow_tool_actions": "yes"}}),
        ),
        (
            migrations::m_2026_02_25::migrate_builtin_agent_servers_to_registry,
            json!({"agent_servers": {"gemini": {"env": {}, "default_model": [], "default_mode": null}}}),
            json!({"agent_servers": {"gemini": {"type": "registry"}}}),
        ),
        (
            migrations::m_2026_04_01::restructure_profiles_with_settings_key,
            json!({"profiles": {"a": {"base": "default", "tab_size": 4}}}),
            json!({"profiles": {"a": {"base": "default", "tab_size": 4}}}),
        ),
    ];
    for (migration, mut value, expected) in cases {
        let input = value.to_string();
        let result = migration(&mut value);
        assert!(result.is_ok(), "{input}: {result:?}");
        assert_eq!(value, expected, "{input}");
    }
}

#[test]
fn an_empty_or_unfinished_file_is_not_rewritten() {
    for text in ["", " \n\t "] {
        assert!(matches!(migrate_settings(text), Ok(None)), "{text:?}");
        assert!(matches!(migrate_keymap(text), Ok(None)), "{text:?}");
    }
    assert!(migrate_settings("{").is_err());
    assert!(matches!(migrate_keymap("[{"), Ok(None)));
}

#[test]
fn migrated_settings_are_not_migrated_again() {
    let legacy = r#"{
        "auto_indent": true,
        "file_finder": {"include_ignored": true},
        "relative_line_numbers": false,
        "format_on_save": "prettier",
        "agent": {"always_allow_tool_actions": true},
        "agent_servers": {"claude": {}},
        "project_panel": {"folder_icons": true},
        "gutter": {"git_gutter_width": 10},
        "markdown_preview_font_size": 14,
        "profiles": {"work": {"tab_size": 2}}
    }"#;
    let migrated = migrate_settings(legacy)
        .expect("the settings can be migrated")
        .expect("the settings are outdated");
    let again = migrate_settings(&migrated);
    assert!(matches!(again, Ok(None)), "{migrated}\n{again:?}");
}

#[test]
fn a_default_mode_is_renamed_to_default_unless_a_default_is_set() {
    let mut settings = json!({"agent": {"tool_permissions": {
        "default_mode": "deny",
        "tools": {
            "terminal": {"default_mode": "confirm"},
            "edit_file": {"default_mode": "allow", "default": "confirm"}
        }
    }}});
    migrations::m_2026_02_04::migrate_tool_permission_defaults(&mut settings)
        .expect("the settings are migrated");
    assert_eq!(
        settings,
        json!({"agent": {"tool_permissions": {
            "default": "deny",
            "tools": {
                "terminal": {"default": "confirm"},
                "edit_file": {"default": "confirm"}
            }
        }}})
    );
}
