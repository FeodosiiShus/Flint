use super::*;
use serde_json::{Value, json};

const EDIT_PREDICTION_TEST_PATTERNS: MigrationPatterns = &[(
    SETTINGS_NESTED_KEY_VALUE_PATTERN,
    migrations::m_2025_01_29::replace_edit_prediction_provider_setting,
)];

macro_rules! value_cases {
    ($func:path, $($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let mut value: Value = $input;
                $func(&mut value).expect("migration should succeed");
                assert_eq!(value, $expected);
            }
        )*
    };
}

macro_rules! error_cases {
    ($func:path, $($name:ident: $input:expr => $needle:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let mut value: Value = $input;
                let error = $func(&mut value).expect_err("migration should fail");
                let message = error.to_string();
                assert!(message.contains($needle), "unexpected error: {message}");
            }
        )*
    };
}

value_cases!(
    migrations::m_2025_01_27::make_auto_indent_an_enum,
    auto_indent_true_becomes_syntax_aware: json!({"auto_indent": true}) => json!({"auto_indent": "syntax_aware"}),
    auto_indent_false_becomes_none: json!({"auto_indent": false}) => json!({"auto_indent": "none"}),
    auto_indent_syntax_aware_unchanged: json!({"auto_indent": "syntax_aware"}) => json!({"auto_indent": "syntax_aware"}),
    auto_indent_preserve_indent_unchanged: json!({"auto_indent": "preserve_indent"}) => json!({"auto_indent": "preserve_indent"}),
    auto_indent_none_unchanged: json!({"auto_indent": "none"}) => json!({"auto_indent": "none"}),
    auto_indent_missing_key_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    auto_indent_nested_language_true: json!({"languages": {"Rust": {"auto_indent": true}}}) => json!({"languages": {"Rust": {"auto_indent": "syntax_aware"}}}),
    auto_indent_nested_language_false: json!({"languages": {"Python": {"auto_indent": false}}}) => json!({"languages": {"Python": {"auto_indent": "none"}}}),
    auto_indent_multiple_languages: json!({"languages": {"Rust": {"auto_indent": true}, "Go": {"auto_indent": false}}}) => json!({"languages": {"Rust": {"auto_indent": "syntax_aware"}, "Go": {"auto_indent": "none"}}}),
    auto_indent_root_and_language: json!({"auto_indent": true, "languages": {"Rust": {"auto_indent": false}}}) => json!({"auto_indent": "syntax_aware", "languages": {"Rust": {"auto_indent": "none"}}}),
    auto_indent_platform_override: json!({"macos": {"auto_indent": true}}) => json!({"macos": {"auto_indent": "syntax_aware"}}),
    auto_indent_linux_override: json!({"linux": {"auto_indent": false}}) => json!({"linux": {"auto_indent": "none"}}),
    auto_indent_windows_override: json!({"windows": {"auto_indent": true}}) => json!({"windows": {"auto_indent": "syntax_aware"}}),
    auto_indent_stable_override: json!({"stable": {"auto_indent": true}}) => json!({"stable": {"auto_indent": "syntax_aware"}}),
    auto_indent_preview_override: json!({"preview": {"auto_indent": false}}) => json!({"preview": {"auto_indent": "none"}}),
    auto_indent_nightly_override: json!({"nightly": {"auto_indent": true}}) => json!({"nightly": {"auto_indent": "syntax_aware"}}),
    auto_indent_dev_override: json!({"dev": {"auto_indent": false}}) => json!({"dev": {"auto_indent": "none"}}),
    auto_indent_profile: json!({"profiles": {"work": {"auto_indent": true}}}) => json!({"profiles": {"work": {"auto_indent": "syntax_aware"}}}),
    auto_indent_profile_with_settings_key: json!({"profiles": {"work": {"settings": {"auto_indent": false}}}}) => json!({"profiles": {"work": {"settings": {"auto_indent": "none"}}}}),
    auto_indent_profile_language: json!({"profiles": {"work": {"settings": {"languages": {"Rust": {"auto_indent": true}}}}}}) => json!({"profiles": {"work": {"settings": {"languages": {"Rust": {"auto_indent": "syntax_aware"}}}}}}),
    auto_indent_non_object_root_unchanged: json!(["auto_indent"]) => json!(["auto_indent"]),
    auto_indent_null_unchanged: json!(null) => json!(null),
    auto_indent_languages_not_object_unchanged: json!({"languages": ["Rust"]}) => json!({"languages": ["Rust"]}),
    auto_indent_language_not_object_unchanged: json!({"languages": {"Rust": true}}) => json!({"languages": {"Rust": true}}),
);

error_cases!(
    migrations::m_2025_01_27::make_auto_indent_an_enum,
    auto_indent_invalid_string_errors: json!({"auto_indent": "bogus"}) => "Expected auto_indent to be a boolean or valid enum value",
    auto_indent_number_errors: json!({"auto_indent": 1}) => "Expected auto_indent to be a boolean or valid enum value",
    auto_indent_null_errors: json!({"auto_indent": null}) => "Expected auto_indent to be a boolean or valid enum value",
    auto_indent_array_errors: json!({"auto_indent": [true]}) => "Expected auto_indent to be a boolean or valid enum value",
    auto_indent_nested_language_errors: json!({"languages": {"Rust": {"auto_indent": 2}}}) => "Expected auto_indent to be a boolean or valid enum value",
    auto_indent_override_errors: json!({"macos": {"auto_indent": "invalid"}}) => "Expected auto_indent to be a boolean or valid enum value",
);

value_cases!(
    migrations::m_2025_10_01::flatten_code_actions_formatters,
    flatten_array_single_code_action: json!({"formatter": [{"code_actions": {"organize_imports": true}}]}) => json!({"formatter": [{"code_action": "organize_imports"}]}),
    flatten_array_multiple_code_actions: json!({"formatter": [{"code_actions": {"organize_imports": true, "fix_all": true}}]}) => json!({"formatter": [{"code_action": "organize_imports"}, {"code_action": "fix_all"}]}),
    flatten_array_disabled_code_action_skipped: json!({"formatter": [{"code_actions": {"organize_imports": false}}]}) => json!({"formatter": []}),
    flatten_array_mixed_enabled_disabled: json!({"formatter": [{"code_actions": {"a": true, "b": false, "c": true}}]}) => json!({"formatter": [{"code_action": "a"}, {"code_action": "c"}]}),
    flatten_array_non_bool_code_action_enabled: json!({"formatter": [{"code_actions": {"a": "yes"}}]}) => json!({"formatter": [{"code_action": "a"}]}),
    flatten_array_preserves_non_action_entries: json!({"formatter": ["prettier", {"code_actions": {"a": true}}, 5]}) => json!({"formatter": ["prettier", {"code_action": "a"}, 5]}),
    flatten_array_no_code_actions_unchanged: json!({"formatter": [{"external": {"command": "rustfmt"}}]}) => json!({"formatter": [{"external": {"command": "rustfmt"}}]}),
    flatten_empty_array_unchanged: json!({"formatter": []}) => json!({"formatter": []}),
    flatten_object_single_action_becomes_object: json!({"formatter": {"code_actions": {"organize_imports": true}}}) => json!({"formatter": {"code_action": "organize_imports"}}),
    flatten_object_multiple_actions_becomes_array: json!({"formatter": {"code_actions": {"a": true, "b": true}}}) => json!({"formatter": [{"code_action": "a"}, {"code_action": "b"}]}),
    flatten_object_all_disabled_becomes_empty_array: json!({"formatter": {"code_actions": {"a": false}}}) => json!({"formatter": []}),
    flatten_object_without_code_actions_unchanged: json!({"formatter": {"external": {"command": "rustfmt"}}}) => json!({"formatter": {"external": {"command": "rustfmt"}}}),
    flatten_string_formatter_unchanged: json!({"formatter": "rustfmt"}) => json!({"formatter": "rustfmt"}),
    flatten_format_on_save_array: json!({"format_on_save": [{"code_actions": {"organize_imports": true}}]}) => json!({"format_on_save": [{"code_action": "organize_imports"}]}),
    flatten_format_on_save_object: json!({"format_on_save": {"code_actions": {"fix_all": true}}}) => json!({"format_on_save": {"code_action": "fix_all"}}),
    flatten_both_keys: json!({"formatter": {"code_actions": {"a": true}}, "format_on_save": {"code_actions": {"b": true}}}) => json!({"formatter": {"code_action": "a"}, "format_on_save": {"code_action": "b"}}),
    flatten_nested_language_formatter: json!({"languages": {"Rust": {"formatter": {"code_actions": {"organize_imports": true}}}}}) => json!({"languages": {"Rust": {"formatter": {"code_action": "organize_imports"}}}}),
    flatten_nested_language_format_on_save: json!({"languages": {"Rust": {"format_on_save": {"code_actions": {"fix_all": true}}}}}) => json!({"languages": {"Rust": {"format_on_save": {"code_action": "fix_all"}}}}),
    flatten_language_other_settings_untouched: json!({"languages": {"Rust": {"tab_size": 2}}}) => json!({"languages": {"Rust": {"tab_size": 2}}}),
    flatten_override_formatter: json!({"macos": {"formatter": {"code_actions": {"a": true}}}}) => json!({"macos": {"formatter": {"code_action": "a"}}}),
    flatten_override_nested_language: json!({"macos": {"languages": {"Rust": {"formatter": {"code_actions": {"a": true}}}}}}) => json!({"macos": {"languages": {"Rust": {"formatter": {"code_action": "a"}}}}}),
    flatten_profile_formatter: json!({"profiles": {"work": {"formatter": {"code_actions": {"a": true}}}}}) => json!({"profiles": {"work": {"formatter": {"code_action": "a"}}}}),
    flatten_profile_settings_formatter: json!({"profiles": {"work": {"settings": {"formatter": {"code_actions": {"a": true}}}}}}) => json!({"profiles": {"work": {"settings": {"formatter": {"code_action": "a"}}}}}),
    flatten_non_object_root_unchanged: json!([{"code_actions": {"a": true}}]) => json!([{"code_actions": {"a": true}}]),
    flatten_missing_keys_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
);

value_cases!(
    migrations::m_2025_10_02::remove_formatters_on_save,
    format_on_save_on_unchanged: json!({"format_on_save": "on"}) => json!({"format_on_save": "on"}),
    format_on_save_off_unchanged: json!({"format_on_save": "off"}) => json!({"format_on_save": "off"}),
    format_on_save_modifications_unchanged: json!({"format_on_save": "modifications"}) => json!({"format_on_save": "modifications"}),
    format_on_save_modifications_if_available_unchanged: json!({"format_on_save": "modifications_if_available"}) => json!({"format_on_save": "modifications_if_available"}),
    format_on_save_legacy_array_migrated: json!({"format_on_save": [{"code_actions": {"a": true}}]}) => json!({"format_on_save": "on", "formatter": [{"code_actions": {"a": true}}]}),
    format_on_save_legacy_object_migrated: json!({"format_on_save": {"code_actions": {"a": true}}}) => json!({"format_on_save": "on", "formatter": {"code_actions": {"a": true}}}),
    format_on_save_legacy_string_migrated: json!({"format_on_save": "rustfmt"}) => json!({"format_on_save": "on", "formatter": "rustfmt"}),
    format_on_save_bool_true_migrated: json!({"format_on_save": true}) => json!({"format_on_save": "on", "formatter": true}),
    format_on_save_bool_false_migrated: json!({"format_on_save": false}) => json!({"format_on_save": "on", "formatter": false}),
    format_on_save_null_migrated: json!({"format_on_save": null}) => json!({"format_on_save": "on", "formatter": null}),
    format_on_save_missing_unchanged: json!({"formatter": "rustfmt"}) => json!({"formatter": "rustfmt"}),
    format_on_save_nested_language_migrated: json!({"languages": {"Rust": {"format_on_save": [{"code_actions": {"a": true}}]}}}) => json!({"languages": {"Rust": {"format_on_save": "on", "formatter": [{"code_actions": {"a": true}}]}}}),
    format_on_save_nested_language_unchanged: json!({"languages": {"Rust": {"format_on_save": "off"}}}) => json!({"languages": {"Rust": {"format_on_save": "off"}}}),
    format_on_save_platform_override_migrated: json!({"linux": {"format_on_save": "prettier"}}) => json!({"linux": {"format_on_save": "on", "formatter": "prettier"}}),
    format_on_save_profile_migrated: json!({"profiles": {"work": {"format_on_save": "rustfmt"}}}) => json!({"profiles": {"work": {"format_on_save": "on", "formatter": "rustfmt"}}}),
    format_on_save_profile_settings_migrated: json!({"profiles": {"work": {"settings": {"format_on_save": "rustfmt"}}}}) => json!({"profiles": {"work": {"settings": {"format_on_save": "on", "formatter": "rustfmt"}}}}),
    format_on_save_non_object_root_unchanged: json!("rustfmt") => json!("rustfmt"),
);

error_cases!(
    migrations::m_2025_10_02::remove_formatters_on_save,
    format_on_save_conflict_with_formatter_errors: json!({"format_on_save": "rustfmt", "formatter": "prettier"}) => "deprecated",
    format_on_save_conflict_at_root_names_path: json!({"format_on_save": "rustfmt", "formatter": "prettier"}) => "format_on_save",
    format_on_save_conflict_in_language_names_path: json!({"languages": {"Rust": {"format_on_save": "rustfmt", "formatter": "prettier"}}}) => "languages.Rust.format_on_save",
    format_on_save_conflict_in_platform_override_names_path: json!({"macos": {"format_on_save": "rustfmt", "formatter": "prettier"}}) => "macos.format_on_save",
    format_on_save_conflict_in_profile_settings_names_path: json!({"profiles": {"work": {"settings": {"format_on_save": "rustfmt", "formatter": "prettier"}}}}) => "profiles.work.format_on_save",
);

value_cases!(
    migrations::m_2025_10_16::restore_code_actions_on_format,
    restore_missing_formatter_unchanged: json!({"code_actions_on_format": {"a": true}}) => json!({"code_actions_on_format": {"a": true}}),
    restore_empty_formatter_array_unchanged: json!({"formatter": [], "code_actions_on_format": {"a": true}}) => json!({"formatter": [], "code_actions_on_format": {"a": true}}),
    restore_single_code_action: json!({"formatter": {"code_action": "organize_imports"}}) => json!({"formatter": [], "code_actions_on_format": {"organize_imports": true}}),
    restore_array_code_actions: json!({"formatter": [{"code_action": "a"}, {"code_action": "b"}]}) => json!({"formatter": [], "code_actions_on_format": {"a": true, "b": true}}),
    restore_keeps_existing_code_actions: json!({"formatter": {"code_action": "a"}, "code_actions_on_format": {"b": true}}) => json!({"formatter": [], "code_actions_on_format": {"a": true, "b": true}}),
    restore_existing_false_becomes_true: json!({"formatter": {"code_action": "a"}, "code_actions_on_format": {"a": false}}) => json!({"formatter": [], "code_actions_on_format": {"a": true}}),
    restore_non_code_action_formatter_unchanged: json!({"formatter": {"external": {"command": "rustfmt"}}}) => json!({"formatter": {"external": {"command": "rustfmt"}}}),
    restore_array_with_non_code_action_unchanged: json!({"formatter": [{"code_action": "a"}, {"external": {"command": "rustfmt"}}]}) => json!({"formatter": [{"code_action": "a"}, {"external": {"command": "rustfmt"}}]}),
    restore_string_formatter_unchanged: json!({"formatter": "rustfmt"}) => json!({"formatter": "rustfmt"}),
    restore_nested_language: json!({"languages": {"Rust": {"formatter": {"code_action": "a"}}}}) => json!({"languages": {"Rust": {"formatter": [], "code_actions_on_format": {"a": true}}}}),
    restore_platform_override: json!({"windows": {"formatter": {"code_action": "a"}}}) => json!({"windows": {"formatter": [], "code_actions_on_format": {"a": true}}}),
    restore_profile: json!({"profiles": {"work": {"formatter": {"code_action": "a"}}}}) => json!({"profiles": {"work": {"formatter": [], "code_actions_on_format": {"a": true}}}}),
    restore_profile_settings: json!({"profiles": {"work": {"settings": {"formatter": {"code_action": "a"}}}}}) => json!({"profiles": {"work": {"settings": {"formatter": [], "code_actions_on_format": {"a": true}}}}}),
    restore_non_object_root_unchanged: json!([]) => json!([]),
);

error_cases!(
    migrations::m_2025_10_16::restore_code_actions_on_format,
    restore_invalid_code_actions_on_format_errors: json!({"code_actions_on_format": ["a"], "formatter": {"code_action": "a"}}) => "The `code_actions_on_format` is in an invalid state",
    restore_invalid_code_actions_names_path: json!({"code_actions_on_format": true, "formatter": {"code_action": "a"}}) => "code_actions_on_format",
    restore_invalid_code_action_value_errors: json!({"formatter": {"code_action": 42}}) => "The `code_action` is in an invalid state",
    restore_invalid_code_action_in_language_errors: json!({"languages": {"Rust": {"formatter": {"code_action": false}}}}) => "languages.Rust.formatter",
);

value_cases!(
    migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum,
    file_finder_true_becomes_all: json!({"file_finder": {"include_ignored": true}}) => json!({"file_finder": {"include_ignored": "all"}}),
    file_finder_false_becomes_indexed: json!({"file_finder": {"include_ignored": false}}) => json!({"file_finder": {"include_ignored": "indexed"}}),
    file_finder_null_becomes_smart: json!({"file_finder": {"include_ignored": null}}) => json!({"file_finder": {"include_ignored": "smart"}}),
    file_finder_all_unchanged: json!({"file_finder": {"include_ignored": "all"}}) => json!({"file_finder": {"include_ignored": "all"}}),
    file_finder_indexed_unchanged: json!({"file_finder": {"include_ignored": "indexed"}}) => json!({"file_finder": {"include_ignored": "indexed"}}),
    file_finder_smart_unchanged: json!({"file_finder": {"include_ignored": "smart"}}) => json!({"file_finder": {"include_ignored": "smart"}}),
    file_finder_missing_include_ignored_unchanged: json!({"file_finder": {"file_icons": false}}) => json!({"file_finder": {"file_icons": false}}),
    file_finder_missing_section_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    file_finder_override_true: json!({"macos": {"file_finder": {"include_ignored": true}}}) => json!({"macos": {"file_finder": {"include_ignored": "all"}}}),
    file_finder_override_null: json!({"dev": {"file_finder": {"include_ignored": null}}}) => json!({"dev": {"file_finder": {"include_ignored": "smart"}}}),
    file_finder_profile_false: json!({"profiles": {"work": {"file_finder": {"include_ignored": false}}}}) => json!({"profiles": {"work": {"file_finder": {"include_ignored": "indexed"}}}}),
    file_finder_profile_settings_true: json!({"profiles": {"work": {"settings": {"file_finder": {"include_ignored": true}}}}}) => json!({"profiles": {"work": {"settings": {"file_finder": {"include_ignored": "all"}}}}}),
    file_finder_non_object_root_unchanged: json!(null) => json!(null),
);

error_cases!(
    migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum,
    file_finder_non_object_section_errors: json!({"file_finder": true}) => "Expected file_finder to be an object",
    file_finder_number_errors: json!({"file_finder": {"include_ignored": 1}}) => "Expected include_ignored to be a boolean or null",
    file_finder_invalid_string_errors: json!({"file_finder": {"include_ignored": "everything"}}) => "Expected include_ignored to be a boolean or null",
    file_finder_array_errors: json!({"file_finder": {"include_ignored": []}}) => "Expected include_ignored to be a boolean or null",
    file_finder_override_invalid_errors: json!({"linux": {"file_finder": {"include_ignored": "bad"}}}) => "Expected include_ignored to be a boolean or null",
);

value_cases!(
    migrations::m_2025_10_21::make_relative_line_numbers_an_enum,
    relative_line_numbers_true_becomes_enabled: json!({"relative_line_numbers": true}) => json!({"relative_line_numbers": "enabled"}),
    relative_line_numbers_false_becomes_disabled: json!({"relative_line_numbers": false}) => json!({"relative_line_numbers": "disabled"}),
    relative_line_numbers_enabled_unchanged: json!({"relative_line_numbers": "enabled"}) => json!({"relative_line_numbers": "enabled"}),
    relative_line_numbers_disabled_unchanged: json!({"relative_line_numbers": "disabled"}) => json!({"relative_line_numbers": "disabled"}),
    relative_line_numbers_wrapped_unchanged: json!({"relative_line_numbers": "wrapped"}) => json!({"relative_line_numbers": "wrapped"}),
    relative_line_numbers_missing_unchanged: json!({"tab_size": 4}) => json!({"tab_size": 4}),
    relative_line_numbers_override_true: json!({"preview": {"relative_line_numbers": true}}) => json!({"preview": {"relative_line_numbers": "enabled"}}),
    relative_line_numbers_override_false: json!({"windows": {"relative_line_numbers": false}}) => json!({"windows": {"relative_line_numbers": "disabled"}}),
    relative_line_numbers_profile: json!({"profiles": {"work": {"relative_line_numbers": true}}}) => json!({"profiles": {"work": {"relative_line_numbers": "enabled"}}}),
    relative_line_numbers_profile_settings: json!({"profiles": {"work": {"settings": {"relative_line_numbers": false}}}}) => json!({"profiles": {"work": {"settings": {"relative_line_numbers": "disabled"}}}}),
    relative_line_numbers_non_object_root_unchanged: json!("enabled") => json!("enabled"),
);

error_cases!(
    migrations::m_2025_10_21::make_relative_line_numbers_an_enum,
    relative_line_numbers_number_errors: json!({"relative_line_numbers": 1}) => "Expected relative_line_numbers to be a boolean",
    relative_line_numbers_invalid_string_errors: json!({"relative_line_numbers": "sometimes"}) => "Expected relative_line_numbers to be a boolean",
    relative_line_numbers_null_errors: json!({"relative_line_numbers": null}) => "Expected relative_line_numbers to be a boolean",
    relative_line_numbers_profile_errors: json!({"profiles": {"work": {"relative_line_numbers": 2}}}) => "Expected relative_line_numbers to be a boolean",
);

value_cases!(
    migrations::m_2025_11_25::remove_context_server_source,
    remove_source_single_server: json!({"context_servers": {"a": {"source": "builtin", "command": "x"}}}) => json!({"context_servers": {"a": {"command": "x"}}}),
    remove_source_multiple_servers: json!({"context_servers": {"a": {"source": "builtin"}, "b": {"source": "extension", "env": {}}}}) => json!({"context_servers": {"a": {}, "b": {"env": {}}}}),
    remove_source_absent_noop: json!({"context_servers": {"a": {"command": "x"}}}) => json!({"context_servers": {"a": {"command": "x"}}}),
    remove_source_non_object_server_ignored: json!({"context_servers": {"a": true, "b": {"source": "builtin"}}}) => json!({"context_servers": {"a": true, "b": {}}}),
    remove_source_non_object_section_ignored: json!({"context_servers": ["a"]}) => json!({"context_servers": ["a"]}),
    remove_source_missing_section_ignored: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    remove_source_other_settings_untouched: json!({"context_servers": {"a": {"source": "x", "args": ["--flag"]}}, "tab_size": 4}) => json!({"context_servers": {"a": {"args": ["--flag"]}}, "tab_size": 4}),
    remove_source_override: json!({"macos": {"context_servers": {"a": {"source": "builtin"}}}}) => json!({"macos": {"context_servers": {"a": {}}}}),
    remove_source_profile: json!({"profiles": {"work": {"context_servers": {"a": {"source": "builtin"}}}}}) => json!({"profiles": {"work": {"context_servers": {"a": {}}}}}),
    remove_source_profile_settings: json!({"profiles": {"work": {"settings": {"context_servers": {"a": {"source": "builtin"}}}}}}) => json!({"profiles": {"work": {"settings": {"context_servers": {"a": {}}}}}}),
    remove_source_non_object_root: json!([]) => json!([]),
);

value_cases!(
    migrations::m_2026_02_03::migrate_experimental_sweep_mercury,
    sweep_edit_predictions_becomes_string: json!({"edit_predictions": {"provider": {"experimental": "sweep"}}}) => json!({"edit_predictions": {"provider": "sweep"}}),
    mercury_edit_predictions_becomes_string: json!({"edit_predictions": {"provider": {"experimental": "mercury"}}}) => json!({"edit_predictions": {"provider": "mercury"}}),
    zeta2_edit_predictions_becomes_zed: json!({"edit_predictions": {"provider": {"experimental": "zeta2"}}}) => json!({"edit_predictions": {"provider": "zed"}}),
    unknown_experimental_provider_unchanged: json!({"edit_predictions": {"provider": {"experimental": "other"}}}) => json!({"edit_predictions": {"provider": {"experimental": "other"}}}),
    non_string_experimental_provider_unchanged: json!({"edit_predictions": {"provider": {"experimental": 1}}}) => json!({"edit_predictions": {"provider": {"experimental": 1}}}),
    provider_without_experimental_unchanged: json!({"edit_predictions": {"provider": {"zed": true}}}) => json!({"edit_predictions": {"provider": {"zed": true}}}),
    string_provider_unchanged: json!({"edit_predictions": {"provider": "zed"}}) => json!({"edit_predictions": {"provider": "zed"}}),
    features_edit_prediction_provider_sweep: json!({"features": {"edit_prediction_provider": {"experimental": "sweep"}}}) => json!({"features": {"edit_prediction_provider": "sweep"}}),
    features_edit_prediction_provider_mercury: json!({"features": {"edit_prediction_provider": {"experimental": "mercury"}}}) => json!({"features": {"edit_prediction_provider": "mercury"}}),
    features_edit_prediction_provider_zeta2: json!({"features": {"edit_prediction_provider": {"experimental": "zeta2"}}}) => json!({"features": {"edit_prediction_provider": "zed"}}),
    features_unknown_provider_unchanged: json!({"features": {"edit_prediction_provider": {"experimental": "unknown"}}}) => json!({"features": {"edit_prediction_provider": {"experimental": "unknown"}}}),
    both_sections_migrated: json!({"edit_predictions": {"provider": {"experimental": "sweep"}}, "features": {"edit_prediction_provider": {"experimental": "zeta2"}}}) => json!({"edit_predictions": {"provider": "sweep"}, "features": {"edit_prediction_provider": "zed"}}),
    edit_predictions_not_object_unchanged: json!({"edit_predictions": true}) => json!({"edit_predictions": true}),
    features_not_object_unchanged: json!({"features": ["x"]}) => json!({"features": ["x"]}),
    missing_sections_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    experimental_override_migrated: json!({"macos": {"edit_predictions": {"provider": {"experimental": "mercury"}}}}) => json!({"macos": {"edit_predictions": {"provider": "mercury"}}}),
    experimental_profile_migrated: json!({"profiles": {"work": {"features": {"edit_prediction_provider": {"experimental": "zeta2"}}}}}) => json!({"profiles": {"work": {"features": {"edit_prediction_provider": "zed"}}}}),
    experimental_profile_settings_migrated: json!({"profiles": {"work": {"settings": {"edit_predictions": {"provider": {"experimental": "sweep"}}}}}}) => json!({"profiles": {"work": {"settings": {"edit_predictions": {"provider": "sweep"}}}}}),
    experimental_non_object_root_unchanged: json!(null) => json!(null),
);

value_cases!(
    migrations::m_2026_02_04::migrate_tool_permission_defaults,
    always_allow_true_creates_default_allow: json!({"agent": {"always_allow_tool_actions": true}}) => json!({"agent": {"tool_permissions": {"default": "allow"}}}),
    always_allow_false_removed: json!({"agent": {"always_allow_tool_actions": false}}) => json!({"agent": {}}),
    always_allow_null_removed: json!({"agent": {"always_allow_tool_actions": null}}) => json!({"agent": {}}),
    always_allow_non_bool_kept: json!({"agent": {"always_allow_tool_actions": "yes"}}) => json!({"agent": {"always_allow_tool_actions": "yes"}}),
    always_allow_true_with_null_permissions: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": null}}) => json!({"agent": {"tool_permissions": {"default": "allow"}}}),
    always_allow_true_preserves_tools: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": {"tools": {"terminal": {"always_deny": []}}}}}) => json!({"agent": {"tool_permissions": {"default": "allow", "tools": {"terminal": {"always_deny": []}}}}}),
    always_allow_true_existing_default_kept: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": {"default": "deny"}}}) => json!({"agent": {"tool_permissions": {"default": "deny"}}}),
    always_allow_true_default_mode_migrated: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": {"default_mode": "confirm"}}}) => json!({"agent": {"tool_permissions": {"default": "confirm"}}}),
    default_mode_migrated_without_always_allow: json!({"agent": {"tool_permissions": {"default_mode": "allow"}}}) => json!({"agent": {"tool_permissions": {"default": "allow"}}}),
    default_mode_with_existing_default_removed: json!({"agent": {"tool_permissions": {"default": "confirm", "default_mode": "allow"}}}) => json!({"agent": {"tool_permissions": {"default": "confirm"}}}),
    tool_rule_default_mode_migrated: json!({"agent": {"tool_permissions": {"tools": {"terminal": {"default_mode": "allow"}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"terminal": {"default": "allow"}}}}}),
    tool_rule_default_preserved: json!({"agent": {"tool_permissions": {"tools": {"terminal": {"default": "deny", "default_mode": "allow"}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"terminal": {"default": "deny"}}}}}),
    already_migrated_default_unchanged: json!({"agent": {"tool_permissions": {"default": "allow"}}}) => json!({"agent": {"tool_permissions": {"default": "allow"}}}),
    missing_agent_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    non_object_agent_unchanged: json!({"agent": "x"}) => json!({"agent": "x"}),
    tool_permissions_non_object_unchanged: json!({"agent": {"tool_permissions": "allow"}}) => json!({"agent": {"tool_permissions": "allow"}}),
    tools_non_object_unchanged: json!({"agent": {"tool_permissions": {"tools": []}}}) => json!({"agent": {"tool_permissions": {"tools": []}}}),
    profile_tool_permissions_migrated: json!({"agent": {"profiles": {"fast": {"default_mode": "allow", "tool_permissions": {"default_mode": "confirm"}}}}}) => json!({"agent": {"profiles": {"fast": {"default_mode": "allow", "tool_permissions": {"default": "confirm"}}}}}),
    profile_always_allow_true: json!({"agent": {"profiles": {"fast": {"always_allow_tool_actions": true}}}}) => json!({"agent": {"profiles": {"fast": {"tool_permissions": {"default": "allow"}}}}}),
    root_and_profile_migrated: json!({"agent": {"always_allow_tool_actions": true, "profiles": {"fast": {"always_allow_tool_actions": false}}}}) => json!({"agent": {"tool_permissions": {"default": "allow"}, "profiles": {"fast": {}}}}),
    override_agent_migrated: json!({"macos": {"agent": {"always_allow_tool_actions": true}}}) => json!({"macos": {"agent": {"tool_permissions": {"default": "allow"}}}}),
    platform_override_default_mode: json!({"linux": {"agent": {"tool_permissions": {"default_mode": "deny"}}}}) => json!({"linux": {"agent": {"tool_permissions": {"default": "deny"}}}}),
    profile_settings_agent_migrated: json!({"profiles": {"work": {"settings": {"agent": {"always_allow_tool_actions": true}}}}}) => json!({"profiles": {"work": {"settings": {"agent": {"tool_permissions": {"default": "allow"}}}}}}),
    tool_permissions_non_object_root_unchanged: json!([]) => json!([]),
    tool_permissions_empty_object_with_always_allow_true: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": {}}}) => json!({"agent": {"tool_permissions": {"default": "allow"}}}),
);

error_cases!(
    migrations::m_2026_02_04::migrate_tool_permission_defaults,
    always_allow_true_with_array_permissions_errors: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": []}}) => "agent.tool_permissions should be an object or null",
    always_allow_true_with_string_permissions_errors: json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": "all"}}) => "agent.tool_permissions should be an object or null",
    profile_always_allow_true_with_invalid_permissions_errors: json!({"agent": {"profiles": {"fast": {"always_allow_tool_actions": true, "tool_permissions": 1}}}}) => "agent.tool_permissions should be an object or null",
);

value_cases!(
    migrations::m_2026_02_25::migrate_builtin_agent_servers_to_registry,
    gemini_simple_becomes_registry: json!({"agent_servers": {"gemini": {}}}) => json!({"agent_servers": {"gemini": {"type": "registry"}}}),
    gemini_existing_type_unchanged: json!({"agent_servers": {"gemini": {"type": "custom", "command": "gemini"}}}) => json!({"agent_servers": {"gemini": {"type": "custom", "command": "gemini"}}}),
    claude_renamed_to_claude_acp: json!({"agent_servers": {"claude": {}}}) => json!({"agent_servers": {"claude-acp": {"type": "registry"}}}),
    codex_renamed_to_codex_acp: json!({"agent_servers": {"codex": {}}}) => json!({"agent_servers": {"codex-acp": {"type": "registry"}}}),
    claude_existing_target_removes_stale: json!({"agent_servers": {"claude": {"env": {"A": "1"}}, "claude-acp": {"type": "registry"}}}) => json!({"agent_servers": {"claude-acp": {"type": "registry"}}}),
    codex_existing_target_removes_stale: json!({"agent_servers": {"codex": {}, "codex-acp": {"type": "custom", "command": "codex"}}}) => json!({"agent_servers": {"codex-acp": {"type": "custom", "command": "codex"}}}),
    gemini_with_command_becomes_custom: json!({"agent_servers": {"gemini": {"command": "/usr/bin/gemini"}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "/usr/bin/gemini"}}}),
    gemini_with_command_and_args: json!({"agent_servers": {"gemini": {"command": "/usr/bin/gemini", "args": ["--flag"]}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "/usr/bin/gemini", "args": ["--flag"]}}}),
    gemini_empty_args_omitted: json!({"agent_servers": {"gemini": {"command": "/usr/bin/gemini", "args": []}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "/usr/bin/gemini"}}}),
    claude_with_command_becomes_custom: json!({"agent_servers": {"claude": {"command": "claude", "args": ["--print"]}}}) => json!({"agent_servers": {"claude-acp-custom": {"type": "custom", "command": "claude", "args": ["--print"]}}}),
    codex_with_command_becomes_custom: json!({"agent_servers": {"codex": {"command": "codex"}}}) => json!({"agent_servers": {"codex-acp-custom": {"type": "custom", "command": "codex"}}}),
    gemini_ignore_system_version_false_becomes_custom: json!({"agent_servers": {"gemini": {"ignore_system_version": false}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "gemini"}}}),
    gemini_ignore_system_version_true_stays_registry: json!({"agent_servers": {"gemini": {"ignore_system_version": true}}}) => json!({"agent_servers": {"gemini": {"type": "registry"}}}),
    claude_ignore_system_version_false_stays_registry: json!({"agent_servers": {"claude": {"ignore_system_version": false}}}) => json!({"agent_servers": {"claude-acp": {"type": "registry"}}}),
    existing_custom_not_overwritten: json!({"agent_servers": {"gemini": {"command": "gemini"}, "gemini-custom": {"type": "custom", "command": "old"}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "old"}}}),
    existing_custom_target_when_second_custom: json!({"agent_servers": {"claude": {"command": "claude"}, "claude-acp-custom": {"type": "custom", "command": "other"}}}) => json!({"agent_servers": {"claude-acp-custom": {"type": "custom", "command": "other"}}}),
    compatible_fields_carried_registry: json!({"agent_servers": {"gemini": {"env": {"A": "1"}, "default_mode": "ask", "default_model": "m", "favorite_models": ["x"], "default_config_options": {"k": 1}, "favorite_config_option_values": {"k": ["a"]}}}}) => json!({"agent_servers": {"gemini": {"type": "registry", "env": {"A": "1"}, "default_mode": "ask", "default_model": "m", "favorite_models": ["x"], "default_config_options": {"k": 1}, "favorite_config_option_values": {"k": ["a"]}}}}),
    empty_compatible_fields_dropped_registry: json!({"agent_servers": {"gemini": {"env": {}, "default_model": [], "favorite_models": null, "default_config_options": {}}}}) => json!({"agent_servers": {"gemini": {"type": "registry"}}}),
    compatible_fields_carried_custom: json!({"agent_servers": {"gemini": {"command": "g", "env": {"A": "1"}, "default_model": "m", "default_mode": null}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "g", "env": {"A": "1"}, "default_model": "m"}}}),
    unknown_fields_dropped_registry: json!({"agent_servers": {"gemini": {"command": "x", "unknown": true}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "x"}}}),
    unknown_fields_dropped_registry_entry: json!({"agent_servers": {"gemini": {"ignore_system_version": false, "something": 1}}}) => json!({"agent_servers": {"gemini-custom": {"type": "custom", "command": "gemini"}}}),
    non_object_entry_unchanged: json!({"agent_servers": {"gemini": "custom"}}) => json!({"agent_servers": {"gemini": "custom"}}),
    non_object_section_unchanged: json!({"agent_servers": []}) => json!({"agent_servers": []}),
    missing_section_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    agent_servers_override_migrated: json!({"macos": {"agent_servers": {"claude": {"default_model": "opus"}}}}) => json!({"macos": {"agent_servers": {"claude-acp": {"type": "registry", "default_model": "opus"}}}}),
    agent_servers_profile_migrated: json!({"profiles": {"work": {"agent_servers": {"codex": {"env": {"OPENAI_KEY": "x"}}}}}}) => json!({"profiles": {"work": {"agent_servers": {"codex-acp": {"type": "registry", "env": {"OPENAI_KEY": "x"}}}}}}),
    agent_servers_profile_settings_migrated: json!({"profiles": {"work": {"settings": {"agent_servers": {"gemini": {}}}}}}) => json!({"profiles": {"work": {"settings": {"agent_servers": {"gemini": {"type": "registry"}}}}}}),
    agent_servers_non_object_root_unchanged: json!(null) => json!(null),
);

value_cases!(
    migrations::m_2026_03_30::make_play_sound_when_agent_done_an_enum,
    play_sound_true_becomes_always: json!({"agent": {"play_sound_when_agent_done": true}}) => json!({"agent": {"play_sound_when_agent_done": "always"}}),
    play_sound_false_becomes_never: json!({"agent": {"play_sound_when_agent_done": false}}) => json!({"agent": {"play_sound_when_agent_done": "never"}}),
    play_sound_never_unchanged: json!({"agent": {"play_sound_when_agent_done": "never"}}) => json!({"agent": {"play_sound_when_agent_done": "never"}}),
    play_sound_when_hidden_unchanged: json!({"agent": {"play_sound_when_agent_done": "when_hidden"}}) => json!({"agent": {"play_sound_when_agent_done": "when_hidden"}}),
    play_sound_always_unchanged: json!({"agent": {"play_sound_when_agent_done": "always"}}) => json!({"agent": {"play_sound_when_agent_done": "always"}}),
    play_sound_missing_unchanged: json!({"agent": {"default_model": "x"}}) => json!({"agent": {"default_model": "x"}}),
    play_sound_missing_agent_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    play_sound_non_object_agent_unchanged: json!({"agent": true}) => json!({"agent": true}),
    play_sound_override_true: json!({"linux": {"agent": {"play_sound_when_agent_done": true}}}) => json!({"linux": {"agent": {"play_sound_when_agent_done": "always"}}}),
    play_sound_override_false: json!({"stable": {"agent": {"play_sound_when_agent_done": false}}}) => json!({"stable": {"agent": {"play_sound_when_agent_done": "never"}}}),
    play_sound_profile: json!({"profiles": {"work": {"agent": {"play_sound_when_agent_done": true}}}}) => json!({"profiles": {"work": {"agent": {"play_sound_when_agent_done": "always"}}}}),
    play_sound_profile_settings: json!({"profiles": {"work": {"settings": {"agent": {"play_sound_when_agent_done": false}}}}}) => json!({"profiles": {"work": {"settings": {"agent": {"play_sound_when_agent_done": "never"}}}}}),
    play_sound_non_object_root_unchanged: json!([]) => json!([]),
);

error_cases!(
    migrations::m_2026_03_30::make_play_sound_when_agent_done_an_enum,
    play_sound_invalid_string_errors: json!({"agent": {"play_sound_when_agent_done": "sometimes"}}) => "Expected play_sound_when_agent_done to be a boolean or valid enum value",
    play_sound_number_errors: json!({"agent": {"play_sound_when_agent_done": 1}}) => "Expected play_sound_when_agent_done to be a boolean or valid enum value",
    play_sound_null_errors: json!({"agent": {"play_sound_when_agent_done": null}}) => "Expected play_sound_when_agent_done to be a boolean or valid enum value",
    play_sound_override_errors: json!({"macos": {"agent": {"play_sound_when_agent_done": []}}}) => "Expected play_sound_when_agent_done to be a boolean or valid enum value",
);

value_cases!(
    migrations::m_2026_04_01::restructure_profiles_with_settings_key,
    restructure_flat_profile: json!({"profiles": {"work": {"tab_size": 4}}}) => json!({"profiles": {"work": {"settings": {"tab_size": 4}}}}),
    restructure_empty_profile: json!({"profiles": {"work": {}}}) => json!({"profiles": {"work": {"settings": {}}}}),
    restructure_already_wrapped_unchanged: json!({"profiles": {"work": {"settings": {"tab_size": 4}}}}) => json!({"profiles": {"work": {"settings": {"tab_size": 4}}}}),
    restructure_base_profile_without_settings_unchanged: json!({"profiles": {"work": {"base": "default", "tab_size": 4}}}) => json!({"profiles": {"work": {"base": "default", "tab_size": 4}}}),
    restructure_multiple_profiles: json!({"profiles": {"a": {"tab_size": 2}, "b": {"tab_size": 8}}}) => json!({"profiles": {"a": {"settings": {"tab_size": 2}}, "b": {"settings": {"tab_size": 8}}}}),
    restructure_mixed_profiles: json!({"profiles": {"a": {"tab_size": 2}, "b": {"settings": {"tab_size": 8}}, "c": {"base": "a"}}}) => json!({"profiles": {"a": {"settings": {"tab_size": 2}}, "b": {"settings": {"tab_size": 8}}, "c": {"base": "a"}}}),
    restructure_profile_non_object_value_wrapped: json!({"profiles": {"a": "default"}}) => json!({"profiles": {"a": {"settings": "default"}}}),
    restructure_profiles_not_object_unchanged: json!({"profiles": []}) => json!({"profiles": []}),
    restructure_missing_profiles_unchanged: json!({"tab_size": 4}) => json!({"tab_size": 4}),
    restructure_non_object_root_unchanged: json!("profiles") => json!("profiles"),
    restructure_profile_with_other_top_level_keys: json!({"profiles": {"a": {"agent": {"default_mode": "ask"}}}, "theme": "One Dark"}) => json!({"profiles": {"a": {"settings": {"agent": {"default_mode": "ask"}}}}, "theme": "One Dark"}),
);

value_cases!(
    migrations::m_2026_04_10::rename_web_search_to_search_web,
    rename_root_tool_permissions_tool: json!({"agent": {"tool_permissions": {"tools": {"web_search": {"default_mode": "allow"}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"search_web": {"default_mode": "allow"}}}}}),
    rename_preserves_other_tools: json!({"agent": {"tool_permissions": {"tools": {"read_file": {}, "web_search": {}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"read_file": {}, "search_web": {}}}}}),
    rename_skips_existing_new_name_collision: json!({"agent": {"tool_permissions": {"tools": {"web_search": {"a": 1}, "search_web": {"b": 2}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"search_web": {"a": 1}}}}}),
    rename_without_old_tool_unchanged: json!({"agent": {"tool_permissions": {"tools": {"search_web": {}}}}}) => json!({"agent": {"tool_permissions": {"tools": {"search_web": {}}}}}),
    rename_profile_tool: json!({"agent": {"profiles": {"fast": {"tools": {"web_search": {"default": "deny"}}}}}}) => json!({"agent": {"profiles": {"fast": {"tools": {"search_web": {"default": "deny"}}}}}}),
    rename_multiple_profiles: json!({"agent": {"profiles": {"a": {"tools": {"web_search": {}}}, "b": {"tools": {"web_search": {"x": 1}}}}}}) => json!({"agent": {"profiles": {"a": {"tools": {"search_web": {}}}, "b": {"tools": {"search_web": {"x": 1}}}}}}),
    rename_missing_tool_permissions_unchanged: json!({"agent": {"default_model": "x"}}) => json!({"agent": {"default_model": "x"}}),
    rename_missing_agent_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    rename_agent_non_object_unchanged: json!({"agent": []}) => json!({"agent": []}),
    rename_tool_permissions_non_object_unchanged: json!({"agent": {"tool_permissions": []}}) => json!({"agent": {"tool_permissions": []}}),
    rename_tools_non_object_unchanged: json!({"agent": {"tool_permissions": {"tools": []}}}) => json!({"agent": {"tool_permissions": {"tools": []}}}),
    rename_profile_non_object_unchanged: json!({"agent": {"profiles": {"a": true}}}) => json!({"agent": {"profiles": {"a": true}}}),
    rename_override_migrated: json!({"windows": {"agent": {"tool_permissions": {"tools": {"web_search": {}}}}}}) => json!({"windows": {"agent": {"tool_permissions": {"tools": {"search_web": {}}}}}}),
    rename_profile_settings: json!({"profiles": {"work": {"settings": {"agent": {"tool_permissions": {"tools": {"web_search": {}}}}}}}}) => json!({"profiles": {"work": {"settings": {"agent": {"tool_permissions": {"tools": {"search_web": {}}}}}}}}),
    rename_non_object_root_unchanged: json!(null) => json!(null),
);

value_cases!(
    migrations::m_2026_04_17::promote_show_branch_icon_true_to_show_branch_status_icon,
    promote_true_to_new_key: json!({"title_bar": {"show_branch_icon": true}}) => json!({"title_bar": {"show_branch_status_icon": true}}),
    remove_false_without_adding_new_key: json!({"title_bar": {"show_branch_icon": false}}) => json!({"title_bar": {}}),
    remove_old_when_new_exists: json!({"title_bar": {"show_branch_icon": true, "show_branch_status_icon": false}}) => json!({"title_bar": {"show_branch_status_icon": false}}),
    old_missing_unchanged: json!({"title_bar": {"show_branch_status_icon": true}}) => json!({"title_bar": {"show_branch_status_icon": true}}),
    title_bar_missing_unchanged: json!({"tab_bar": {"show_nav_history_buttons": true}}) => json!({"tab_bar": {"show_nav_history_buttons": true}}),
    title_bar_non_object_unchanged: json!({"title_bar": true}) => json!({"title_bar": true}),
    non_bool_old_true_like_removed: json!({"title_bar": {"show_branch_icon": 1}}) => json!({"title_bar": {}}),
    profile_without_settings_migrates_title_bar: json!({"profiles": {"work": {"title_bar": {"show_branch_icon": true}}}}) => json!({"profiles": {"work": {"title_bar": {"show_branch_status_icon": true}}}}),
    profile_bare_key_untouched: json!({"profiles": {"work": {"show_branch_icon": true}}}) => json!({"profiles": {"work": {"show_branch_icon": true}}}),
    profile_settings_message_key: json!({"profiles": {"work": {"settings": {"title_bar": {"show_branch_icon": true}}}}}) => json!({"profiles": {"work": {"settings": {"title_bar": {"show_branch_status_icon": true}}}}}),
    override_title_bar: json!({"macos": {"title_bar": {"show_branch_icon": true}}}) => json!({"macos": {"title_bar": {"show_branch_status_icon": true}}}),
    override_nested_profile_settings_not_visited: json!({"linux": {"profiles": {"work": {"settings": {"title_bar": {"show_branch_icon": false}}}}}}) => json!({"linux": {"profiles": {"work": {"settings": {"title_bar": {"show_branch_icon": false}}}}}}),
    branch_icon_non_object_root_unchanged: json!([]) => json!([]),
);

value_cases!(
    migrations::m_2026_08_17::make_git_gutter_width_an_enum,
    gutter_width_number_becomes_custom: json!({"gutter": {"git_gutter_width": 12}}) => json!({"gutter": {"git_gutter_width": {"custom": 12}}}),
    gutter_width_zero_becomes_custom: json!({"gutter": {"git_gutter_width": 0}}) => json!({"gutter": {"git_gutter_width": {"custom": 0}}}),
    gutter_width_float_becomes_custom: json!({"gutter": {"git_gutter_width": 4.5}}) => json!({"gutter": {"git_gutter_width": {"custom": 4.5}}}),
    gutter_width_negative_becomes_custom: json!({"gutter": {"git_gutter_width": -1}}) => json!({"gutter": {"git_gutter_width": {"custom": -1}}}),
    gutter_width_string_unchanged: json!({"gutter": {"git_gutter_width": "compact"}}) => json!({"gutter": {"git_gutter_width": "compact"}}),
    gutter_width_object_unchanged: json!({"gutter": {"git_gutter_width": {"custom": 8}}}) => json!({"gutter": {"git_gutter_width": {"custom": 8}}}),
    gutter_width_null_unchanged: json!({"gutter": {"git_gutter_width": null}}) => json!({"gutter": {"git_gutter_width": null}}),
    gutter_missing_width_unchanged: json!({"gutter": {"line_numbers": true}}) => json!({"gutter": {"line_numbers": true}}),
    gutter_missing_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    gutter_non_object_unchanged: json!({"gutter": true}) => json!({"gutter": true}),
    gutter_override_number: json!({"macos": {"gutter": {"git_gutter_width": 6}}}) => json!({"macos": {"gutter": {"git_gutter_width": {"custom": 6}}}}),
    gutter_profile_number: json!({"profiles": {"work": {"gutter": {"git_gutter_width": 9}}}}) => json!({"profiles": {"work": {"gutter": {"git_gutter_width": {"custom": 9}}}}}),
    gutter_profile_settings_number: json!({"profiles": {"work": {"settings": {"gutter": {"git_gutter_width": 10}}}}}) => json!({"profiles": {"work": {"settings": {"gutter": {"git_gutter_width": {"custom": 10}}}}}}),
    git_gutter_non_object_root_unchanged: json!(null) => json!(null),
);

value_cases!(
    migrations::m_2026_08_26::rename_folder_icons_to_folder_indicator,
    project_panel_true_becomes_icon: json!({"project_panel": {"folder_icons": true}}) => json!({"project_panel": {"folder_indicator": "icon"}}),
    project_panel_false_becomes_chevron: json!({"project_panel": {"folder_icons": false}}) => json!({"project_panel": {"folder_indicator": "chevron"}}),
    outline_panel_true_becomes_icon: json!({"outline_panel": {"folder_icons": true}}) => json!({"outline_panel": {"folder_indicator": "icon"}}),
    git_panel_false_becomes_chevron: json!({"git_panel": {"folder_icons": false}}) => json!({"git_panel": {"folder_indicator": "chevron"}}),
    all_panels_migrated: json!({"project_panel": {"folder_icons": true}, "outline_panel": {"folder_icons": false}, "git_panel": {"folder_icons": true}}) => json!({"project_panel": {"folder_indicator": "icon"}, "outline_panel": {"folder_indicator": "chevron"}, "git_panel": {"folder_indicator": "icon"}}),
    existing_indicator_not_overwritten_but_old_removed: json!({"project_panel": {"folder_icons": true, "folder_indicator": "chevron"}}) => json!({"project_panel": {"folder_indicator": "chevron"}}),
    existing_indicator_false_value_not_overwritten: json!({"project_panel": {"folder_icons": false, "folder_indicator": false}}) => json!({"project_panel": {"folder_indicator": false}}),
    non_bool_old_kept: json!({"project_panel": {"folder_icons": "icon"}}) => json!({"project_panel": {"folder_icons": "icon"}}),
    null_old_kept: json!({"project_panel": {"folder_icons": null}}) => json!({"project_panel": {"folder_icons": null}}),
    number_old_kept: json!({"git_panel": {"folder_icons": 1}}) => json!({"git_panel": {"folder_icons": 1}}),
    other_panel_ignored: json!({"terminal_panel": {"folder_icons": true}}) => json!({"terminal_panel": {"folder_icons": true}}),
    panel_non_object_ignored: json!({"project_panel": true}) => json!({"project_panel": true}),
    missing_panels_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    folder_icons_override_migrated: json!({"windows": {"project_panel": {"folder_icons": false}}}) => json!({"windows": {"project_panel": {"folder_indicator": "chevron"}}}),
    folder_icons_profile_migrated: json!({"profiles": {"work": {"outline_panel": {"folder_icons": true}}}}) => json!({"profiles": {"work": {"outline_panel": {"folder_indicator": "icon"}}}}),
    folder_icons_profile_settings_migrated: json!({"profiles": {"work": {"settings": {"git_panel": {"folder_icons": false}}}}}) => json!({"profiles": {"work": {"settings": {"git_panel": {"folder_indicator": "chevron"}}}}}),
    folder_icons_non_object_root_unchanged: json!([]) => json!([]),
);

value_cases!(
    migrations::m_2026_08_30::nest_markdown_preview_settings,
    nest_font_size: json!({"markdown_preview_font_size": 16}) => json!({"markdown_preview": {"font_size": 16}}),
    nest_font_family: json!({"markdown_preview_font_family": "Serif"}) => json!({"markdown_preview": {"font_family": "Serif"}}),
    nest_code_font_family: json!({"markdown_preview_code_font_family": "Mono"}) => json!({"markdown_preview": {"code_font_family": "Mono"}}),
    nest_theme: json!({"markdown_preview_theme": "GitHub Markdown"}) => json!({"markdown_preview": {"theme": "GitHub Markdown"}}),
    nest_all_four: json!({"markdown_preview_font_size": 14, "markdown_preview_font_family": "Sans", "markdown_preview_code_font_family": "Code", "markdown_preview_theme": "Dark"}) => json!({"markdown_preview": {"font_size": 14, "font_family": "Sans", "code_font_family": "Code", "theme": "Dark"}}),
    nest_into_existing_object: json!({"markdown_preview": {"theme": "Old"}, "markdown_preview_font_size": 15}) => json!({"markdown_preview": {"theme": "Old", "font_size": 15}}),
    existing_nested_value_takes_precedence: json!({"markdown_preview": {"font_size": 20}, "markdown_preview_font_size": 15}) => json!({"markdown_preview": {"font_size": 20}}),
    null_preview_removed_when_legacy_present: json!({"markdown_preview": null, "markdown_preview_theme": "Light"}) => json!({"markdown_preview": {"theme": "Light"}}),
    null_preview_kept_without_legacy: json!({"markdown_preview": null}) => json!({"markdown_preview": null}),
    non_object_preview_blocks_migration: json!({"markdown_preview": "Light", "markdown_preview_font_size": 16}) => json!({"markdown_preview": "Light", "markdown_preview_font_size": 16}),
    unrelated_preview_object_unchanged: json!({"markdown_preview": {"theme": "Dark"}}) => json!({"markdown_preview": {"theme": "Dark"}}),
    missing_keys_unchanged: json!({"theme": "One Dark"}) => json!({"theme": "One Dark"}),
    languages_keys_are_not_visited: json!({"languages": {"Markdown": {"markdown_preview_font_size": 14}}}) => json!({"languages": {"Markdown": {"markdown_preview_font_size": 14}}}),
    override_legacy_key: json!({"macos": {"markdown_preview_theme": "Dark"}}) => json!({"macos": {"markdown_preview": {"theme": "Dark"}}}),
    profile_legacy_key: json!({"profiles": {"work": {"markdown_preview_font_size": 12}}}) => json!({"profiles": {"work": {"markdown_preview": {"font_size": 12}}}}),
    profile_settings_legacy_key: json!({"profiles": {"work": {"settings": {"markdown_preview_code_font_family": "Mono"}}}}) => json!({"profiles": {"work": {"settings": {"markdown_preview": {"code_font_family": "Mono"}}}}}),
    markdown_preview_non_object_root_unchanged: json!(null) => json!(null),
);

#[test]
fn settings_migration_empty_input_returns_none() {
    assert_eq!(migrate_settings("").unwrap(), None);
}

#[test]
fn settings_migration_whitespace_input_returns_none() {
    assert_eq!(migrate_settings("   \n\t ").unwrap(), None);
}

#[test]
fn settings_migration_invalid_json_errors() {
    assert!(migrate_settings("{").is_err());
}

#[test]
fn settings_migration_invalid_json_array_errors() {
    assert!(migrate_settings("[1, 2").is_err());
}

#[test]
fn keymap_migration_empty_input_returns_none() {
    assert_eq!(migrate_keymap("").unwrap(), None);
}

#[test]
fn keymap_migration_whitespace_input_returns_none() {
    assert_eq!(migrate_keymap("\n  \n").unwrap(), None);
}

#[test]
fn keymap_migration_invalid_json_is_tolerated() {
    assert_eq!(migrate_keymap("[{").unwrap(), None);
}

#[test]
fn settings_migration_idempotent_on_modern_config() {
    let input = r#"{"auto_indent":"syntax_aware","file_finder":{"include_ignored":"smart"},"agent":{"tool_permissions":{"default":"allow"}}}"#;
    assert_eq!(migrate_settings(input).unwrap(), None);
}

#[test]
fn keymap_migration_leaves_already_migrated_bindings_unchanged() {
    let input = r#"[{"context":"Editor","bindings":{"ctrl-a":"workspace::ActivatePaneLeft"}}]"#;
    assert_eq!(migrate_keymap(input).unwrap(), None);
}

#[test]
fn edit_prediction_provider_setting_migrated() {
    let input = r#"{"features":{"inline_completion_provider":"sweep"}}"#;
    let output = migrate_edit_prediction_provider_settings(input).unwrap();
    assert_eq!(
        output.as_deref(),
        Some(r#"{"features":{"edit_prediction_provider":"sweep"}}"#)
    );
}

#[test]
fn edit_prediction_provider_setting_other_parent_unchanged() {
    let input = r#"{"other":{"inline_completion_provider":"sweep"}}"#;
    assert_eq!(
        migrate_edit_prediction_provider_settings(input).unwrap(),
        None
    );
}

#[test]
fn edit_prediction_provider_setting_other_setting_unchanged() {
    let input = r#"{"features":{"other_setting":"sweep"}}"#;
    assert_eq!(
        migrate_edit_prediction_provider_settings(input).unwrap(),
        None
    );
}

#[test]
fn edit_prediction_provider_setting_invalid_json_is_tolerated() {
    assert_eq!(
        migrate_edit_prediction_provider_settings("{").unwrap(),
        None
    );
}

#[test]
fn edit_prediction_provider_setting_empty_returns_none() {
    assert_eq!(migrate_edit_prediction_provider_settings("").unwrap(), None);
}

#[test]
fn migrate_direct_function_on_non_object_noop() {
    let mut value = json!(42);
    migrations::m_2026_08_17::make_git_gutter_width_an_enum(&mut value).unwrap();
    assert_eq!(value, json!(42));
}

#[test]
fn migrate_direct_function_returns_none_for_equal_text() {
    let input = r#"{"features":{"edit_prediction_provider":"sweep"}}"#;
    assert_eq!(
        migrate(
            input,
            EDIT_PREDICTION_TEST_PATTERNS,
            &EDIT_PREDICTION_SETTINGS_MIGRATION_QUERY
        )
        .unwrap(),
        None
    );
}

#[test]
fn run_migrations_noop_callback_returns_none() {
    let result = run_migrations(
        r#"{"a":1}"#,
        &[MigrationType::Json(
            migrations::m_2026_08_17::make_git_gutter_width_an_enum,
        )],
    )
    .unwrap();
    assert_eq!(result, None);
}

#[test]
fn run_migrations_empty_string_returns_none() {
    let result = run_migrations(
        "",
        &[MigrationType::Json(
            migrations::m_2026_08_17::make_git_gutter_width_an_enum,
        )],
    )
    .unwrap();
    assert_eq!(result, None);
}

#[test]
fn run_migrations_whitespace_string_returns_none() {
    let result = run_migrations(
        "  \n ",
        &[MigrationType::Json(
            migrations::m_2026_08_17::make_git_gutter_width_an_enum,
        )],
    )
    .unwrap();
    assert_eq!(result, None);
}

#[test]
fn run_migrations_json_chain_applies_sequentially() {
    let result = run_migrations(
        r#"{"project_panel":{"folder_icons":true},"markdown_preview_font_size":14}"#,
        &[
            MigrationType::Json(migrations::m_2026_08_26::rename_folder_icons_to_folder_indicator),
            MigrationType::Json(migrations::m_2026_08_30::nest_markdown_preview_settings),
        ],
    )
    .unwrap()
    .unwrap();
    let value: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(value["project_panel"]["folder_indicator"], json!("icon"));
    assert_eq!(value["markdown_preview"]["font_size"], json!(14));
    assert!(value["project_panel"].get("folder_icons").is_none());
    assert!(value.get("markdown_preview_font_size").is_none());
}

#[test]
fn migrate_settings_nested_override_keys_all_processed() {
    let mut value = json!({
        "dev": {"auto_indent": true},
        "nightly": {"auto_indent": false},
        "preview": {"auto_indent": true},
        "stable": {"auto_indent": false},
        "macos": {"auto_indent": true},
        "linux": {"auto_indent": false},
        "windows": {"auto_indent": true},
    });
    migrations::m_2025_01_27::make_auto_indent_an_enum(&mut value).unwrap();
    assert_eq!(value["dev"]["auto_indent"], json!("syntax_aware"));
    assert_eq!(value["nightly"]["auto_indent"], json!("none"));
    assert_eq!(value["preview"]["auto_indent"], json!("syntax_aware"));
    assert_eq!(value["stable"]["auto_indent"], json!("none"));
    assert_eq!(value["macos"]["auto_indent"], json!("syntax_aware"));
    assert_eq!(value["linux"]["auto_indent"], json!("none"));
    assert_eq!(value["windows"]["auto_indent"], json!("syntax_aware"));
}

#[test]
fn migrate_settings_root_and_profile_same_callback() {
    let mut value = json!({
        "windows": {"project_panel": {"folder_icons": true}},
        "profiles": {
            "a": {"project_panel": {"folder_icons": false}},
            "b": {"settings": {"project_panel": {"folder_icons": true}}}
        }
    });
    migrations::m_2026_08_26::rename_folder_icons_to_folder_indicator(&mut value).unwrap();
    assert_eq!(
        value["windows"]["project_panel"]["folder_indicator"],
        json!("icon")
    );
    assert_eq!(
        value["profiles"]["a"]["project_panel"]["folder_indicator"],
        json!("chevron")
    );
    assert_eq!(
        value["profiles"]["b"]["settings"]["project_panel"]["folder_indicator"],
        json!("icon")
    );
}

error_cases!(
    migrations::m_2025_10_02::remove_formatters_on_save,
    format_on_save_conflict_message_names_formatter_key: json!({"format_on_save": "x", "formatter": "y"}) => "formatter",
    format_on_save_conflict_message_names_deprecated_setting: json!({"format_on_save": "x", "formatter": "y"}) => "Setting formatters in both",
    format_on_save_conflict_message_in_profile: json!({"profiles": {"work": {"format_on_save": "x", "formatter": "y"}}}) => "profiles.work.format_on_save",
    format_on_save_conflict_message_in_release_override: json!({"nightly": {"format_on_save": "x", "formatter": "y"}}) => "nightly.format_on_save",
);

error_cases!(
    migrations::m_2025_10_16::restore_code_actions_on_format,
    restore_invalid_code_actions_in_platform_override: json!({"macos": {"code_actions_on_format": "x", "formatter": {"code_action": "a"}}}) => "macos.code_actions_on_format",
    restore_invalid_code_action_in_profile: json!({"profiles": {"work": {"formatter": {"code_action": []}}}}) => "profiles.work.formatter",
);

#[test]
fn migrate_tool_permission_defaults_idempotent() {
    let mut value = json!({"agent": {"always_allow_tool_actions": true, "tool_permissions": {"default_mode": "confirm"}}});
    migrations::m_2026_02_04::migrate_tool_permission_defaults(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_02_04::migrate_tool_permission_defaults(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn restore_code_actions_preserves_multiple_actions_in_order() {
    let mut value =
        json!({"formatter": [{"code_action": "a"}, {"code_action": "b"}, {"code_action": "c"}]});
    migrations::m_2025_10_16::restore_code_actions_on_format(&mut value).unwrap();
    assert_eq!(
        value,
        json!({"formatter": [], "code_actions_on_format": {"a": true, "b": true, "c": true}})
    );
}

#[test]
fn flatten_code_actions_formatter_is_idempotent() {
    let mut value = json!({"formatter": {"code_actions": {"a": true, "b": true}}});
    migrations::m_2025_10_01::flatten_code_actions_formatters(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_10_01::flatten_code_actions_formatters(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn migrate_builtin_agent_servers_is_idempotent() {
    let mut value =
        json!({"agent_servers": {"gemini": {"env": {"A": "1"}}, "claude": {}, "codex": {}}});
    migrations::m_2026_02_25::migrate_builtin_agent_servers_to_registry(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_02_25::migrate_builtin_agent_servers_to_registry(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn nest_markdown_preview_is_idempotent() {
    let mut value = json!({"markdown_preview_font_size": 14, "markdown_preview_theme": "Dark"});
    migrations::m_2026_08_30::nest_markdown_preview_settings(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_08_30::nest_markdown_preview_settings(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn make_file_finder_include_ignored_is_idempotent() {
    let mut value = json!({"file_finder": {"include_ignored": true}});
    migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_10_17::make_file_finder_include_ignored_an_enum(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn make_relative_line_numbers_is_idempotent() {
    let mut value = json!({"relative_line_numbers": false});
    migrations::m_2025_10_21::make_relative_line_numbers_an_enum(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_10_21::make_relative_line_numbers_an_enum(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn make_auto_indent_is_idempotent() {
    let mut value = json!({"auto_indent": true, "languages": {"Rust": {"auto_indent": false}}});
    migrations::m_2025_01_27::make_auto_indent_an_enum(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_01_27::make_auto_indent_an_enum(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn make_git_gutter_width_is_idempotent() {
    let mut value = json!({"gutter": {"git_gutter_width": 10}});
    migrations::m_2026_08_17::make_git_gutter_width_an_enum(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_08_17::make_git_gutter_width_an_enum(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn rename_web_search_is_idempotent() {
    let mut value = json!({"agent": {"tool_permissions": {"tools": {"web_search": {}}}}});
    migrations::m_2026_04_10::rename_web_search_to_search_web(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_04_10::rename_web_search_to_search_web(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn promote_show_branch_icon_is_idempotent() {
    let mut value = json!({"title_bar": {"show_branch_icon": true}});
    migrations::m_2026_04_17::promote_show_branch_icon_true_to_show_branch_status_icon(&mut value)
        .unwrap();
    let once = value.clone();
    migrations::m_2026_04_17::promote_show_branch_icon_true_to_show_branch_status_icon(&mut value)
        .unwrap();
    assert_eq!(once, value);
}

#[test]
fn rename_folder_icons_is_idempotent() {
    let mut value = json!({"project_panel": {"folder_icons": true}});
    migrations::m_2026_08_26::rename_folder_icons_to_folder_indicator(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_08_26::rename_folder_icons_to_folder_indicator(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn restructure_profiles_is_idempotent() {
    let mut value = json!({"profiles": {"work": {"tab_size": 2}}});
    migrations::m_2026_04_01::restructure_profiles_with_settings_key(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_04_01::restructure_profiles_with_settings_key(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn make_play_sound_is_idempotent() {
    let mut value = json!({"agent": {"play_sound_when_agent_done": true}});
    migrations::m_2026_03_30::make_play_sound_when_agent_done_an_enum(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_03_30::make_play_sound_when_agent_done_an_enum(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn migrate_experimental_provider_is_idempotent() {
    let mut value = json!({"edit_predictions": {"provider": {"experimental": "zeta2"}}});
    migrations::m_2026_02_03::migrate_experimental_sweep_mercury(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2026_02_03::migrate_experimental_sweep_mercury(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn remove_context_server_source_is_idempotent() {
    let mut value = json!({"context_servers": {"a": {"source": "builtin"}}});
    migrations::m_2025_11_25::remove_context_server_source(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_11_25::remove_context_server_source(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn remove_formatters_on_save_is_idempotent() {
    let mut value = json!({"format_on_save": {"code_actions": {"a": true}}});
    migrations::m_2025_10_02::remove_formatters_on_save(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_10_02::remove_formatters_on_save(&mut value).unwrap();
    assert_eq!(once, value);
}

#[test]
fn restore_code_actions_on_format_is_idempotent() {
    let mut value = json!({"formatter": {"code_action": "a"}});
    migrations::m_2025_10_16::restore_code_actions_on_format(&mut value).unwrap();
    let once = value.clone();
    migrations::m_2025_10_16::restore_code_actions_on_format(&mut value).unwrap();
    assert_eq!(once, value);
}
