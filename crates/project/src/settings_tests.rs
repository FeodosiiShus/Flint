#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1796 lines")
)]
use std::time::Duration;

use collections::HashMap;
use gpui::{TestAppContext, UpdateGlobal};
use lsp::LanguageServerName;
use rpc::proto;
use settings::{
    DelayMs, DiagnosticSeverityContent, LocalSettingsKind,
    NodeBinarySettings as NodeBinarySettingsContent, Settings as _, SettingsStore,
};

use crate::project_settings::{
    BlameSettings, BranchPickerSettings, DapBinary, DapSettings, DiagnosticSeverity,
    GitEnabledSettings, GitPathStyle, GitSettings, GlobalLspSettings, GoToDiagnosticSeverity,
    GoToDiagnosticSeverityFilter, InlineBlameSettings, LspPullDiagnosticsSettings,
    MergeToolSettings, NodeBinarySettings, ProjectSettings, local_settings_kind_from_proto,
    local_settings_kind_to_proto,
};

#[test]
fn global_lsp_default_request_timeout() {
    assert_eq!(GlobalLspSettings::default().request_timeout, 120);
}

#[test]
fn global_lsp_default_max_buffer_line_length() {
    assert_eq!(GlobalLspSettings::default().max_buffer_line_length, 20_000);
}

#[test]
fn global_lsp_default_notification_timeout() {
    assert_eq!(
        GlobalLspSettings::default()
            .notifications
            .dismiss_timeout_ms,
        Some(5000)
    );
}

#[test]
fn global_lsp_default_semantic_rules_empty() {
    assert!(
        GlobalLspSettings::default()
            .semantic_token_rules
            .rules
            .is_empty()
    );
}

#[test]
fn global_lsp_timeout_zero_is_zero() {
    let settings = GlobalLspSettings {
        request_timeout: 0,
        ..Default::default()
    };
    assert_eq!(settings.get_request_timeout(), Duration::ZERO);
}

#[test]
fn global_lsp_timeout_one_second() {
    let settings = GlobalLspSettings {
        request_timeout: 1,
        ..Default::default()
    };
    assert_eq!(settings.get_request_timeout(), Duration::from_secs(1));
}

#[test]
fn global_lsp_timeout_120_seconds() {
    assert_eq!(
        GlobalLspSettings::default().get_request_timeout(),
        Duration::from_secs(120)
    );
}

#[test]
fn global_lsp_timeout_custom() {
    let settings = GlobalLspSettings {
        request_timeout: 3600,
        ..Default::default()
    };
    assert_eq!(settings.get_request_timeout(), Duration::from_secs(3600));
}

#[test]
fn diagnostic_severity_off_maps_to_none() {
    assert_eq!(DiagnosticSeverity::Off.into_lsp(), None);
}

#[test]
fn diagnostic_severity_error_maps_to_lsp_error() {
    assert_eq!(
        DiagnosticSeverity::Error.into_lsp(),
        Some(lsp::DiagnosticSeverity::ERROR)
    );
}

#[test]
fn diagnostic_severity_warning_maps_to_lsp_warning() {
    assert_eq!(
        DiagnosticSeverity::Warning.into_lsp(),
        Some(lsp::DiagnosticSeverity::WARNING)
    );
}

#[test]
fn diagnostic_severity_info_maps_to_lsp_information() {
    assert_eq!(
        DiagnosticSeverity::Info.into_lsp(),
        Some(lsp::DiagnosticSeverity::INFORMATION)
    );
}

#[test]
fn diagnostic_severity_hint_maps_to_lsp_hint() {
    assert_eq!(
        DiagnosticSeverity::Hint.into_lsp(),
        Some(lsp::DiagnosticSeverity::HINT)
    );
}

macro_rules! severity_content_case {
    ($name:ident, $content:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(DiagnosticSeverity::from($content), $expected);
        }
    };
}

severity_content_case!(
    severity_content_off,
    DiagnosticSeverityContent::Off,
    DiagnosticSeverity::Off
);
severity_content_case!(
    severity_content_error,
    DiagnosticSeverityContent::Error,
    DiagnosticSeverity::Error
);
severity_content_case!(
    severity_content_warning,
    DiagnosticSeverityContent::Warning,
    DiagnosticSeverity::Warning
);
severity_content_case!(
    severity_content_info,
    DiagnosticSeverityContent::Info,
    DiagnosticSeverity::Info
);
severity_content_case!(
    severity_content_hint,
    DiagnosticSeverityContent::Hint,
    DiagnosticSeverity::Hint
);
severity_content_case!(
    severity_content_all_becomes_hint,
    DiagnosticSeverityContent::All,
    DiagnosticSeverity::Hint
);

#[test]
fn diagnostic_severity_order_is_ascending_by_verbosity() {
    assert!(DiagnosticSeverity::Off < DiagnosticSeverity::Error);
    assert!(DiagnosticSeverity::Error < DiagnosticSeverity::Warning);
    assert!(DiagnosticSeverity::Warning < DiagnosticSeverity::Info);
    assert!(DiagnosticSeverity::Info < DiagnosticSeverity::Hint);
}

macro_rules! goto_from_lsp_case {
    ($name:ident, $lsp:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(GoToDiagnosticSeverity::from($lsp), $expected);
        }
    };
}

goto_from_lsp_case!(
    goto_from_lsp_error,
    lsp::DiagnosticSeverity::ERROR,
    GoToDiagnosticSeverity::Error
);
goto_from_lsp_case!(
    goto_from_lsp_warning,
    lsp::DiagnosticSeverity::WARNING,
    GoToDiagnosticSeverity::Warning
);
goto_from_lsp_case!(
    goto_from_lsp_information,
    lsp::DiagnosticSeverity::INFORMATION,
    GoToDiagnosticSeverity::Information
);
goto_from_lsp_case!(
    goto_from_lsp_hint,
    lsp::DiagnosticSeverity::HINT,
    GoToDiagnosticSeverity::Hint
);

#[test]
fn goto_diagnostic_severity_min_is_hint() {
    assert_eq!(GoToDiagnosticSeverity::min(), GoToDiagnosticSeverity::Hint);
}

#[test]
fn goto_diagnostic_severity_max_is_error() {
    assert_eq!(GoToDiagnosticSeverity::max(), GoToDiagnosticSeverity::Error);
}

#[test]
fn goto_diagnostic_severity_ordering() {
    assert!(GoToDiagnosticSeverity::Error > GoToDiagnosticSeverity::Warning);
    assert!(GoToDiagnosticSeverity::Warning > GoToDiagnosticSeverity::Information);
    assert!(GoToDiagnosticSeverity::Information > GoToDiagnosticSeverity::Hint);
}

macro_rules! filter_only_case {
    ($name:ident, $target:expr, $severity:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let filter = GoToDiagnosticSeverityFilter::Only($target);
            assert_eq!(filter.matches($severity), $expected);
        }
    };
}

filter_only_case!(
    only_error_matches_error,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::ERROR,
    true
);
filter_only_case!(
    only_error_rejects_warning,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_only_case!(
    only_error_rejects_information,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_only_case!(
    only_error_rejects_hint,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_only_case!(
    only_warning_rejects_error,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_only_case!(
    only_warning_matches_warning,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::WARNING,
    true
);
filter_only_case!(
    only_warning_rejects_information,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_only_case!(
    only_warning_rejects_hint,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_only_case!(
    only_information_rejects_error,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_only_case!(
    only_information_rejects_warning,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_only_case!(
    only_information_matches_information,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::INFORMATION,
    true
);
filter_only_case!(
    only_information_rejects_hint,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_only_case!(
    only_hint_rejects_error,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_only_case!(
    only_hint_rejects_warning,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_only_case!(
    only_hint_rejects_information,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_only_case!(
    only_hint_matches_hint,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::HINT,
    true
);

macro_rules! filter_range_case {
    ($name:ident, $min:expr, $max:expr, $severity:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let filter = GoToDiagnosticSeverityFilter::Range {
                min: $min,
                max: $max,
            };
            assert_eq!(filter.matches($severity), $expected);
        }
    };
}

filter_range_case!(
    range_all_error,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::ERROR,
    true
);
filter_range_case!(
    range_all_warning,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::WARNING,
    true
);
filter_range_case!(
    range_all_information,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::INFORMATION,
    true
);
filter_range_case!(
    range_all_hint,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::HINT,
    true
);
filter_range_case!(
    range_error_only_error,
    GoToDiagnosticSeverity::Error,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::ERROR,
    true
);
filter_range_case!(
    range_error_only_warning,
    GoToDiagnosticSeverity::Error,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_range_case!(
    range_error_only_information,
    GoToDiagnosticSeverity::Error,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_range_case!(
    range_error_only_hint,
    GoToDiagnosticSeverity::Error,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_range_case!(
    range_error_to_warning_error,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::ERROR,
    true
);
filter_range_case!(
    range_error_to_warning_warning,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::WARNING,
    true
);
filter_range_case!(
    range_error_to_warning_information,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_range_case!(
    range_error_to_warning_hint,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Error,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_range_case!(
    range_info_to_warning_error,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_range_case!(
    range_info_to_warning_warning,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::WARNING,
    true
);
filter_range_case!(
    range_info_to_warning_information,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::INFORMATION,
    true
);
filter_range_case!(
    range_info_to_warning_hint,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_range_case!(
    range_hint_to_info_error,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_range_case!(
    range_hint_to_info_warning,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_range_case!(
    range_hint_to_info_information,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::INFORMATION,
    true
);
filter_range_case!(
    range_hint_to_info_hint,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::HINT,
    true
);
filter_range_case!(
    range_hint_only_error,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_range_case!(
    range_hint_only_warning,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_range_case!(
    range_hint_only_information,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_range_case!(
    range_hint_only_hint,
    GoToDiagnosticSeverity::Hint,
    GoToDiagnosticSeverity::Hint,
    lsp::DiagnosticSeverity::HINT,
    true
);
filter_range_case!(
    range_information_only_error,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_range_case!(
    range_information_only_warning,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::WARNING,
    false
);
filter_range_case!(
    range_information_only_information,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::INFORMATION,
    true
);
filter_range_case!(
    range_information_only_hint,
    GoToDiagnosticSeverity::Information,
    GoToDiagnosticSeverity::Information,
    lsp::DiagnosticSeverity::HINT,
    false
);
filter_range_case!(
    range_warning_only_error,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::ERROR,
    false
);
filter_range_case!(
    range_warning_only_warning,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::WARNING,
    true
);
filter_range_case!(
    range_warning_only_information,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::INFORMATION,
    false
);
filter_range_case!(
    range_warning_only_hint,
    GoToDiagnosticSeverity::Warning,
    GoToDiagnosticSeverity::Warning,
    lsp::DiagnosticSeverity::HINT,
    false
);

#[test]
fn goto_diagnostic_filter_default_is_full_range() {
    assert_eq!(
        GoToDiagnosticSeverityFilter::default(),
        GoToDiagnosticSeverityFilter::Range {
            min: GoToDiagnosticSeverity::Hint,
            max: GoToDiagnosticSeverity::Error,
        }
    );
}

#[test]
fn branch_picker_default_shows_author_name() {
    assert!(BranchPickerSettings::default().show_author_name);
}

#[test]
fn branch_picker_missing_field_deserializes_false() {
    let parsed: BranchPickerSettings = serde_json::from_str("{}").unwrap();
    assert!(!parsed.show_author_name);
}

#[test]
fn branch_picker_deserializes_true() {
    let parsed: BranchPickerSettings =
        serde_json::from_str(r#"{"show_author_name": true}"#).unwrap();
    assert!(parsed.show_author_name);
}

#[test]
fn branch_picker_deserializes_false() {
    let parsed: BranchPickerSettings =
        serde_json::from_str(r#"{"show_author_name": false}"#).unwrap();
    assert!(!parsed.show_author_name);
}

#[test]
fn branch_picker_serializes_true() {
    let serialized = serde_json::to_string(&BranchPickerSettings {
        show_author_name: true,
    })
    .unwrap();
    assert_eq!(serialized, r#"{"show_author_name":true}"#);
}

#[test]
fn branch_picker_serializes_false() {
    let serialized = serde_json::to_string(&BranchPickerSettings {
        show_author_name: false,
    })
    .unwrap();
    assert_eq!(serialized, r#"{"show_author_name":false}"#);
}

#[test]
fn lsp_pull_diagnostics_deserializes_defaults() {
    let settings: LspPullDiagnosticsSettings =
        serde_json::from_str(r#"{"enabled":true,"debounce_ms":50}"#).unwrap();
    assert!(settings.enabled);
    assert_eq!(settings.debounce_ms, 50);
}

#[test]
fn lsp_pull_diagnostics_deserializes_disabled_zero_debounce() {
    let settings: LspPullDiagnosticsSettings =
        serde_json::from_str(r#"{"enabled":false,"debounce_ms":0}"#).unwrap();
    assert!(!settings.enabled);
    assert_eq!(settings.debounce_ms, 0);
}

#[test]
fn lsp_pull_diagnostics_serializes_roundtrip() {
    let original = LspPullDiagnosticsSettings {
        enabled: false,
        debounce_ms: 125,
    };
    let json = serde_json::to_string(&original).unwrap();
    let restored: LspPullDiagnosticsSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn lsp_pull_diagnostics_serialized_field_names() {
    let json = serde_json::to_string(&LspPullDiagnosticsSettings {
        enabled: true,
        debounce_ms: 50,
    })
    .unwrap();
    assert_eq!(json, r#"{"enabled":true,"debounce_ms":50}"#);
}

#[test]
fn node_binary_settings_default_is_empty() {
    let settings = NodeBinarySettings::default();
    assert_eq!(settings.path, None);
    assert_eq!(settings.npm_path, None);
    assert!(!settings.ignore_system_version);
}

#[test]
fn node_binary_settings_deserializes_paths() {
    let settings: NodeBinarySettings = serde_json::from_str(
        r#"{"path":"/opt/node","npm_path":"/opt/npm","ignore_system_version":true}"#,
    )
    .unwrap();
    assert_eq!(settings.path.as_deref(), Some("/opt/node"));
    assert_eq!(settings.npm_path.as_deref(), Some("/opt/npm"));
    assert!(settings.ignore_system_version);
}

#[test]
fn node_binary_settings_serializes_roundtrip() {
    let original = NodeBinarySettings {
        path: Some("/usr/local/bin/node".to_string()),
        npm_path: Some("/usr/local/bin/npm".to_string()),
        ignore_system_version: true,
    };
    let json = serde_json::to_string(&original).unwrap();
    let restored: NodeBinarySettings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn node_binary_settings_deserializes_missing_option_fields() {
    let settings: NodeBinarySettings =
        serde_json::from_str(r#"{"ignore_system_version":false}"#).unwrap();
    assert_eq!(settings.path, None);
    assert_eq!(settings.npm_path, None);
    assert!(!settings.ignore_system_version);
}

#[test]
fn node_binary_settings_rejects_missing_bool_field() {
    assert!(serde_json::from_str::<NodeBinarySettings>("{}").is_err());
}

#[test]
fn node_binary_settings_from_settings_content_default_ignore() {
    let content = NodeBinarySettingsContent {
        path: Some("/custom/node".to_string()),
        npm_path: None,
        ignore_system_version: None,
    };
    let settings = NodeBinarySettings::from(content);
    assert_eq!(settings.path.as_deref(), Some("/custom/node"));
    assert_eq!(settings.npm_path, None);
    assert!(!settings.ignore_system_version);
}

#[test]
fn node_binary_settings_from_settings_content_true_ignore() {
    let content = NodeBinarySettingsContent {
        path: None,
        npm_path: None,
        ignore_system_version: Some(true),
    };
    assert!(NodeBinarySettings::from(content).ignore_system_version);
}

#[test]
fn node_binary_settings_from_settings_content_false_ignore() {
    let content = NodeBinarySettingsContent {
        path: None,
        npm_path: None,
        ignore_system_version: Some(false),
    };
    assert!(!NodeBinarySettings::from(content).ignore_system_version);
}

#[test]
fn node_binary_settings_from_settings_content_preserves_npm_path() {
    let content = NodeBinarySettingsContent {
        path: Some("/node".to_string()),
        npm_path: Some("/npm".to_string()),
        ignore_system_version: Some(false),
    };
    let settings = NodeBinarySettings::from(content);
    assert_eq!(settings.path.as_deref(), Some("/node"));
    assert_eq!(settings.npm_path.as_deref(), Some("/npm"));
}

#[test]
fn git_path_style_default_is_file_name_first() {
    assert_eq!(GitPathStyle::default(), GitPathStyle::FileNameFirst);
}

#[test]
fn git_path_style_converts_file_name_first() {
    let converted: GitPathStyle = settings::GitPathStyle::FileNameFirst.into();
    assert_eq!(converted, GitPathStyle::FileNameFirst);
}

#[test]
fn git_path_style_converts_file_path_first() {
    let converted: GitPathStyle = settings::GitPathStyle::FilePathFirst.into();
    assert_eq!(converted, GitPathStyle::FilePathFirst);
}

#[test]
fn git_path_style_variants_differ() {
    assert_ne!(GitPathStyle::FileNameFirst, GitPathStyle::FilePathFirst);
}

fn git_settings_with_inline_blame(delay_ms: u64, enabled: bool) -> GitSettings {
    GitSettings {
        enabled: GitEnabledSettings {
            status: true,
            diff: true,
        },
        git_gutter: settings::GitGutterSetting::TrackedFiles,
        gutter_debounce: 0,
        inline_blame: InlineBlameSettings {
            enabled,
            delay_ms: DelayMs(delay_ms),
            padding: 7,
            min_column: 0,
            show_commit_summary: false,
        },
        blame: BlameSettings { show_avatar: true },
        branch_picker: BranchPickerSettings {
            show_author_name: true,
        },
        merge_tool: MergeToolSettings {
            auto_apply_non_conflicting: false,
        },
        hunk_style: settings::GitHunkStyleSetting::StagedHollow,
        diff_base: settings::GitDiffBaseSetting::Head,
        path_style: GitPathStyle::FileNameFirst,
        show_stage_restore_buttons: true,
        worktree_directory: "../worktrees".to_string(),
        protected_branches: vec!["master".to_string(), "main".to_string()],
        restore_workspace_on_branch_switch: true,
    }
}

#[test]
fn git_inline_blame_delay_zero_is_none() {
    assert_eq!(
        git_settings_with_inline_blame(0, true).inline_blame_delay(),
        None
    );
}

#[test]
fn git_inline_blame_delay_one_millisecond() {
    assert_eq!(
        git_settings_with_inline_blame(1, true).inline_blame_delay(),
        Some(Duration::from_millis(1))
    );
}

#[test]
fn git_inline_blame_delay_250_milliseconds() {
    assert_eq!(
        git_settings_with_inline_blame(250, true).inline_blame_delay(),
        Some(Duration::from_millis(250))
    );
}

#[test]
fn git_inline_blame_delay_1000_milliseconds() {
    assert_eq!(
        git_settings_with_inline_blame(1000, true).inline_blame_delay(),
        Some(Duration::from_millis(1000))
    );
}

#[test]
fn git_inline_blame_delay_ignores_enabled_flag() {
    assert_eq!(
        git_settings_with_inline_blame(500, false).inline_blame_delay(),
        Some(Duration::from_millis(500))
    );
}

#[test]
fn dap_settings_none_binary_is_default() {
    let content = settings::DapSettingsContent {
        binary: None,
        args: None,
        env: None,
    };
    let settings = DapSettings::from(content);
    assert!(matches!(settings.binary, DapBinary::Default));
}

#[test]
fn dap_settings_custom_binary_is_preserved() {
    let content = settings::DapSettingsContent {
        binary: Some("/usr/bin/lldb-dap".to_string()),
        args: None,
        env: None,
    };
    let settings = DapSettings::from(content);
    match settings.binary {
        DapBinary::Custom(path) => assert_eq!(path, "/usr/bin/lldb-dap"),
        DapBinary::Default => panic!("expected custom binary"),
    }
}

#[test]
fn dap_settings_args_are_preserved() {
    let content = settings::DapSettingsContent {
        binary: None,
        args: Some(vec!["--one".to_string(), "--two".to_string()]),
        env: None,
    };
    let settings = DapSettings::from(content);
    assert_eq!(
        settings.args,
        Some(vec!["--one".to_string(), "--two".to_string()])
    );
}

#[test]
fn dap_settings_env_is_preserved() {
    let env = HashMap::from_iter([("KEY".to_string(), "VALUE".to_string())]);
    let content = settings::DapSettingsContent {
        binary: None,
        args: None,
        env: Some(env.clone()),
    };
    let settings = DapSettings::from(content);
    assert_eq!(settings.env, Some(env));
}

#[test]
fn dap_settings_none_args_and_env() {
    let content = settings::DapSettingsContent {
        binary: None,
        args: None,
        env: None,
    };
    let settings = DapSettings::from(content);
    assert_eq!(settings.args, None);
    assert_eq!(settings.env, None);
}

#[test]
fn local_settings_kind_from_proto_settings() {
    assert_eq!(
        local_settings_kind_from_proto(proto::LocalSettingsKind::Settings),
        Some(LocalSettingsKind::Settings)
    );
}

#[test]
fn local_settings_kind_from_proto_editorconfig() {
    assert_eq!(
        local_settings_kind_from_proto(proto::LocalSettingsKind::Editorconfig),
        Some(LocalSettingsKind::Editorconfig)
    );
}

#[test]
fn local_settings_kind_from_proto_tasks_is_none() {
    assert_eq!(
        local_settings_kind_from_proto(proto::LocalSettingsKind::Tasks),
        None
    );
}

#[test]
fn local_settings_kind_from_proto_debug_is_none() {
    assert_eq!(
        local_settings_kind_from_proto(proto::LocalSettingsKind::Debug),
        None
    );
}

#[test]
fn local_settings_kind_to_proto_settings() {
    assert_eq!(
        local_settings_kind_to_proto(LocalSettingsKind::Settings),
        proto::LocalSettingsKind::Settings
    );
}

#[test]
fn local_settings_kind_to_proto_editorconfig() {
    assert_eq!(
        local_settings_kind_to_proto(LocalSettingsKind::Editorconfig),
        proto::LocalSettingsKind::Editorconfig
    );
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
    });
}

fn update_settings(cx: &mut TestAppContext, update: impl FnOnce(&mut settings::SettingsContent)) {
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, update);
        });
    });
    cx.run_until_parked();
}

fn with_default_settings(cx: &mut TestAppContext, check: impl FnOnce(&ProjectSettings)) {
    init_test(cx);
    cx.update(|cx| check(ProjectSettings::get_global(cx)));
}

#[gpui::test]
fn default_git_status_enabled(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| assert!(settings.git.enabled.status));
}

#[gpui::test]
fn default_git_diff_enabled(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| assert!(settings.git.enabled.diff));
}

#[gpui::test]
fn default_git_gutter_tracked_files(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(
            settings.git.git_gutter,
            settings::GitGutterSetting::TrackedFiles
        );
    });
}

#[gpui::test]
fn default_git_gutter_debounce_zero(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| assert_eq!(settings.git.gutter_debounce, 0));
}

#[gpui::test]
fn default_inline_blame_enabled(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| assert!(settings.git.inline_blame.enabled));
}

#[gpui::test]
fn default_inline_blame_delay_500(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.git.inline_blame.delay_ms.0, 500);
    });
}

#[gpui::test]
fn default_inline_blame_padding_and_columns(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.git.inline_blame.padding, 7);
        assert_eq!(settings.git.inline_blame.min_column, 0);
    });
}

#[gpui::test]
fn default_inline_blame_show_commit_summary(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.git.inline_blame.show_commit_summary);
    });
}

#[gpui::test]
fn default_blame_show_avatar(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| assert!(settings.git.blame.show_avatar));
}

#[gpui::test]
fn default_branch_picker_show_author_name(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.git.branch_picker.show_author_name);
    });
}

#[gpui::test]
fn default_merge_tool_auto_apply_false(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(!settings.git.merge_tool.auto_apply_non_conflicting);
    });
}

#[gpui::test]
fn default_git_hunk_style(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(
            settings.git.hunk_style,
            settings::GitHunkStyleSetting::StagedHollow
        );
    });
}

#[gpui::test]
fn default_git_diff_base_head(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.git.diff_base, settings::GitDiffBaseSetting::Head);
    });
}

#[gpui::test]
fn default_git_path_style(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.git.path_style, GitPathStyle::FileNameFirst);
    });
}

#[gpui::test]
fn default_git_show_stage_restore_buttons(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.git.show_stage_restore_buttons);
    });
}

#[gpui::test]
fn default_git_worktree_directory(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.git.worktree_directory, "../worktrees");
    });
}

#[gpui::test]
fn default_git_protected_branches(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(
            settings.git.protected_branches,
            vec!["master".to_string(), "main".to_string()]
        );
    });
}

#[gpui::test]
fn default_git_restore_workspace_on_branch_switch(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.git.restore_workspace_on_branch_switch);
    });
}

#[gpui::test]
fn default_diagnostics_include_warnings(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.diagnostics.include_warnings)
    });
}

#[gpui::test]
fn default_lsp_pull_diagnostics(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.diagnostics.lsp_pull_diagnostics.enabled);
        assert_eq!(settings.diagnostics.lsp_pull_diagnostics.debounce_ms, 50);
    });
}

#[gpui::test]
fn default_inline_diagnostics(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(!settings.diagnostics.inline.enabled);
        assert_eq!(settings.diagnostics.inline.update_debounce_ms, 150);
        assert_eq!(settings.diagnostics.inline.padding, 4);
        assert_eq!(settings.diagnostics.inline.min_column, 0);
        assert_eq!(settings.diagnostics.inline.max_severity, None);
    });
}

#[gpui::test]
fn default_global_lsp_settings(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.global_lsp_settings.request_timeout, 120);
        assert_eq!(settings.global_lsp_settings.max_buffer_line_length, 20_000);
        assert_eq!(
            settings
                .global_lsp_settings
                .notifications
                .dismiss_timeout_ms,
            Some(5000)
        );
    });
}

#[gpui::test]
fn default_session_settings(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(settings.session.restore_unsaved_buffers);
        assert!(settings.session.trust_all_worktrees);
    });
}

#[gpui::test]
fn default_node_settings(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.node.path, None);
        assert_eq!(settings.node.npm_path, None);
        assert!(!settings.node.ignore_system_version);
    });
}

#[gpui::test]
fn default_load_direnv_is_direct(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert_eq!(settings.load_direnv, settings::DirenvSettings::Direct);
    });
}

#[gpui::test]
fn default_lsp_map_contains_builtin_servers(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        assert!(
            settings
                .lsp
                .contains_key(&LanguageServerName::from("jdtls"))
        );
        assert!(
            settings
                .lsp
                .contains_key(&LanguageServerName::from("roslyn"))
        );
        assert!(settings.lsp.contains_key(&LanguageServerName::from("tsgo")));
    });
}

#[gpui::test]
fn default_dap_map_contains_codelldb(cx: &mut TestAppContext) {
    with_default_settings(cx, |settings| {
        let codelldb = settings
            .dap
            .get(&dap::adapters::DebugAdapterName::from("CodeLLDB"))
            .unwrap();
        assert_eq!(
            codelldb
                .env
                .as_ref()
                .and_then(|env| env.get("RUST_LOG"))
                .map(String::as_str),
            Some("info")
        );
    });
}

#[gpui::test]
fn update_diagnostics_include_warnings(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings
            .diagnostics
            .get_or_insert_default()
            .include_warnings = Some(false);
    });
    cx.update(|cx| {
        assert!(!ProjectSettings::get_global(cx).diagnostics.include_warnings);
    });
}

#[gpui::test]
fn update_lsp_pull_diagnostics_disabled(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings
            .diagnostics
            .get_or_insert_default()
            .lsp_pull_diagnostics = Some(settings::LspPullDiagnosticsSettingsContent {
            enabled: Some(false),
            debounce_ms: Some(DelayMs(0)),
        });
    });
    cx.update(|cx| {
        let pull = &ProjectSettings::get_global(cx)
            .diagnostics
            .lsp_pull_diagnostics;
        assert!(!pull.enabled);
        assert_eq!(pull.debounce_ms, 0);
    });
}

#[gpui::test]
fn update_inline_diagnostics_fields(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.diagnostics.get_or_insert_default().inline =
            Some(settings::InlineDiagnosticsSettingsContent {
                enabled: Some(true),
                update_debounce_ms: Some(DelayMs(999)),
                padding: Some(12),
                min_column: Some(8),
                max_severity: Some(DiagnosticSeverityContent::Error),
            });
    });
    cx.update(|cx| {
        let inline = &ProjectSettings::get_global(cx).diagnostics.inline;
        assert!(inline.enabled);
        assert_eq!(inline.update_debounce_ms, 999);
        assert_eq!(inline.padding, 12);
        assert_eq!(inline.min_column, 8);
        assert_eq!(inline.max_severity, Some(DiagnosticSeverity::Error));
    });
}

macro_rules! inline_max_severity_case {
    ($name:ident, $content:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            init_test(cx);
            update_settings(cx, |settings| {
                settings.diagnostics.get_or_insert_default().inline =
                    Some(settings::InlineDiagnosticsSettingsContent {
                        max_severity: Some($content),
                        ..Default::default()
                    });
            });
            cx.update(|cx| {
                assert_eq!(
                    ProjectSettings::get_global(cx)
                        .diagnostics
                        .inline
                        .max_severity,
                    Some($expected)
                );
            });
        }
    };
}

inline_max_severity_case!(
    update_inline_max_severity_off,
    DiagnosticSeverityContent::Off,
    DiagnosticSeverity::Off
);
inline_max_severity_case!(
    update_inline_max_severity_error,
    DiagnosticSeverityContent::Error,
    DiagnosticSeverity::Error
);
inline_max_severity_case!(
    update_inline_max_severity_warning,
    DiagnosticSeverityContent::Warning,
    DiagnosticSeverity::Warning
);
inline_max_severity_case!(
    update_inline_max_severity_info,
    DiagnosticSeverityContent::Info,
    DiagnosticSeverity::Info
);
inline_max_severity_case!(
    update_inline_max_severity_hint,
    DiagnosticSeverityContent::Hint,
    DiagnosticSeverity::Hint
);
inline_max_severity_case!(
    update_inline_max_severity_all,
    DiagnosticSeverityContent::All,
    DiagnosticSeverity::Hint
);

#[gpui::test]
fn update_git_disable_all(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().enabled = Some(settings::GitEnabledSettings {
            disable_git: Some(true),
            enable_status: Some(true),
            enable_diff: Some(true),
        });
    });
    cx.update(|cx| {
        let git = &ProjectSettings::get_global(cx).git;
        assert!(!git.enabled.status);
        assert!(!git.enabled.diff);
    });
}

#[gpui::test]
fn update_git_disable_status_only(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().enabled = Some(settings::GitEnabledSettings {
            disable_git: Some(false),
            enable_status: Some(false),
            enable_diff: None,
        });
    });
    cx.update(|cx| {
        let git = &ProjectSettings::get_global(cx).git;
        assert!(!git.enabled.status);
        assert!(git.enabled.diff);
    });
}

#[gpui::test]
fn update_git_disable_diff_only(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().enabled = Some(settings::GitEnabledSettings {
            disable_git: None,
            enable_status: None,
            enable_diff: Some(false),
        });
    });
    cx.update(|cx| {
        let git = &ProjectSettings::get_global(cx).git;
        assert!(git.enabled.status);
        assert!(!git.enabled.diff);
    });
}

#[gpui::test]
fn update_git_gutter_debounce(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().gutter_debounce = Some(250);
    });
    cx.update(|cx| {
        assert_eq!(ProjectSettings::get_global(cx).git.gutter_debounce, 250);
    });
}

#[gpui::test]
fn update_inline_blame_disabled_with_zero_delay(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().inline_blame = Some(settings::InlineBlameSettings {
            enabled: Some(false),
            delay_ms: Some(DelayMs(0)),
            padding: Some(12),
            min_column: Some(3),
            show_commit_summary: Some(false),
        });
    });
    cx.update(|cx| {
        let blame = &ProjectSettings::get_global(cx).git.inline_blame;
        assert!(!blame.enabled);
        assert_eq!(blame.delay_ms.0, 0);
        assert_eq!(blame.padding, 12);
        assert_eq!(blame.min_column, 3);
        assert!(!blame.show_commit_summary);
        assert_eq!(
            ProjectSettings::get_global(cx).git.inline_blame_delay(),
            None
        );
    });
}

#[gpui::test]
fn update_inline_blame_custom_delay(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().inline_blame = Some(settings::InlineBlameSettings {
            delay_ms: Some(DelayMs(750)),
            ..Default::default()
        });
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.inline_blame_delay(),
            Some(Duration::from_millis(750))
        );
    });
}

#[gpui::test]
fn update_git_blame_show_avatar(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().blame = Some(settings::BlameSettings {
            show_avatar: Some(false),
        });
    });
    cx.update(|cx| {
        assert!(!ProjectSettings::get_global(cx).git.blame.show_avatar);
    });
}

#[gpui::test]
fn update_branch_picker_show_author_name(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().branch_picker =
            Some(settings::BranchPickerSettingsContent {
                show_author_name: Some(false),
            });
    });
    cx.update(|cx| {
        assert!(
            !ProjectSettings::get_global(cx)
                .git
                .branch_picker
                .show_author_name
        );
    });
}

#[gpui::test]
fn update_merge_tool_auto_apply(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().merge_tool =
            Some(settings::MergeToolSettingsContent {
                auto_apply_non_conflicting: Some(true),
            });
    });
    cx.update(|cx| {
        assert!(
            ProjectSettings::get_global(cx)
                .git
                .merge_tool
                .auto_apply_non_conflicting
        );
    });
}

#[gpui::test]
fn update_git_hunk_style(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().hunk_style =
            Some(settings::GitHunkStyleSetting::UnstagedHollow);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.hunk_style,
            settings::GitHunkStyleSetting::UnstagedHollow
        );
    });
}

#[gpui::test]
fn update_git_diff_base(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().diff_base =
            Some(settings::GitDiffBaseSetting::DefaultBranch);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.diff_base,
            settings::GitDiffBaseSetting::DefaultBranch
        );
    });
}

#[gpui::test]
fn update_git_path_style(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().path_style =
            Some(settings::GitPathStyle::FilePathFirst);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.path_style,
            GitPathStyle::FilePathFirst
        );
    });
}

#[gpui::test]
fn update_git_show_stage_restore_buttons(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings
            .git
            .get_or_insert_default()
            .show_stage_restore_buttons = Some(false);
    });
    cx.update(|cx| {
        assert!(
            !ProjectSettings::get_global(cx)
                .git
                .show_stage_restore_buttons
        );
    });
}

#[gpui::test]
fn update_git_worktree_directory(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().worktree_directory =
            Some("custom-worktrees".to_string());
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.worktree_directory,
            "custom-worktrees"
        );
    });
}

#[gpui::test]
fn update_git_protected_branches(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.git.get_or_insert_default().protected_branches =
            Some(vec!["release".to_string(), "production".to_string()]);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).git.protected_branches,
            vec!["release".to_string(), "production".to_string()]
        );
    });
}

#[gpui::test]
fn update_git_restore_workspace_on_branch_switch(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings
            .git
            .get_or_insert_default()
            .restore_workspace_on_branch_switch = Some(false);
    });
    cx.update(|cx| {
        assert!(
            !ProjectSettings::get_global(cx)
                .git
                .restore_workspace_on_branch_switch
        );
    });
}

fn global_lsp_content_with_timeout(timeout: u64) -> settings::GlobalLspSettingsContent {
    settings::GlobalLspSettingsContent {
        request_timeout: Some(timeout),
        max_buffer_line_length: Some(20_000),
        stop_in_background_after_minutes: Some(10),
        max_slow_servers_in_background: Some(2),
        notifications: Some(settings::LspNotificationSettingsContent {
            dismiss_timeout_ms: Some(5000),
        }),
        semantic_token_rules: Some(settings::SemanticTokenRules::default()),
    }
}

#[gpui::test]
fn update_global_lsp_request_timeout_zero(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.global_lsp_settings = Some(global_lsp_content_with_timeout(0));
    });
    cx.update(|cx| {
        let lsp = &ProjectSettings::get_global(cx).global_lsp_settings;
        assert_eq!(lsp.request_timeout, 0);
        assert_eq!(lsp.get_request_timeout(), Duration::ZERO);
    });
}

#[gpui::test]
fn update_global_lsp_request_timeout_custom(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.global_lsp_settings = Some(global_lsp_content_with_timeout(300));
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx)
                .global_lsp_settings
                .request_timeout,
            300
        );
    });
}

#[gpui::test]
fn update_global_lsp_max_buffer_line_length(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.global_lsp_settings = Some(settings::GlobalLspSettingsContent {
            request_timeout: Some(120),
            max_buffer_line_length: Some(100),
            stop_in_background_after_minutes: Some(10),
            max_slow_servers_in_background: Some(2),
            notifications: Some(settings::LspNotificationSettingsContent {
                dismiss_timeout_ms: Some(5000),
            }),
            semantic_token_rules: Some(settings::SemanticTokenRules::default()),
        });
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx)
                .global_lsp_settings
                .max_buffer_line_length,
            100
        );
    });
}

#[gpui::test]
fn update_global_lsp_notification_timeout(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.global_lsp_settings = Some(settings::GlobalLspSettingsContent {
            request_timeout: Some(120),
            max_buffer_line_length: Some(20_000),
            stop_in_background_after_minutes: Some(10),
            max_slow_servers_in_background: Some(2),
            notifications: Some(settings::LspNotificationSettingsContent {
                dismiss_timeout_ms: Some(0),
            }),
            semantic_token_rules: Some(settings::SemanticTokenRules::default()),
        });
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx)
                .global_lsp_settings
                .notifications
                .dismiss_timeout_ms,
            Some(0)
        );
    });
}

#[gpui::test]
fn update_node_binary_settings(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.node = Some(settings::NodeBinarySettings {
            path: Some("/opt/node".to_string()),
            npm_path: Some("/opt/npm".to_string()),
            ignore_system_version: Some(true),
        });
    });
    cx.update(|cx| {
        let node = &ProjectSettings::get_global(cx).node;
        assert_eq!(node.path.as_deref(), Some("/opt/node"));
        assert_eq!(node.npm_path.as_deref(), Some("/opt/npm"));
        assert!(node.ignore_system_version);
    });
}

#[gpui::test]
fn update_session_restore_unsaved_buffers(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings
            .session
            .get_or_insert_default()
            .restore_unsaved_buffers = Some(false);
    });
    cx.update(|cx| {
        assert!(
            !ProjectSettings::get_global(cx)
                .session
                .restore_unsaved_buffers
        );
    });
}

#[gpui::test]
fn update_session_trust_all_worktrees(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.session.get_or_insert_default().trust_all_worktrees = Some(false);
    });
    cx.update(|cx| {
        assert!(!ProjectSettings::get_global(cx).session.trust_all_worktrees);
    });
}

#[gpui::test]
fn update_load_direnv_shell_hook(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.project.load_direnv = Some(settings::DirenvSettings::ShellHook);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).load_direnv,
            settings::DirenvSettings::ShellHook
        );
    });
}

#[gpui::test]
fn update_load_direnv_disabled(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.project.load_direnv = Some(settings::DirenvSettings::Disabled);
    });
    cx.update(|cx| {
        assert_eq!(
            ProjectSettings::get_global(cx).load_direnv,
            settings::DirenvSettings::Disabled
        );
    });
}

#[gpui::test]
fn update_lsp_server_settings(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.project.lsp.0.insert(
            "custom-server".into(),
            settings::LspSettings {
                initialization_options: Some(serde_json::json!({ "flag": true })),
                ..Default::default()
            },
        );
    });
    cx.update(|cx| {
        let lsp = ProjectSettings::get_global(cx)
            .lsp
            .get(&LanguageServerName::from("custom-server"))
            .unwrap();
        assert_eq!(
            lsp.initialization_options,
            Some(serde_json::json!({ "flag": true }))
        );
    });
}

#[gpui::test]
fn update_dap_adapter_settings(cx: &mut TestAppContext) {
    init_test(cx);
    update_settings(cx, |settings| {
        settings.project.dap.insert(
            "custom-adapter".into(),
            settings::DapSettingsContent {
                binary: Some("/opt/adapter".to_string()),
                args: Some(vec!["--flag".to_string()]),
                env: None,
            },
        );
    });
    cx.update(|cx| {
        let adapter = ProjectSettings::get_global(cx)
            .dap
            .get(&dap::adapters::DebugAdapterName::from("custom-adapter"))
            .unwrap();
        match &adapter.binary {
            DapBinary::Custom(path) => assert_eq!(path.as_str(), "/opt/adapter"),
            DapBinary::Default => panic!("expected custom binary"),
        }
        assert_eq!(adapter.args, Some(vec!["--flag".to_string()]));
    });
}
