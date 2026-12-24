use std::path::{Path, PathBuf};

use agent_client_protocol_schema::v1 as schema;
use serde_json::{Map, Value, json};

use super::checkpoints::{self, Checkpoints, FileChange, Repository, Request, Restored, Tag};
use super::commands;
use super::*;
use crate::thread::{OptionCategory, OptionChoice, OptionSource, ThreadOption};

fn choice(value: &str, name: &str, description: Option<&str>) -> OptionChoice {
    OptionChoice {
        value: value.to_string().into(),
        name: name.to_string().into(),
        description: description.map(|text| text.to_string().into()),
        group: None,
    }
}

fn option(
    id: &str,
    category: OptionCategory,
    current: &str,
    choices: Vec<OptionChoice>,
) -> ThreadOption {
    ThreadOption {
        id: id.to_string().into(),
        name: id.to_string().into(),
        category,
        current: current.to_string().into(),
        choices,
        source: OptionSource::ConfigOption,
    }
}

fn tool_tag(tag: &str, source: &str, description: Option<&str>) -> ToolTag {
    ToolTag {
        tag: tag.to_string().into(),
        source: source.to_string().into(),
        description: description.map(|text| text.to_string().into()),
    }
}

fn credits(value: f64, unit: &str, unit_plural: &str) -> Credits {
    Credits {
        value,
        unit: unit.to_string().into(),
        unit_plural: unit_plural.to_string().into(),
    }
}

fn tool_call(value: Value) -> schema::ToolCall {
    serde_json::from_value(value).unwrap()
}

macro_rules! text_cases {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(text(&$value, "key").as_deref(), $expected);
            }
        )*
    };
}

text_cases! {
    text_trims_surrounding_spaces: json!({"key": "  hello  "}) => Some("hello");
    text_keeps_internal_whitespace: json!({"key": "  a  b  "}) => Some("a  b");
    text_keeps_internal_newlines: json!({"key": "\nline one\nline two\n"}) => Some("line one\nline two");
    text_accepts_unicode: json!({"key": "  日本語  "}) => Some("日本語");
    text_rejects_empty_string: json!({"key": ""}) => None;
    text_rejects_whitespace_only: json!({"key": " \t\n\r "}) => None;
    text_rejects_number: json!({"key": 7}) => None;
    text_rejects_bool: json!({"key": false}) => None;
    text_rejects_null: json!({"key": null}) => None;
    text_rejects_array: json!({"key": ["a"]}) => None;
    text_rejects_missing_key: json!({"other": "value"}) => None;
    text_rejects_non_object: json!("plain") => None;
}

macro_rules! number_cases {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(number(&$value, "key"), $expected);
            }
        )*
    };
}

number_cases! {
    number_reads_integer: json!({"key": 3}) => Some(3.0);
    number_reads_negative_integer: json!({"key": -4}) => Some(-4.0);
    number_reads_fraction: json!({"key": 2.5}) => Some(2.5);
    number_reads_zero: json!({"key": 0}) => Some(0.0);
    number_rejects_numeric_string: json!({"key": "2.5"}) => None;
    number_rejects_bool: json!({"key": true}) => None;
    number_rejects_null: json!({"key": null}) => None;
    number_rejects_missing: json!({}) => None;
    number_rejects_array: json!({"key": [1]}) => None;
}

macro_rules! parse_command_cases {
    ($($name:ident: $input:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(parse_command($input), $expected);
            }
        )*
    };
}

parse_command_cases! {
    command_name_without_arguments: "/model" => Some(("model", ""));
    command_name_and_argument: "/model sonnet" => Some(("model", "sonnet"));
    command_collapses_only_outer_arguments: "/model  a  b  " => Some(("model", "a  b"));
    command_tab_separates_name: "/model\tsonnet" => Some(("model", "sonnet"));
    command_newline_separates_name: "/model\nsonnet" => Some(("model", "sonnet"));
    command_trailing_newline_is_empty_argument: "/model\n" => Some(("model", ""));
    command_carriage_return_separates: "/model\r\nsonnet" => Some(("model", "sonnet"));
    command_leading_space_before_slash: "   /model sonnet" => Some(("model", "sonnet"));
    command_leading_space_after_slash_is_not_a_name: " / model" => None;
    command_double_slash_keeps_inner_slash: "//deep" => Some(("/deep", ""));
    command_inner_slash_stays_in_name: "/a/b c" => Some(("a/b", "c"));
    command_unicode_name: "/日本 語" => Some(("日本", "語"));
    command_nbsp_separates: "/a\u{00a0}b" => Some(("a", "b"));
    command_without_slash: "model sonnet" => None;
    command_empty_string: "" => None;
    command_whitespace_string: "   " => None;
    command_only_slash: "/" => None;
    command_slash_then_space: "/ model" => None;
}

macro_rules! toggled_cases {
    ($($name:ident: ($current:expr, $choices:expr) => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let option = option("x", OptionCategory::Other, $current, $choices);
                assert_eq!(
                    toggled(&option).map(|(on, other)| (on, other.to_string())),
                    $expected
                );
            }
        )*
    };
}

toggled_cases! {
    toggled_on_reads_as_true: ("on", vec![choice("on", "On", None), choice("off", "Off", None)]) => Some((true, "off".to_string()));
    toggled_enabled_reads_as_true: ("enabled", vec![choice("enabled", "On", None), choice("disabled", "Off", None)]) => Some((true, "disabled".to_string()));
    toggled_true_reads_as_true: ("true", vec![choice("true", "On", None), choice("false", "Off", None)]) => Some((true, "false".to_string()));
    toggled_yes_reads_as_true: ("yes", vec![choice("yes", "Yes", None), choice("no", "No", None)]) => Some((true, "no".to_string()));
    toggled_uppercase_on_reads_as_off: ("ON", vec![choice("ON", "On", None), choice("off", "Off", None)]) => Some((false, "off".to_string()));
    toggled_off_reads_as_off: ("off", vec![choice("on", "On", None), choice("off", "Off", None)]) => Some((false, "on".to_string()));
    toggled_number_signal_reads_as_off: ("1", vec![choice("1", "One", None), choice("0", "Zero", None)]) => Some((false, "0".to_string()));
    toggled_picks_other_choice_regardless_of_order: ("on", vec![choice("off", "Off", None), choice("on", "On", None)]) => Some((true, "off".to_string()));
    toggled_current_not_listed_still_finds_other: ("custom", vec![choice("a", "A", None), choice("b", "B", None)]) => Some((false, "a".to_string()));
    toggled_empty_choices_is_none: ("on", Vec::new()) => None;
    toggled_one_choice_is_none: ("on", vec![choice("on", "On", None)]) => None;
    toggled_three_choices_is_none: ("a", vec![choice("a", "A", None), choice("b", "B", None), choice("c", "C", None)]) => None;
    toggled_duplicate_choices_is_none: ("a", vec![choice("a", "A", None), choice("a", "Also", None)]) => None;
}

macro_rules! session_setting_cases {
    ($($name:ident: $id:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_session_setting($id), $expected);
            }
        )*
    };
}

session_setting_cases! {
    session_setting_memory_reflection: "memoryReflection" => true;
    session_setting_tools_awareness: "sessionToolsAwareness" => true;
    session_setting_tools_messaging: "sessionToolsMessaging" => true;
    session_setting_tools_local: "sessionToolsLocal" => true;
    session_setting_tools_cloud: "sessionToolsCloud" => true;
    session_setting_tools_conductor: "sessionToolsConductor" => true;
    session_setting_content_collection: "contentCollection" => true;
    session_setting_mode_is_not_setting: "mode" => false;
    session_setting_model_is_not_setting: "model" => false;
    session_setting_checkpoint_is_not_setting: "checkpoint" => false;
    session_setting_is_case_sensitive: "contentcollection" => false;
    session_setting_empty_is_false: "" => false;
    session_setting_prefix_is_false: "sessionTools" => false;
    session_setting_unknown_is_false: "sessionToolsEverything" => false;
}

#[test]
fn tab_label_context() {
    assert_eq!(KiroTab::Context.label(), "Context");
}

#[test]
fn tab_label_mcp() {
    assert_eq!(KiroTab::Mcp.label(), "MCP");
}

#[test]
fn tab_label_tools() {
    assert_eq!(KiroTab::Tools.label(), "Tools");
}

#[test]
fn tab_label_hooks() {
    assert_eq!(KiroTab::Hooks.label(), "Hooks");
}

#[test]
fn tab_label_steering() {
    assert_eq!(KiroTab::Steering.label(), "Steering");
}

#[test]
fn tab_label_knowledge() {
    assert_eq!(KiroTab::Knowledge.label(), "Knowledge");
}

#[test]
fn tab_label_rewind() {
    assert_eq!(KiroTab::Rewind.label(), "Rewind");
}

#[test]
fn tab_all_lists_every_label_in_order() {
    assert_eq!(
        KiroTab::ALL.map(KiroTab::label),
        [
            "Context",
            "MCP",
            "Tools",
            "Hooks",
            "Steering",
            "Knowledge",
            "Rewind"
        ]
    );
}

#[test]
fn consent_scope_key_session() {
    assert_eq!(ConsentScope::Session.key(), "session");
}

#[test]
fn consent_scope_key_workspace() {
    assert_eq!(ConsentScope::Workspace.key(), "workspace");
}

#[test]
fn consent_scope_key_user() {
    assert_eq!(ConsentScope::User.key(), "user");
}

#[test]
fn consent_scope_label_session() {
    assert_eq!(ConsentScope::Session.label(), "for this session");
}

#[test]
fn consent_scope_label_workspace() {
    assert_eq!(ConsentScope::Workspace.label(), "in this workspace");
}

#[test]
fn consent_scope_label_user() {
    assert_eq!(ConsentScope::User.label(), "for your user");
}

#[test]
fn consent_meta_without_meta_is_none() {
    assert!(Consent::from_request_meta(None).is_none());
}

#[test]
fn consent_meta_without_kiro_is_none() {
    let meta = json!({"other": {"consent": {"capability": "shell"}}});
    assert!(Consent::from_request_meta(meta.as_object()).is_none());
}

#[test]
fn consent_meta_with_non_object_kiro_is_none() {
    let meta = json!({"kiro": "none"});
    assert!(Consent::from_request_meta(meta.as_object()).is_none());
}

#[test]
fn consent_meta_without_consent_is_none() {
    let meta = json!({"kiro": {"other": true}});
    assert!(Consent::from_request_meta(meta.as_object()).is_none());
}

#[test]
fn consent_meta_reads_all_fields() {
    let meta = json!({"kiro": {"consent": {
        "capability": "shell",
        "resource": "cargo test",
        "workspaceRoot": "/code/app",
        "persistableConsent": false,
    }}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.capability.as_deref(), Some("shell"));
    assert_eq!(consent.resource.as_deref(), Some("cargo test"));
    assert_eq!(consent.workspace_root.as_deref(), Some("/code/app"));
    assert!(!consent.persistable);
}

#[test]
fn consent_meta_uses_triggering_resource_when_resource_missing() {
    let meta = json!({"kiro": {"consent": {"triggeringResource": "rm -rf build"}}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.resource.as_deref(), Some("rm -rf build"));
}

#[test]
fn consent_meta_answers_for_the_part_of_a_command_kiro_asks_about() {
    let meta = json!({"kiro": {"consent": {
        "resource": "cd src && python3 sum.py",
        "triggeringResource": "python3 sum.py",
    }}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.resource.as_deref(), Some("python3 sum.py"));
    let answer = consent.response_meta(
        schema::PermissionOptionKind::AllowAlways,
        ConsentScope::Session,
    );
    assert_eq!(answer["kiro"]["consent"]["resource"], "python3 sum.py");
}

#[test]
fn consent_meta_ignores_blank_strings() {
    let meta = json!({"kiro": {"consent": {
        "capability": "   ",
        "resource": "",
        "workspaceRoot": "\t",
    }}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.capability, None);
    assert_eq!(consent.resource, None);
    assert_eq!(consent.workspace_root, None);
}

#[test]
fn consent_meta_persistable_defaults_to_true() {
    let meta = json!({"kiro": {"consent": {"capability": "shell"}}});
    assert!(
        Consent::from_request_meta(meta.as_object())
            .unwrap()
            .persistable
    );
}

#[test]
fn consent_meta_non_bool_persistable_keeps_default() {
    let meta = json!({"kiro": {"consent": {"persistableConsent": "false"}}});
    assert!(
        Consent::from_request_meta(meta.as_object())
            .unwrap()
            .persistable
    );
}

#[test]
fn consent_meta_empty_consent_is_some() {
    let meta = json!({"kiro": {"consent": {}}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.capability, None);
    assert_eq!(consent.resource, None);
    assert_eq!(consent.workspace_root, None);
    assert!(consent.persistable);
}

#[test]
fn consent_response_allow_once_uses_invocation_scope() {
    let consent = Consent {
        capability: Some("shell".into()),
        resource: Some("cargo test".into()),
        workspace_root: Some("/code/app".into()),
        persistable: true,
    };
    assert_eq!(
        Value::Object(
            consent.response_meta(schema::PermissionOptionKind::AllowOnce, ConsentScope::User)
        ),
        json!({"kiro": {"consent": {
            "capability": "shell",
            "scope": "invocation",
            "resource": "cargo test",
            "workspaceRoot": "/code/app",
        }}})
    );
}

#[test]
fn consent_response_reject_once_uses_invocation_scope() {
    let consent = Consent {
        capability: None,
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    assert_eq!(
        Value::Object(consent.response_meta(
            schema::PermissionOptionKind::RejectOnce,
            ConsentScope::Workspace
        )),
        json!({"kiro": {"consent": {"scope": "invocation"}}})
    );
}

#[test]
fn consent_response_allow_always_uses_session_scope() {
    let consent = Consent {
        capability: Some("shell".into()),
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::AllowAlways,
            ConsentScope::Session
        )["kiro"]["consent"]["scope"],
        json!("session")
    );
}

#[test]
fn consent_response_allow_always_uses_workspace_scope() {
    let consent = Consent {
        capability: None,
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::AllowAlways,
            ConsentScope::Workspace
        )["kiro"]["consent"]["scope"],
        json!("workspace")
    );
}

#[test]
fn consent_response_allow_always_uses_user_scope() {
    let consent = Consent {
        capability: None,
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::AllowAlways,
            ConsentScope::User
        )["kiro"]["consent"]["scope"],
        json!("user")
    );
}

#[test]
fn consent_response_reject_always_uses_session_scope() {
    let consent = Consent {
        capability: None,
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::RejectAlways,
            ConsentScope::Session
        )["kiro"]["consent"]["scope"],
        json!("session")
    );
}

#[test]
fn consent_response_omits_absent_fields() {
    let consent = Consent {
        capability: None,
        resource: None,
        workspace_root: None,
        persistable: true,
    };
    let meta = consent.response_meta(
        schema::PermissionOptionKind::AllowAlways,
        ConsentScope::Session,
    );
    let nested = meta["kiro"]["consent"].as_object().unwrap();
    assert_eq!(nested.len(), 1);
    assert!(nested.contains_key("scope"));
}

#[test]
fn consent_response_only_has_kiro_key() {
    let consent = Consent {
        capability: Some("file".into()),
        resource: Some("/tmp/a".into()),
        workspace_root: None,
        persistable: false,
    };
    let meta = consent.response_meta(
        schema::PermissionOptionKind::AllowOnce,
        ConsentScope::Session,
    );
    assert_eq!(meta.len(), 1);
    assert!(meta.contains_key("kiro"));
}

#[test]
fn credits_label_whole_number_below_ten() {
    assert_eq!(credits(5.0, "credit", "credits").label(), "5.00 credits");
}

#[test]
fn credits_label_ten_uses_one_decimal() {
    assert_eq!(credits(10.0, "credit", "credits").label(), "10.0 credits");
}

#[test]
fn credits_label_hundred_uses_one_decimal() {
    assert_eq!(credits(100.0, "credit", "credits").label(), "100.0 credits");
}

#[test]
fn credits_label_singular_custom_unit() {
    assert_eq!(credits(1.0, "point", "points").label(), "1.00 point");
}

#[test]
fn credits_label_plural_custom_unit() {
    assert_eq!(credits(2.0, "point", "points").label(), "2.00 points");
}

#[test]
fn credits_label_empty_unit_shows_number_only() {
    assert_eq!(credits(3.5, "", "").label(), "3.50");
}

#[test]
fn credits_label_empty_unit_at_one_omits_unit() {
    assert_eq!(credits(1.0, "", "").label(), "1.00");
}

#[test]
fn credits_label_unicode_plural_unit() {
    assert_eq!(credits(12.34, "€", "€").label(), "12.3 €");
}

#[test]
fn credits_label_negative_value_uses_plural() {
    assert_eq!(credits(-1.0, "credit", "credits").label(), "-1.00 credits");
}

#[test]
fn credits_label_fraction_below_one_uses_plural() {
    assert_eq!(credits(0.5, "credit", "credits").label(), "0.50 credits");
}

#[test]
fn credits_label_halfway_value_uses_singular() {
    assert_eq!(credits(0.996, "credit", "credits").label(), "1.00 credit");
}

#[test]
fn credits_label_large_fraction_uses_one_decimal() {
    assert_eq!(credits(10.5, "credit", "credits").label(), "10.5 credits");
}

macro_rules! mcp_status_cases {
    ($($name:ident: $server:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let server: Value = $server;
                let params = json!({"servers": [server]});
                let servers = parse_mcp_servers(&params);
                assert_eq!(servers.len(), 1);
                assert_eq!(servers[0].name.as_ref(), "srv");
                assert_eq!(servers[0].state, $expected);
            }
        )*
    };
}

mcp_status_cases! {
    mcp_status_connected: json!({"name": "srv", "status": "connected"}) => McpState::Connected;
    mcp_status_connecting: json!({"name": "srv", "status": "connecting"}) => McpState::Connecting;
    mcp_status_disabled: json!({"name": "srv", "status": "disabled"}) => McpState::Disabled;
    mcp_status_failed: json!({"name": "srv", "status": "failed"}) => McpState::Failed;
    mcp_status_unknown_becomes_failed: json!({"name": "srv", "status": "starting"}) => McpState::Failed;
    mcp_status_missing_becomes_failed: json!({"name": "srv"}) => McpState::Failed;
    mcp_status_authorization_failure_needs_sign_in: json!({"name": "srv", "status": "failed", "failedAuthorization": true}) => McpState::NeedsSignIn;
    mcp_status_failed_authorization_without_status_needs_sign_in: json!({"name": "srv", "failedAuthorization": true}) => McpState::NeedsSignIn;
    mcp_status_connected_wins_over_failed_authorization: json!({"name": "srv", "status": "connected", "failedAuthorization": true}) => McpState::Connected;
    mcp_status_non_bool_authorization_is_failed: json!({"name": "srv", "failedAuthorization": "true"}) => McpState::Failed;
    mcp_status_disabled_wins_over_authorization: json!({"name": "srv", "status": "disabled", "failedAuthorization": true}) => McpState::Disabled;
}

#[test]
fn mcp_servers_empty_shapes() {
    assert!(parse_mcp_servers(&json!({})).is_empty());
    assert!(parse_mcp_servers(&json!({"servers": null})).is_empty());
    assert!(parse_mcp_servers(&json!({"servers": {}})).is_empty());
    assert!(parse_mcp_servers(&json!({"servers": "two"})).is_empty());
    assert!(parse_mcp_servers(&json!(null)).is_empty());
}

#[test]
fn mcp_servers_skip_missing_and_blank_names() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"status": "connected"},
        {"name": "   ", "status": "connected"},
        {"name": 4, "status": "connected"},
        {"name": "ok", "status": "connected"},
        "not an object",
    ]}));
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name.as_ref(), "ok");
}

#[test]
fn mcp_server_name_and_error_are_trimmed() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "  git  ", "status": "failed", "errorMessage": "  spawn ENOENT  "},
    ]}));
    assert_eq!(servers[0].name.as_ref(), "git");
    assert_eq!(servers[0].error.as_deref(), Some("spawn ENOENT"));
}

#[test]
fn mcp_server_blank_error_is_none() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "git", "status": "failed", "errorMessage": "  "},
    ]}));
    assert_eq!(servers[0].error, None);
}

#[test]
fn mcp_server_tool_counts() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "a", "status": "connected", "tools": [{}, {}, {}]},
        {"name": "b", "status": "connected", "tools": []},
        {"name": "c", "status": "connected", "tools": "many"},
        {"name": "d", "status": "connected"},
    ]}));
    assert_eq!(
        servers
            .iter()
            .map(|server| server.tool_count)
            .collect::<Vec<_>>(),
        [3, 0, 0, 0]
    );
}

#[test]
fn mcp_server_origin_from_resource_pointer() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "a", "_meta": {"kiro": {"resource": {"source": {"origin": "user"}}}}},
        {"name": "b", "_meta": {"kiro": {"resource": {"source": {"origin": "workspace"}}}}},
        {"name": "c", "_meta": {"kiro": {"resource": {"source": {}}}}},
        {"name": "d", "_meta": {"kiro": {"resource": {"source": {"origin": 1}}}}},
        {"name": "e"},
    ]}));
    assert_eq!(
        servers
            .iter()
            .map(|server| server.origin.as_deref())
            .collect::<Vec<_>>(),
        [Some("user"), Some("workspace"), None, None, None]
    );
}

#[test]
fn mcp_servers_preserve_order_and_duplicates() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "same", "status": "connected"},
        {"name": "other", "status": "disabled"},
        {"name": "same", "status": "failed"},
    ]}));
    assert_eq!(
        servers
            .iter()
            .map(|server| (server.name.as_ref(), server.state))
            .collect::<Vec<_>>(),
        [
            ("same", McpState::Connected),
            ("other", McpState::Disabled),
            ("same", McpState::Failed),
        ]
    );
}

macro_rules! context_part_cases {
    ($($name:ident: $info:expr => $label:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let breakdown = parse_context_breakdown(&$info).unwrap();
                assert_eq!(breakdown.parts.len(), 1);
                assert_eq!(breakdown.parts[0].name.as_ref(), $label);
                assert_eq!((breakdown.parts[0].tokens, breakdown.parts[0].percent), (10, 2.5));
            }
        )*
    };
}

context_part_cases! {
    context_part_context_files: json!({"usagePercentage": 1.0, "breakdown": {"contextFiles": {"tokens": 10, "percent": 2.5}}}) => "Context files";
    context_part_tools: json!({"usagePercentage": 1.0, "breakdown": {"tools": {"tokens": 10, "percent": 2.5}}}) => "Tools";
    context_part_memory: json!({"usagePercentage": 1.0, "breakdown": {"memory": {"tokens": 10, "percent": 2.5}}}) => "Memory";
    context_part_kiro_responses: json!({"usagePercentage": 1.0, "breakdown": {"kiroResponses": {"tokens": 10, "percent": 2.5}}}) => "Kiro responses";
    context_part_your_prompts: json!({"usagePercentage": 1.0, "breakdown": {"yourPrompts": {"tokens": 10, "percent": 2.5}}}) => "Your prompts";
    context_part_session_files: json!({"usagePercentage": 1.0, "breakdown": {"sessionFiles": {"tokens": 10, "percent": 2.5}}}) => "Session files";
}

#[test]
fn context_breakdown_missing_percent_is_none() {
    assert!(parse_context_breakdown(&json!({})).is_none());
    assert!(parse_context_breakdown(&json!({"contextUsage": {}})).is_none());
    assert!(parse_context_breakdown(&json!({"usagePercentage": "12"})).is_none());
    assert!(parse_context_breakdown(&json!({"contextUsage": {"usagePercentage": null}})).is_none());
}

#[test]
fn context_breakdown_reads_flat_percent() {
    let breakdown = parse_context_breakdown(&json!({"usagePercentage": 42.5})).unwrap();
    assert_eq!(breakdown.percent, 42.5);
    assert_eq!(breakdown.threshold, None);
}

#[test]
fn context_breakdown_reads_nested_percent() {
    let breakdown =
        parse_context_breakdown(&json!({"contextUsage": {"usagePercentage": 17}})).unwrap();
    assert_eq!(breakdown.percent, 17.0);
}

#[test]
fn context_breakdown_flat_percent_wins_over_nested() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 10,
        "contextUsage": {"usagePercentage": 50},
    }))
    .unwrap();
    assert_eq!(breakdown.percent, 10.0);
}

#[test]
fn context_breakdown_clamps_above_hundred() {
    let breakdown = parse_context_breakdown(&json!({"usagePercentage": 140.5})).unwrap();
    assert_eq!(breakdown.percent, 100.0);
}

#[test]
fn context_breakdown_clamps_below_zero() {
    let breakdown = parse_context_breakdown(&json!({"usagePercentage": -3})).unwrap();
    assert_eq!(breakdown.percent, 0.0);
}

#[test]
fn context_breakdown_threshold_flat() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "summarizationThreshold": 80,
    }))
    .unwrap();
    assert_eq!(breakdown.threshold, Some(80.0));
}

#[test]
fn context_breakdown_threshold_nested_fallback() {
    let breakdown = parse_context_breakdown(&json!({
        "contextUsage": {"usagePercentage": 1, "summarizationThreshold": 70},
    }))
    .unwrap();
    assert_eq!(breakdown.threshold, Some(70.0));
}

#[test]
fn context_breakdown_threshold_flat_wins() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "summarizationThreshold": 80,
        "contextUsage": {"usagePercentage": 2, "summarizationThreshold": 70},
    }))
    .unwrap();
    assert_eq!(breakdown.threshold, Some(80.0));
}

#[test]
fn context_breakdown_part_defaults_tokens_and_percent() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {"tools": {}},
    }))
    .unwrap();
    assert_eq!(breakdown.parts.len(), 1);
    assert_eq!(
        (breakdown.parts[0].tokens, breakdown.parts[0].percent),
        (0, 0.0)
    );
}

#[test]
fn context_breakdown_part_ignores_fractional_tokens() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {"tools": {"tokens": 2.5, "percent": 1}},
    }))
    .unwrap();
    assert_eq!(breakdown.parts[0].tokens, 0);
}

#[test]
fn context_breakdown_parts_keep_kiro_order_not_input_order() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {
            "sessionFiles": {"tokens": 6},
            "tools": {"tokens": 2},
            "contextFiles": {"tokens": 1},
        },
    }))
    .unwrap();
    assert_eq!(
        breakdown
            .parts
            .iter()
            .map(|part| part.name.as_ref())
            .collect::<Vec<_>>(),
        ["Context files", "Tools", "Session files"]
    );
}

#[test]
fn context_breakdown_files_from_both_sections() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {
            "contextFiles": {"items": [{"name": "a.md", "tokens": 3, "percent": 0.5}]},
            "sessionFiles": {"items": [{"name": "b.rs", "tokens": 4, "percent": 1.5}]},
        },
    }))
    .unwrap();
    assert_eq!(
        breakdown
            .files
            .iter()
            .map(|file| (file.name.as_ref(), file.tokens, file.percent))
            .collect::<Vec<_>>(),
        [("a.md", 3, 0.5), ("b.rs", 4, 1.5)]
    );
}

#[test]
fn context_breakdown_file_defaults_tokens_and_percent() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {"sessionFiles": {"items": [{"name": "a.rs"}]}},
    }))
    .unwrap();
    assert_eq!(
        (breakdown.files[0].tokens, breakdown.files[0].percent),
        (0, 0.0)
    );
}

#[test]
fn context_breakdown_skips_files_without_names() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {"sessionFiles": {"items": [{"tokens": 2}, {"name": "  "}, {"name": "ok"}]}},
    }))
    .unwrap();
    assert_eq!(breakdown.files.len(), 1);
    assert_eq!(breakdown.files[0].name.as_ref(), "ok");
}

#[test]
fn context_breakdown_ignores_non_array_items() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": {"contextFiles": {"items": "nope"}},
    }))
    .unwrap();
    assert!(breakdown.files.is_empty());
}

#[test]
fn context_breakdown_non_object_breakdown_yields_no_parts() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 1,
        "breakdown": "none",
    }))
    .unwrap();
    assert!(breakdown.parts.is_empty());
    assert!(breakdown.files.is_empty());
}

#[test]
fn tool_tags_empty_shapes() {
    assert!(parse_tool_tags(&json!({})).is_empty());
    assert!(parse_tool_tags(&json!({"tags": null})).is_empty());
    assert!(parse_tool_tags(&json!({"tags": {}})).is_empty());
    assert!(parse_tool_tags(&json!([])).is_empty());
}

#[test]
fn tool_tags_skip_missing_and_blank_tags() {
    let tags = parse_tool_tags(&json!({"tags": [
        {"source": "mcp"},
        {"tag": "   "},
        {"tag": 2},
        "bare",
        {"tag": "ok"},
    ]}));
    assert_eq!(tags, [tool_tag("ok", "builtin", None)]);
}

#[test]
fn tool_tags_read_description() {
    let tags = parse_tool_tags(&json!({"tags": [
        {"tag": "read", "description": "  Reads files  ", "source": "builtin"},
    ]}));
    assert_eq!(tags, [tool_tag("read", "builtin", Some("Reads files"))]);
}

#[test]
fn tool_tags_blank_description_is_none() {
    let tags = parse_tool_tags(&json!({"tags": [{"tag": "read", "description": "   "}]}));
    assert_eq!(tags[0].description, None);
}

#[test]
fn tool_tags_source_defaults_and_blank_source_defaults() {
    let tags = parse_tool_tags(&json!({"tags": [
        {"tag": "a"},
        {"tag": "b", "source": "   "},
        {"tag": "c", "source": "mcp"},
    ]}));
    assert_eq!(
        tags.iter()
            .map(|tag| tag.source.as_ref())
            .collect::<Vec<_>>(),
        ["builtin", "builtin", "mcp"]
    );
}

#[test]
fn tool_tags_trim_tag_and_source() {
    let tags = parse_tool_tags(&json!({"tags": [{"tag": "  figma  ", "source": "  mcp  "}]}));
    assert_eq!(tags, [tool_tag("figma", "mcp", None)]);
}

#[test]
fn steering_documents_empty_shapes() {
    assert!(parse_steering_documents(&json!({})).is_empty());
    assert!(parse_steering_documents(&json!({"documents": null})).is_empty());
    assert!(parse_steering_documents(&json!({"documents": {}})).is_empty());
    assert!(parse_steering_documents(&json!([])).is_empty());
}

#[test]
fn steering_documents_read_all_fields() {
    let documents = parse_steering_documents(&json!({"documents": [{
        "name": "style",
        "scope": "workspace",
        "inclusion": "always",
        "uri": "file:///a/style.md",
    }]}));
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].name.as_ref(), "style");
    assert_eq!(documents[0].scope.as_deref(), Some("workspace"));
    assert_eq!(documents[0].inclusion.as_deref(), Some("always"));
    assert_eq!(documents[0].uri.as_deref(), Some("file:///a/style.md"));
}

#[test]
fn steering_documents_skip_missing_names_and_non_objects() {
    let documents = parse_steering_documents(&json!({"documents": [
        {"scope": "user"},
        {"name": "  "},
        "bare",
        {"name": "ok"},
    ]}));
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].name.as_ref(), "ok");
    assert_eq!(documents[0].scope, None);
    assert_eq!(documents[0].inclusion, None);
    assert_eq!(documents[0].uri, None);
}

#[test]
fn steering_documents_trim_name() {
    let documents = parse_steering_documents(&json!({"documents": [{"name": "  ../../style  "}]}));
    assert_eq!(documents[0].name.as_ref(), "../../style");
}

#[test]
fn powers_empty_shapes() {
    assert!(parse_powers(&json!({})).is_empty());
    assert!(parse_powers(&json!({"powers": null})).is_empty());
    assert!(parse_powers(&json!({"powers": 1})).is_empty());
}

#[test]
fn powers_prefer_name_over_id() {
    let powers = parse_powers(&json!({"powers": [{"name": "figma", "id": "p_1"}]}));
    assert_eq!(powers, ["figma"]);
}

#[test]
fn powers_fall_back_to_id() {
    let powers = parse_powers(&json!({"powers": [{"id": "stripe"}]}));
    assert_eq!(powers, ["stripe"]);
}

#[test]
fn powers_blank_name_falls_back_to_id() {
    let powers = parse_powers(&json!({"powers": [{"name": "   ", "id": "stripe"}]}));
    assert_eq!(powers, ["stripe"]);
}

#[test]
fn powers_skip_entries_without_name_or_id() {
    let powers = parse_powers(&json!({"powers": [{}, {"name": ""}, {"id": 3}, "loose"]}));
    assert!(powers.is_empty());
}

#[test]
fn powers_trim_names() {
    let powers = parse_powers(&json!({"powers": [{"name": "  figma  "}]}));
    assert_eq!(powers, ["figma"]);
}

macro_rules! turn_usage_cases {
    ($($name:ident: $info:expr => ($input:expr, $output:expr, $total:expr, $read:expr, $write:expr);)*) => {
        $(
            #[test]
            fn $name() {
                let usage = parse_turn_usage(&$info).unwrap();
                assert_eq!(
                    (usage.input_tokens, usage.output_tokens, usage.total_tokens),
                    ($input, $output, $total)
                );
                assert_eq!(
                    (usage.cached_read_tokens, usage.cached_write_tokens),
                    ($read, $write)
                );
            }
        )*
    };
}

turn_usage_cases! {
    turn_usage_top_level: json!({"inputTokens": 10, "outputTokens": 4}) => (10, 4, 14, None, None);
    turn_usage_token_usage_container: json!({"tokenUsage": {"inputTokens": 20, "outputTokens": 5, "totalTokens": 30}}) => (20, 5, 30, None, None);
    turn_usage_usage_container: json!({"usage": {"inputTokens": 3, "outputTokens": 2, "cacheReadInputTokens": 1, "cacheWriteInputTokens": 7}}) => (3, 2, 5, Some(1), Some(7));
    turn_usage_metrics_container: json!({"metrics": {"inputTokens": 9, "outputTokens": 1, "cachedTokens": 4}}) => (9, 1, 10, Some(4), None);
    turn_usage_token_usage_wins_over_usage: json!({"tokenUsage": {"inputTokens": 1, "outputTokens": 2}, "usage": {"inputTokens": 9, "outputTokens": 9}}) => (1, 2, 3, None, None);
    turn_usage_usage_used_when_token_usage_lacks_output: json!({"tokenUsage": {"inputTokens": 1}, "usage": {"inputTokens": 5, "outputTokens": 6}}) => (5, 6, 11, None, None);
    turn_usage_uncached_input_fallback: json!({"uncachedInputTokens": 8, "outputTokens": 2}) => (8, 2, 10, None, None);
    turn_usage_input_preferred_over_uncached: json!({"inputTokens": 8, "uncachedInputTokens": 99, "outputTokens": 2}) => (8, 2, 10, None, None);
    turn_usage_cache_read_preferred_over_cached: json!({"inputTokens": 1, "outputTokens": 2, "cacheReadInputTokens": 3, "cachedTokens": 9}) => (1, 2, 3, Some(3), None);
    turn_usage_total_tokens_overrides_sum: json!({"inputTokens": 1, "outputTokens": 2, "totalTokens": 100}) => (1, 2, 100, None, None);
    turn_usage_missing_input_defaults_zero: json!({"outputTokens": 7}) => (0, 7, 7, None, None);
    turn_usage_non_object_container_ignored: json!({"tokenUsage": 5, "inputTokens": 2, "outputTokens": 3}) => (2, 3, 5, None, None);
}

#[test]
fn turn_usage_requires_output_tokens() {
    assert!(parse_turn_usage(&json!({"inputTokens": 5})).is_none());
    assert!(parse_turn_usage(&json!({"usage": {"inputTokens": 5}})).is_none());
    assert!(parse_turn_usage(&json!({"outputTokens": -1})).is_none());
    assert!(parse_turn_usage(&json!({"outputTokens": "4"})).is_none());
    assert!(parse_turn_usage(&json!(null)).is_none());
}

#[test]
fn turn_usage_ignores_negative_optional_tokens() {
    let usage = parse_turn_usage(&json!({
        "outputTokens": 5,
        "inputTokens": -2,
        "cacheReadInputTokens": -4,
    }))
    .unwrap();
    assert_eq!(usage.input_tokens, 0);
    assert_eq!(usage.cached_read_tokens, None);
    assert_eq!(usage.total_tokens, 5);
}

macro_rules! fallback_notice_cases {
    ($($name:ident: ($info:expr, $kind:expr) => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(fallback_notice(&$info, $kind).as_deref(), $expected);
            }
        )*
    };
}

fallback_notice_cases! {
    fallback_notice_refusal: (json!({"from": "Opus", "to": "Sonnet", "trigger": "refusal"}), "model_fallback") => Some("Opus refused; Sonnet answered instead.");
    fallback_notice_availability: (json!({"from": "Opus", "to": "Sonnet", "trigger": "availability"}), "model_fallback") => Some("Opus is unavailable; Sonnet answered instead.");
    fallback_notice_unknown_trigger: (json!({"from": "Opus", "to": "Sonnet", "trigger": "other"}), "model_fallback") => Some("Opus failed; Sonnet answered instead.");
    fallback_notice_missing_trigger: (json!({"from": "Opus", "to": "Sonnet"}), "model_fallback") => Some("Opus failed; Sonnet answered instead.");
    fallback_notice_non_string_trigger: (json!({"from": "Opus", "to": "Sonnet", "trigger": 4}), "model_fallback") => Some("Opus failed; Sonnet answered instead.");
    fallback_notice_missing_from: (json!({"to": "Sonnet", "trigger": "refusal"}), "model_fallback") => Some("the model refused; Sonnet answered instead.");
    fallback_notice_missing_to: (json!({"from": "Opus", "trigger": "refusal"}), "model_fallback") => Some("Opus refused.");
    fallback_notice_promoted: (json!({"from": "Opus", "to": "Sonnet"}), "model_fallback_promoted") => Some("Sonnet now answers for Opus in this session.");
    fallback_notice_promoted_missing_to: (json!({"from": "Opus", "trigger": "availability"}), "model_fallback_promoted") => Some("Opus is unavailable.");
    fallback_notice_subtask_suppressed: (json!({"from": "Opus", "to": "Sonnet", "agentSubtaskId": "sub-1"}), "model_fallback") => None;
    fallback_notice_promoted_subtask_suppressed: (json!({"to": "Sonnet", "agentSubtaskId": "x"}), "model_fallback_promoted") => None;
    fallback_notice_empty_subtask_still_suppressed: (json!({"to": "Sonnet", "agentSubtaskId": ""}), "model_fallback") => None;
    fallback_notice_numeric_subtask_not_suppressed: (json!({"from": "Opus", "to": "Sonnet", "agentSubtaskId": 5}), "model_fallback") => Some("Opus failed; Sonnet answered instead.");
}

macro_rules! offered_command_cases {
    ($($name:ident: ($meta:expr, $expected:expr);)*) => {
        $(
            #[test]
            fn $name() {
                let value = $meta;
                assert_eq!(offered_command(value.as_object()), $expected);
            }
        )*
    };
}

offered_command_cases! {
    offered_command_none_is_offered: (Value::Null, true);
    offered_command_prompt_is_offered: (json!({"kiro": {"type": "prompt"}}), true);
    offered_command_skill_is_offered: (json!({"kiro": {"type": "skill"}}), true);
    offered_command_steering_is_offered: (json!({"kiro": {"type": "steering"}}), true);
    offered_command_type_is_case_sensitive: (json!({"kiro": {"type": "AGENT"}}), true);
    offered_command_agent_is_excluded: (json!({"kiro": {"type": "agent"}}), false);
    offered_command_custom_agent_is_excluded: (json!({"kiro": {"type": "custom-agent"}}), false);
    offered_command_mode_is_excluded: (json!({"kiro": {"type": "mode"}}), false);
    offered_command_missing_type_is_offered: (json!({"kiro": {}}), true);
    offered_command_null_type_is_offered: (json!({"kiro": {"type": null}}), true);
    offered_command_non_object_kiro_is_offered: (json!({"kiro": "agent"}), true);
    offered_command_empty_meta_is_offered: (json!({}), true);
    offered_command_other_key_is_offered: (json!({"other": {"type": "agent"}}), true);
}

macro_rules! matching_choice_cases {
    ($($name:ident: $typed:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let models = option(
                    "model",
                    OptionCategory::Model,
                    "auto",
                    vec![
                        choice("auto", "Auto", None),
                        choice("claude-sonnet-4.5", "Claude Sonnet 4.5", None),
                        choice("", "Empty value", None),
                    ],
                );
                assert_eq!(
                    matching_choice(&models, $typed).map(|choice| choice.value.to_string()),
                    $expected
                );
            }
        )*
    };
}

matching_choice_cases! {
    matching_choice_by_value_exact: "auto" => Some("auto".to_string());
    matching_choice_by_value_case_insensitive: "AUTO" => Some("auto".to_string());
    matching_choice_by_name_case_insensitive: "claude sonnet 4.5" => Some("claude-sonnet-4.5".to_string());
    matching_choice_by_name_uppercase: "CLAUDE SONNET 4.5" => Some("claude-sonnet-4.5".to_string());
    matching_choice_trims_typed_input: "  auto  " => Some("auto".to_string());
    matching_choice_partial_name_does_not_match: "claude" => None;
    matching_choice_substring_value_does_not_match: "sonnet" => None;
    matching_choice_empty_string_matches_empty_value: "" => Some(String::new());
    matching_choice_whitespace_only_matches_empty_value: "   " => Some(String::new());
    matching_choice_unknown_is_none: "gpt" => None;
}

#[test]
fn matching_choice_returns_first_choice_in_order() {
    let models = option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "Shared", None), choice("b", "Shared", None)],
    );
    assert_eq!(
        matching_choice(&models, "shared").unwrap().value.as_ref(),
        "a"
    );
}

#[test]
fn matching_choice_empty_option_is_none() {
    let models = option("model", OptionCategory::Model, "", Vec::new());
    assert!(matching_choice(&models, "auto").is_none());
}

#[test]
fn choices_report_marks_current_and_lists_descriptions() {
    let models = option(
        "model",
        OptionCategory::Model,
        "auto",
        vec![
            choice("auto", "Auto", Some("Picks for you")),
            choice("sonnet", "Sonnet", None),
        ],
    );
    assert_eq!(
        choices_report(&models),
        "model:\n● Auto — Picks for you\n○ Sonnet"
    );
}

#[test]
fn choices_report_no_current_matches_all_open() {
    let models = option(
        "model",
        OptionCategory::Model,
        "missing",
        vec![choice("a", "A", None), choice("b", "B", None)],
    );
    assert_eq!(choices_report(&models), "model:\n○ A\n○ B");
}

#[test]
fn choices_report_empty_choices_has_header() {
    let models = option("model", OptionCategory::Model, "auto", Vec::new());
    assert_eq!(choices_report(&models), "model:\n");
}

#[test]
fn choices_report_unicode_names_and_descriptions() {
    let models = option(
        "effort",
        OptionCategory::Thinking,
        "高",
        vec![choice("高", "高い", Some("多くの考慮"))],
    );
    assert_eq!(choices_report(&models), "effort:\n● 高い — 多くの考慮");
}

#[test]
fn choices_report_marks_every_duplicate_current_value() {
    let models = option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "A1", None), choice("a", "A2", None)],
    );
    assert_eq!(choices_report(&models), "model:\n● A1\n● A2");
}

#[test]
fn presets_report_empty_shapes() {
    assert_eq!(
        presets_report(&json!({})),
        "Kiro offers no permission presets."
    );
    assert_eq!(
        presets_report(&json!({"presets": []})),
        "Kiro offers no permission presets."
    );
    assert_eq!(
        presets_report(&json!({"presets": {}})),
        "Kiro offers no permission presets."
    );
    assert_eq!(
        presets_report(&json!(null)),
        "Kiro offers no permission presets."
    );
}

#[test]
fn presets_report_name_and_description() {
    let report = presets_report(&json!({"presets": [
        {"name": "Allow all", "description": "Every tool"},
    ]}));
    assert_eq!(
        report,
        "Permission presets (turn one on with /permissions add <preset>):\nAllow all — Every tool"
    );
}

#[test]
fn presets_report_falls_back_to_id() {
    let report = presets_report(&json!({"presets": [{"id": "read-only"}]}));
    assert_eq!(
        report,
        "Permission presets (turn one on with /permissions add <preset>):\nread-only"
    );
}

#[test]
fn presets_report_blank_name_falls_back_to_id() {
    let report = presets_report(&json!({"presets": [{"name": "  ", "id": "fallback"}]}));
    assert!(report.ends_with("\nfallback"));
}

#[test]
fn presets_report_skips_entries_without_name_or_id() {
    let report = presets_report(&json!({"presets": [
        {"description": "nameless"},
        {},
        {"name": "Kept"},
    ]}));
    assert_eq!(
        report,
        "Permission presets (turn one on with /permissions add <preset>):\nKept"
    );
}

#[test]
fn presets_report_trims_description_and_name() {
    let report = presets_report(&json!({"presets": [
        {"name": "  Trimmed  ", "description": "  Description  "},
    ]}));
    assert!(report.ends_with("\nTrimmed — Description"));
}

#[test]
fn presets_report_preserves_order_and_unicode() {
    let report = presets_report(&json!({"presets": [
        {"name": "α", "description": "first"},
        {"name": "β"},
    ]}));
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "Permission presets (turn one on with /permissions add <preset>):",
            "α — first",
            "β",
        ]
    );
}

macro_rules! agent_setting_feature_cases {
    ($($name:ident: ($file:expr, $key:expr) => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let settings = agent_settings(Some(&$file));
                assert_eq!(settings.get($key).cloned(), $expected);
            }
        )*
    };
}

agent_setting_feature_cases! {
    agent_setting_thinking_disabled: (json!({"chat.enableThinking": false}), "thinking") => Some(json!({"enabled": false}));
    agent_setting_thinking_enabled: (json!({"chat.enableThinking": true}), "thinking") => Some(json!({"enabled": true}));
    agent_setting_knowledge_disabled: (json!({"chat.enableKnowledge": false}), "knowledge") => Some(json!({"enabled": false}));
    agent_setting_code_intelligence_disabled: (json!({"chat.enableCodeIntelligence": false}), "codeIntelligence") => Some(json!({"enabled": false}));
    agent_setting_checkpoint_enabled: (json!({"chat.enableCheckpoint": true}), "checkpoint") => Some(json!({"enabled": true}));
    agent_setting_checkpoint_disabled: (json!({"chat.enableCheckpoint": false}), "checkpoint") => Some(json!({"enabled": false}));
    agent_setting_tangent_enabled: (json!({"chat.enableTangentMode": true}), "tangentMode") => Some(json!({"enabled": true}));
    agent_setting_disable_auto_compaction: (json!({"chat.disableAutoCompaction": true}), "disableAutoCompaction") => Some(json!({"enabled": true}));
    agent_setting_subagent_disabled: (json!({"chat.enableSubagent": false}), "_subagent") => Some(json!({"enabled": false}));
    agent_setting_delegate_enabled: (json!({"chat.enableDelegate": true}), "_delegate") => Some(json!({"enabled": true}));
    agent_setting_large_tool_output_disabled: (json!({"chat.enableLargeToolOutputHandler": false}), "largeToolOutputHandler") => Some(json!({"enabled": false}));
    agent_setting_workflows_enabled: (json!({"chat.enableWorkflows": true}), "workflows") => Some(json!({"enabled": true}));
    agent_setting_workflows_disabled: (json!({"chat.enableWorkflows": false}), "workflows") => Some(json!({"enabled": false}));
    agent_setting_session_recap_always_false: (json!({"chat.enableRecap": true}), "sessionRecap") => Some(json!({"enabled": false}));
    agent_setting_goal_always_true: (json!({"chat.enableGoal": false}), "goal") => Some(json!({"enabled": true}));
    agent_setting_string_switch_ignored: (json!({"chat.enableThinking": "false"}), "thinking") => Some(json!({"enabled": true}));
    agent_setting_number_switch_ignored: (json!({"chat.enableWorkflows": 1}), "workflows") => Some(json!({"enabled": false}));
}

#[test]
fn agent_settings_default_features_when_unset() {
    let settings = agent_settings(None);
    for feature in [
        "codeIntelligence",
        "knowledge",
        "thinking",
        "largeToolOutputHandler",
        "goal",
    ] {
        assert_eq!(settings[feature], json!({"enabled": true}), "{feature}");
    }
    assert_eq!(settings["sessionRecap"], json!({"enabled": false}));
    assert_eq!(settings["workflows"], json!({"enabled": false}));
}

#[test]
fn agent_settings_omit_unset_optional_features() {
    let settings = agent_settings(None);
    for feature in [
        "checkpoint",
        "tangentMode",
        "disableAutoCompaction",
        "_subagent",
        "_delegate",
    ] {
        assert!(!settings.contains_key(feature), "{feature}");
    }
}

#[test]
fn agent_settings_ignore_unknown_keys() {
    let settings = agent_settings(Some(&json!({"chat.unknown": true, "other.thing": 3})));
    assert!(!settings.contains_key("chat.unknown"));
    assert!(!settings.contains_key("other.thing"));
    assert_eq!(settings["thinking"], json!({"enabled": true}));
}

#[test]
fn agent_settings_non_object_input_uses_defaults() {
    assert_eq!(agent_settings(Some(&json!([1, 2]))), agent_settings(None));
    assert_eq!(
        agent_settings(Some(&json!("cli.json"))),
        agent_settings(None)
    );
    assert_eq!(agent_settings(Some(&json!(null))), agent_settings(None));
    assert_eq!(agent_settings(Some(&json!(7))), agent_settings(None));
}

#[test]
fn agent_settings_knowledge_include_patterns() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.defaultIncludePatterns": ["src/**"],
    })));
    assert_eq!(settings["knowledge"]["includePatterns"], json!(["src/**"]));
}

#[test]
fn agent_settings_knowledge_exclude_patterns() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.defaultExcludePatterns": ["node_modules/**"],
    })));
    assert_eq!(
        settings["knowledge"]["excludePatterns"],
        json!(["node_modules/**"])
    );
}

#[test]
fn agent_settings_knowledge_max_files() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.maxFiles": 500,
    })));
    assert_eq!(settings["knowledge"]["maxFiles"], json!(500));
}

#[test]
fn agent_settings_knowledge_chunk_size() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.chunkSize": 1024,
    })));
    assert_eq!(settings["knowledge"]["chunkSize"], json!(1024));
}

#[test]
fn agent_settings_knowledge_chunk_overlap() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.chunkOverlap": 128,
    })));
    assert_eq!(settings["knowledge"]["chunkOverlap"], json!(128));
}

#[test]
fn agent_settings_knowledge_index_type() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.indexType": "Best",
    })));
    assert_eq!(settings["knowledge"]["indexType"], json!("Best"));
}

#[test]
fn agent_settings_knowledge_copies_non_number_values_verbatim() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": true,
        "knowledge.maxFiles": "unbounded",
    })));
    assert_eq!(settings["knowledge"]["maxFiles"], json!("unbounded"));
}

#[test]
fn agent_settings_knowledge_nested_settings_need_enable_flag() {
    let settings = agent_settings(Some(&json!({
        "knowledge.maxFiles": 500,
        "knowledge.indexType": "Best",
    })));
    assert_eq!(settings["knowledge"], json!({"enabled": true}));
}

#[test]
fn agent_settings_knowledge_disabled_preserves_nested_settings() {
    let settings = agent_settings(Some(&json!({
        "chat.enableKnowledge": false,
        "knowledge.maxFiles": 500,
    })));
    assert_eq!(
        settings["knowledge"],
        json!({"enabled": false, "maxFiles": 500})
    );
}

#[test]
fn agent_settings_tool_search_needs_enabled_switch() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.minTokens": 2000,
    })));
    assert!(!settings.contains_key("toolSearch"));
}

#[test]
fn agent_settings_tool_search_non_bool_switch_ignored() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.enabled": "true",
        "toolSearch.minTokens": 2000,
    })));
    assert!(!settings.contains_key("toolSearch"));
}

#[test]
fn agent_settings_tool_search_disabled_keeps_switch() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.enabled": false,
    })));
    assert_eq!(settings["toolSearch"], json!({"enabled": false}));
}

#[test]
fn agent_settings_tool_search_reads_min_tokens() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.enabled": true,
        "toolSearch.minTokens": 2000,
    })));
    assert_eq!(
        settings["toolSearch"],
        json!({"enabled": true, "minTokens": 2000})
    );
}

#[test]
fn agent_settings_tool_search_reads_min_pct() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.enabled": true,
        "toolSearch.minPct": 12.5,
    })));
    assert_eq!(
        settings["toolSearch"],
        json!({"enabled": true, "minPct": 12.5})
    );
}

#[test]
fn agent_settings_tool_search_ignores_non_number_limits() {
    let settings = agent_settings(Some(&json!({
        "toolSearch.enabled": true,
        "toolSearch.minPct": "ten",
        "toolSearch.minTokens": "many",
    })));
    assert_eq!(settings["toolSearch"], json!({"enabled": true}));
}

#[test]
fn agent_settings_compaction_reads_exclude_percent() {
    let settings = agent_settings(Some(&json!({
        "compaction.excludeContextWindowPercent": 5,
    })));
    assert_eq!(
        settings["compaction"],
        json!({"excludePercent": 5, "enabled": true})
    );
}

#[test]
fn agent_settings_compaction_reads_exclude_messages() {
    let settings = agent_settings(Some(&json!({
        "compaction.excludeMessages": 4,
    })));
    assert_eq!(
        settings["compaction"],
        json!({"excludeMessages": 4, "enabled": true})
    );
}

#[test]
fn agent_settings_compaction_reads_numeric_threshold() {
    let settings = agent_settings(Some(&json!({
        "compaction.autoCompactionThreshold": 0.8,
    })));
    assert_eq!(
        settings["compaction"],
        json!({"autoCompactionThreshold": 0.8, "enabled": true})
    );
}

#[test]
fn agent_settings_compaction_ignores_string_threshold() {
    let settings = agent_settings(Some(&json!({
        "compaction.autoCompactionThreshold": "high",
    })));
    assert!(!settings.contains_key("compaction"));
}

#[test]
fn agent_settings_compaction_ignores_non_object_input() {
    let settings = agent_settings(Some(&json!("not an object")));
    assert!(!settings.contains_key("compaction"));
}

#[test]
fn agent_settings_compaction_combines_fields() {
    let settings = agent_settings(Some(&json!({
        "compaction.excludeMessages": 4,
        "compaction.excludeContextWindowPercent": 5,
        "compaction.autoCompactionThreshold": 90,
    })));
    assert_eq!(
        settings["compaction"],
        json!({
            "excludeMessages": 4,
            "excludePercent": 5,
            "autoCompactionThreshold": 90,
            "enabled": true,
        })
    );
}

#[test]
fn client_meta_flags_are_true() {
    let meta = client_meta(None);
    let kiro = meta["kiro"].as_object().unwrap();
    assert_eq!(kiro["openExternalUrl"], json!(true));
    assert_eq!(kiro["knowledge"], json!(true));
    assert_eq!(kiro["configurationState"], json!(true));
    assert_eq!(kiro["sharedModelPicker"], json!(true));
}

#[test]
fn client_meta_hooks_capability() {
    let meta = client_meta(None);
    assert_eq!(meta["kiro"]["hooks"], json!({"enabled": true, "v2": true}));
}

#[test]
fn client_meta_embeds_agent_settings() {
    let file = json!({"chat.enableCheckpoint": true, "chat.enableThinking": false});
    let meta = client_meta(Some(&file));
    assert_eq!(
        meta["kiro"]["settings"],
        Value::Object(agent_settings(Some(&file)))
    );
    assert_eq!(
        meta["kiro"]["settings"]["checkpoint"],
        json!({"enabled": true})
    );
}

#[test]
fn client_meta_only_has_kiro_key() {
    let meta = client_meta(None);
    assert_eq!(meta.len(), 1);
    assert!(meta.contains_key("kiro"));
}

#[test]
fn new_session_meta_empty_is_none() {
    assert_eq!(new_session_meta(&[]), None);
    assert_eq!(
        new_session_meta(&[option("autopilot", OptionCategory::Other, "on", Vec::new())]),
        None
    );
}

#[test]
fn new_session_meta_mode_maps_to_mode_id() {
    let meta = new_session_meta(&[option("mode", OptionCategory::Mode, "plan", Vec::new())]);
    assert_eq!(
        meta,
        json!({"kiro": {"modeId": "plan"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_model_maps_to_model_id() {
    let meta = new_session_meta(&[option("model", OptionCategory::Model, "auto", Vec::new())]);
    assert_eq!(
        meta,
        json!({"kiro": {"modelId": "auto"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_effort_maps_to_effort_level() {
    let meta = new_session_meta(&[option(
        "effortLevel",
        OptionCategory::Thinking,
        "high",
        Vec::new(),
    )]);
    assert_eq!(
        meta,
        json!({"kiro": {"effortLevel": "high"}})
            .as_object()
            .cloned()
    );
}

#[test]
fn new_session_meta_first_mode_wins() {
    let meta = new_session_meta(&[
        option("mode", OptionCategory::Mode, "first", Vec::new()),
        option("mode", OptionCategory::Mode, "second", Vec::new()),
    ]);
    assert_eq!(
        meta,
        json!({"kiro": {"modeId": "first"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_first_model_wins() {
    let meta = new_session_meta(&[
        option("model", OptionCategory::Model, "first", Vec::new()),
        option("other", OptionCategory::Model, "second", Vec::new()),
    ]);
    assert_eq!(
        meta,
        json!({"kiro": {"modelId": "first"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_first_effort_wins() {
    let meta = new_session_meta(&[
        option("effortLevel", OptionCategory::Thinking, "low", Vec::new()),
        option("effortLevel", OptionCategory::Thinking, "high", Vec::new()),
    ]);
    assert_eq!(
        meta,
        json!({"kiro": {"effortLevel": "low"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_empty_values_are_skipped() {
    let meta = new_session_meta(&[
        option("mode", OptionCategory::Mode, "", Vec::new()),
        option("model", OptionCategory::Model, "auto", Vec::new()),
        option("effortLevel", OptionCategory::Thinking, "", Vec::new()),
    ]);
    assert_eq!(
        meta,
        json!({"kiro": {"modelId": "auto"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_ignores_other_mode_ids() {
    let meta = new_session_meta(&[option(
        "other-mode",
        OptionCategory::Mode,
        "plan",
        Vec::new(),
    )]);
    assert_eq!(meta, None);
}

#[test]
fn new_session_meta_model_category_maps_to_model_id() {
    let meta = new_session_meta(&[option(
        "chat-model",
        OptionCategory::Model,
        "auto",
        Vec::new(),
    )]);
    assert_eq!(
        meta,
        json!({"kiro": {"modelId": "auto"}}).as_object().cloned()
    );
}

#[test]
fn new_session_meta_ignores_thinking_category_without_effort_id() {
    let meta = new_session_meta(&[option(
        "thinking",
        OptionCategory::Thinking,
        "high",
        Vec::new(),
    )]);
    assert_eq!(meta, None);
}

#[test]
fn new_session_meta_keeps_unicode_values() {
    let meta = new_session_meta(&[
        option("mode", OptionCategory::Mode, "ревьюер", Vec::new()),
        option("model", OptionCategory::Model, "модель", Vec::new()),
    ]);
    assert_eq!(
        meta,
        json!({"kiro": {"modeId": "ревьюер", "modelId": "модель"}})
            .as_object()
            .cloned()
    );
}

fn raw_select_options(value: Value) -> Vec<schema::SessionConfigSelectOption> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn group_agents_bundled_terminal_agents_rank_first() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "vibe",
        vec![
            choice("custom", "Custom", None),
            choice("vibe", "Vibe", None),
            choice("spec", "Spec", None),
            choice("plan", "Plan", None),
        ],
    );
    let raw = raw_select_options(json!([
        {"value": "custom", "name": "Custom", "_meta": {"kiro": {"source": "workspace"}}},
        {"value": "vibe", "name": "Vibe", "_meta": {"kiro": {"source": "bundled"}}},
        {"value": "spec", "name": "Spec", "_meta": {"kiro": {"source": "bundled"}}},
        {"value": "plan", "name": "Plan", "_meta": {"kiro": {"source": "bundled"}}},
    ]));
    group_agents(&mut agents, &raw);
    assert_eq!(
        agents
            .choices
            .iter()
            .map(|choice| (choice.value.as_ref(), choice.group.as_deref().unwrap()))
            .collect::<Vec<_>>(),
        [
            ("vibe", "Kiro"),
            ("spec", "Kiro"),
            ("plan", "Kiro"),
            ("custom", "Workspace agents"),
        ]
    );
}

#[test]
fn group_agents_bundled_non_terminal_goes_last() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "x",
        vec![
            choice("other", "Other", None),
            choice("hidden", "Hidden", None),
        ],
    );
    let raw = raw_select_options(json!([
        {"value": "other", "name": "Other", "_meta": {"kiro": {"source": "user"}}},
        {"value": "hidden", "name": "Hidden", "_meta": {"kiro": {"source": "bundled"}}},
    ]));
    group_agents(&mut agents, &raw);
    assert_eq!(agents.choices[0].value.as_ref(), "other");
    assert_eq!(agents.choices[1].value.as_ref(), "hidden");
    assert_eq!(agents.choices[1].group.as_deref(), Some("More Kiro agents"));
}

#[test]
fn group_agents_source_from_resource_origin() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "a",
        vec![choice("a", "A", None), choice("b", "B", None)],
    );
    let raw = raw_select_options(json!([
        {"value": "a", "name": "A", "_meta": {"kiro": {"resource": {"source": {"origin": "workspace"}}}}},
        {"value": "b", "name": "B", "_meta": {"kiro": {"resource": {"source": {"origin": "bundled"}}}}},
    ]));
    group_agents(&mut agents, &raw);
    assert_eq!(agents.choices[0].value.as_ref(), "a");
    assert_eq!(agents.choices[0].group.as_deref(), Some("Workspace agents"));
    assert_eq!(agents.choices[1].value.as_ref(), "b");
    assert_eq!(agents.choices[1].group.as_deref(), Some("More Kiro agents"));
}

#[test]
fn group_agents_missing_meta_is_your_agents() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "x",
        vec![choice("x", "X", None)],
    );
    group_agents(
        &mut agents,
        &raw_select_options(json!([{"value": "x", "name": "X"}])),
    );
    assert_eq!(agents.choices[0].group.as_deref(), Some("Your agents"));
}

#[test]
fn group_agents_unknown_source_is_your_agents() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "x",
        vec![choice("x", "X", None)],
    );
    group_agents(
        &mut agents,
        &raw_select_options(json!([
            {"value": "x", "name": "X", "_meta": {"kiro": {"source": "cloud"}}},
        ])),
    );
    assert_eq!(agents.choices[0].group.as_deref(), Some("Your agents"));
}

#[test]
fn group_agents_preserves_order_within_group() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "a",
        vec![
            choice("a", "A", None),
            choice("b", "B", None),
            choice("c", "C", None),
        ],
    );
    let raw = raw_select_options(json!([
        {"value": "a", "name": "A", "_meta": {"kiro": {"source": "user"}}},
        {"value": "b", "name": "B", "_meta": {"kiro": {"source": "user"}}},
        {"value": "c", "name": "C", "_meta": {"kiro": {"source": "user"}}},
    ]));
    group_agents(&mut agents, &raw);
    assert_eq!(
        agents
            .choices
            .iter()
            .map(|choice| choice.value.as_ref())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

#[test]
fn group_agents_overwrites_existing_groups() {
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "x",
        vec![{
            let mut choice = choice("x", "X", None);
            choice.group = Some("Old".into());
            choice
        }],
    );
    group_agents(
        &mut agents,
        &raw_select_options(json!([
            {"value": "x", "name": "X", "_meta": {"kiro": {"source": "workspace"}}},
        ])),
    );
    assert_eq!(agents.choices[0].group.as_deref(), Some("Workspace agents"));
}

#[test]
fn decorate_options_effort_level_becomes_thinking() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "effortLevel", "name": "Effort", "currentValue": "high", "options": [
            {"value": "high", "name": "High"},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "effortLevel",
        OptionCategory::Other,
        "high",
        vec![choice("high", "High", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].category, OptionCategory::Thinking);
}

#[test]
fn decorate_options_thinking_id_becomes_thinking() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "thinking", "name": "Thinking", "currentValue": "on", "options": [
            {"value": "on", "name": "On"},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "thinking",
        OptionCategory::Other,
        "on",
        vec![choice("on", "On", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].category, OptionCategory::Thinking);
}

#[test]
fn decorate_options_missing_raw_option_keeps_category() {
    let raw: Vec<schema::SessionConfigOption> = Vec::new();
    let mut options = vec![option(
        "thinking",
        OptionCategory::Other,
        "on",
        vec![choice("on", "On", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].category, OptionCategory::Other);
}

#[test]
fn decorate_options_boolean_raw_keeps_category() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "boolean", "id": "thinking", "name": "Thinking", "currentValue": true},
    ]))
    .unwrap();
    let mut options = vec![option(
        "thinking",
        OptionCategory::Other,
        "on",
        vec![choice("on", "On", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].category, OptionCategory::Other);
}

#[test]
fn decorate_options_model_rate_with_default_unit() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "opus", "options": [
            {"value": "opus", "name": "Opus", "_meta": {"kiro": {"rateMultiplier": 2}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "opus",
        vec![choice("opus", "Opus", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("2× credits")
    );
}

#[test]
fn decorate_options_model_rate_with_custom_unit() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "opus", "options": [
            {"value": "opus", "name": "Opus", "_meta": {"kiro": {"rateMultiplier": 1.5, "rateUnit": "tokens"}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "opus",
        vec![choice("opus", "Opus", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("1.5× tokens")
    );
}

#[test]
fn decorate_options_model_rate_appends_to_description() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "auto", "options": [
            {"value": "auto", "name": "Auto", "_meta": {"kiro": {"rateMultiplier": 1, "rateUnit": "credit"}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "auto",
        vec![choice("auto", "Auto", Some("Picks for you"))],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Picks for you · 1× credit")
    );
}

#[test]
fn decorate_options_model_choice_missing_from_raw_keeps_description() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "a", "options": [
            {"value": "a", "name": "A", "_meta": {"kiro": {"rateMultiplier": 1}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "A", None), choice("b", "B", Some("Keep me"))],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("1× credits")
    );
    assert_eq!(
        options[0].choices[1].description.as_deref(),
        Some("Keep me")
    );
}

#[test]
fn decorate_options_model_non_number_rate_is_ignored() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "a", "options": [
            {"value": "a", "name": "A", "_meta": {"kiro": {"rateMultiplier": "none"}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "A", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].choices[0].description, None);
}

#[test]
fn decorate_options_model_blank_rate_unit_defaults_to_credits() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "a", "options": [
            {"value": "a", "name": "A", "_meta": {"kiro": {"rateMultiplier": 3, "rateUnit": "  "}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "A", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("3× credits")
    );
}

#[test]
fn decorate_options_model_rate_from_grouped_choices() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "a", "options": [
            {"group": "g", "name": "Group", "options": [
                {"value": "a", "name": "A", "_meta": {"kiro": {"rateMultiplier": 4}}},
            ]},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "model",
        OptionCategory::Model,
        "a",
        vec![choice("a", "A", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("4× credits")
    );
}

#[test]
fn decorate_options_mode_groups_agents_from_grouped_choices() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "mode", "name": "Mode", "category": "mode", "currentValue": "vibe", "options": [
            {"group": "g", "name": "Group", "options": [
                {"value": "vibe", "name": "Vibe", "_meta": {"kiro": {"source": "bundled"}}},
                {"value": "mine", "name": "Mine", "_meta": {"kiro": {"source": "user"}}},
            ]},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "mode",
        OptionCategory::Mode,
        "vibe",
        vec![choice("mine", "Mine", None), choice("vibe", "Vibe", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(
        options[0]
            .choices
            .iter()
            .map(|choice| (choice.value.as_ref(), choice.group.as_deref().unwrap()))
            .collect::<Vec<_>>(),
        [("vibe", "Kiro"), ("mine", "Your agents")]
    );
}

#[test]
fn decorate_options_mode_outside_mode_category_not_grouped() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "mode", "name": "Mode", "category": "mode", "currentValue": "vibe", "options": [
            {"value": "vibe", "name": "Vibe", "_meta": {"kiro": {"source": "bundled"}}},
        ]},
    ]))
    .unwrap();
    let mut options = vec![option(
        "mode",
        OptionCategory::Other,
        "vibe",
        vec![choice("vibe", "Vibe", None)],
    )];
    decorate_options(&mut options, &raw);
    assert_eq!(options[0].choices[0].group, None);
}

macro_rules! subtask_id_cases {
    ($($name:ident: $meta:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let value = $meta;
                assert_eq!(tool_subtask_id(value.as_object()).as_deref(), $expected);
            }
        )*
    };
}

subtask_id_cases! {
    subtask_id_none_meta: Value::Null => None;
    subtask_id_missing_kiro: json!({"other": {"agentSubtaskId": "sub"}}) => None;
    subtask_id_non_object_kiro: json!({"kiro": "sub"}) => None;
    subtask_id_missing_id: json!({"kiro": {}}) => None;
    subtask_id_non_string: json!({"kiro": {"agentSubtaskId": 5}}) => None;
    subtask_id_empty: json!({"kiro": {"agentSubtaskId": ""}}) => None;
    subtask_id_whitespace: json!({"kiro": {"agentSubtaskId": "  "}}) => None;
    subtask_id_trims: json!({"kiro": {"agentSubtaskId": "  sub-1  "}}) => Some("sub-1");
}

macro_rules! subtask_spawn_flag_cases {
    ($($name:ident: $meta:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let value = $meta;
                assert_eq!(tool_is_subtask_spawn(value.as_object()), $expected);
            }
        )*
    };
}

subtask_spawn_flag_cases! {
    subtask_flag_none: Value::Null => false;
    subtask_flag_agent_subtask: json!({"kiro": {"kind": "agent-subtask"}}) => true;
    subtask_flag_other_kind: json!({"kiro": {"kind": "agent"}}) => false;
    subtask_flag_non_string_kind: json!({"kiro": {"kind": 1}}) => false;
    subtask_flag_missing_kind: json!({"kiro": {"agentSubtaskId": "sub"}}) => false;
    subtask_flag_case_sensitive: json!({"kiro": {"kind": "Agent-Subtask"}}) => false;
    subtask_flag_missing_kiro: json!({"kind": "agent-subtask"}) => false;
}

#[test]
fn subtask_spawn_reads_input_and_id() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: ignored",
        "rawInput": {"name": "  general  ", "prompt": "  Read this  "},
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "  sub-1  "}},
    }));
    assert_eq!(
        subtask_spawn(&call),
        Some(SubtaskSpawn {
            id: "sub-1".into(),
            name: Some("general".into()),
            prompt: Some("Read this".into()),
        })
    );
}

#[test]
fn subtask_spawn_uses_title_when_name_missing() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "  Sub-agent: scan  ",
        "rawInput": {"prompt": "Scan it"},
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-1"}},
    }));
    let spawn = subtask_spawn(&call).unwrap();
    assert_eq!(spawn.name.as_deref(), Some("Sub-agent: scan"));
    assert_eq!(spawn.prompt.as_deref(), Some("Scan it"));
}

#[test]
fn subtask_spawn_uses_title_when_input_name_blank() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: fallback",
        "rawInput": {"name": "   "},
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-1"}},
    }));
    assert_eq!(
        subtask_spawn(&call).unwrap().name.as_deref(),
        Some("Sub-agent: fallback")
    );
}

#[test]
fn subtask_spawn_without_title_or_name_has_no_name() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "   ",
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-1"}},
    }));
    let spawn = subtask_spawn(&call).unwrap();
    assert_eq!(spawn.name, None);
    assert_eq!(spawn.prompt, None);
}

#[test]
fn subtask_spawn_input_not_object_uses_title() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: bare",
        "rawInput": "plain text",
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-1"}},
    }));
    let spawn = subtask_spawn(&call).unwrap();
    assert_eq!(spawn.name.as_deref(), Some("Sub-agent: bare"));
    assert_eq!(spawn.prompt, None);
}

#[test]
fn subtask_spawn_requires_kind_and_id() {
    let no_kind = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: x",
        "_meta": {"kiro": {"agentSubtaskId": "sub-1"}},
    }));
    assert_eq!(subtask_spawn(&no_kind), None);
    let no_id = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: x",
        "_meta": {"kiro": {"kind": "agent-subtask"}},
    }));
    assert_eq!(subtask_spawn(&no_id), None);
    let no_meta = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: x",
    }));
    assert_eq!(subtask_spawn(&no_meta), None);
}

#[test]
fn subtask_spawn_raw_input_name_wins_over_title() {
    let call = tool_call(json!({
        "toolCallId": "t1",
        "title": "Sub-agent: title name",
        "rawInput": {"name": "input name"},
        "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-1"}},
    }));
    assert_eq!(
        subtask_spawn(&call).unwrap().name.as_deref(),
        Some("input name")
    );
}

macro_rules! subtask_answer_cases {
    ($($name:ident: $raw:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let raw = $raw;
                assert_eq!(subtask_answer(Some(&raw)).as_deref(), $expected);
            }
        )*
    };
}

subtask_answer_cases! {
    subtask_answer_string: json!("  the answer  ") => Some("the answer");
    subtask_answer_object_output: json!({"output": "  out  "}) => Some("out");
    subtask_answer_object_message: json!({"message": "msg"}) => Some("msg");
    subtask_answer_object_answer: json!({"answer": "ans"}) => Some("ans");
    subtask_answer_object_result: json!({"result": "res"}) => Some("res");
    subtask_answer_object_precedence: json!({"output": "first", "message": "second"}) => Some("first");
    subtask_answer_blank_string: json!("   ") => None;
    subtask_answer_empty_object: json!({}) => None;
    subtask_answer_non_string_output: json!({"output": 5}) => None;
    subtask_answer_empty_output_does_not_fall_back: json!({"output": "  ", "message": "msg"}) => None;
    subtask_answer_array: json!(["out"]) => None;
    subtask_answer_number: json!(4) => None;
    subtask_answer_bool: json!(true) => None;
    subtask_answer_null: json!(null) => None;
}

#[test]
fn subtask_answer_none_is_none() {
    assert_eq!(subtask_answer(None), None);
}

macro_rules! subtask_error_cases {
    ($($name:ident: $raw:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let raw = $raw;
                assert_eq!(subtask_error(Some(&raw)).as_deref(), $expected);
            }
        )*
    };
}

subtask_error_cases! {
    subtask_error_from_string: json!("  failed  ") => Some("failed");
    subtask_error_from_object_output: json!({"output": "output error"}) => Some("output error");
    subtask_error_from_object_message: json!({"message": "message error"}) => Some("message error");
    subtask_error_from_object_error: json!({"error": "  error detail  "}) => Some("error detail");
    subtask_error_blank_error: json!({"error": "   "}) => None;
    subtask_error_non_string_error: json!({"error": 5}) => None;
    subtask_error_empty_object: json!({}) => None;
    subtask_error_array: json!(["error"]) => None;
    subtask_error_answer_wins_over_error: json!({"output": "answer", "error": "error"}) => Some("answer");
}

#[test]
fn subtask_error_none_is_none() {
    assert_eq!(subtask_error(None), None);
}

macro_rules! subtask_aborted_cases {
    ($($name:ident: $raw:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let raw = $raw;
                assert_eq!(subtask_aborted(Some(&raw)), $expected);
            }
        )*
    };
}

subtask_aborted_cases! {
    subtask_aborted_object_true: json!({"aborted": true}) => true;
    subtask_aborted_object_false: json!({"aborted": false}) => false;
    subtask_aborted_object_string_true: json!({"aborted": "true"}) => false;
    subtask_aborted_object_missing: json!({}) => false;
    subtask_aborted_string_aborted: json!("aborted") => true;
    subtask_aborted_string_uppercase: json!("ABORTED") => true;
    subtask_aborted_string_padded: json!("  cancelled  ") => true;
    subtask_aborted_string_canceled: json!("canceled") => true;
    subtask_aborted_string_cancel: json!("cancel") => false;
    subtask_aborted_string_other: json!("done") => false;
    subtask_aborted_array: json!([true]) => false;
    subtask_aborted_number: json!(1) => false;
    subtask_aborted_null: json!(null) => false;
}

#[test]
fn subtask_aborted_none_is_false() {
    assert_eq!(subtask_aborted(None), false);
}

macro_rules! origin_cases {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(origin(&$value).as_deref(), $expected);
            }
        )*
    };
}

origin_cases! {
    origin_reads_pointer: json!({"_meta": {"kiro": {"resource": {"source": {"origin": "workspace"}}}}}) => Some("workspace");
    origin_missing_meta: json!({"resource": {"source": {"origin": "workspace"}}}) => None;
    origin_missing_source: json!({"_meta": {"kiro": {"resource": {"origin": "workspace"}}}}) => None;
    origin_non_string: json!({"_meta": {"kiro": {"resource": {"source": {"origin": 1}}}}}) => None;
    origin_empty_string: json!({"_meta": {"kiro": {"resource": {"source": {"origin": ""}}}}}) => Some("");
}

macro_rules! parse_credits_cases {
    ($($name:ident: ($values:expr, $key:expr) => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(parse_credits($values, $key), $expected);
            }
        )*
    };
}

parse_credits_cases! {
    parse_credits_none: (None, "usage") => Vec::<Credits>::new();
    parse_credits_non_array: (Some(&json!({})), "usage") => Vec::<Credits>::new();
    parse_credits_null_array: (Some(&json!(null)), "usage") => Vec::<Credits>::new();
    parse_credits_reads_key: (Some(&json!([{"usage": 1.5}])), "usage") => vec![credits(1.5, "credit", "credits")];
    parse_credits_skips_missing_value: (Some(&json!([{"unit": "credit"}])), "usage") => Vec::<Credits>::new();
    parse_credits_skips_string_value: (Some(&json!([{"usage": "1"}])), "usage") => Vec::<Credits>::new();
    parse_credits_uses_custom_units: (Some(&json!([{"usage": 2, "unit": "token", "unitPlural": "tokens"}])), "usage") => vec![credits(2.0, "token", "tokens")];
    parse_credits_blank_unit_defaults: (Some(&json!([{"usage": 2, "unit": " ", "unitPlural": ""}])), "usage") => vec![credits(2.0, "credit", "credits")];
    parse_credits_preserves_order: (Some(&json!([{"usage": 1}, {"usage": 2}])), "usage") => vec![credits(1.0, "credit", "credits"), credits(2.0, "credit", "credits")];
    parse_credits_skips_non_objects: (Some(&json!([1, {"usage": 1}, "x"])), "usage") => vec![credits(1.0, "credit", "credits")];
    parse_credits_other_key_ignored: (Some(&json!([{"value": 1}])), "usage") => Vec::<Credits>::new();
}

#[test]
fn summed_empty_is_empty() {
    assert_eq!(summed(Vec::new()), Vec::new());
}

#[test]
fn summed_adds_same_unit() {
    assert_eq!(
        summed(vec![
            credits(1.0, "credit", "credits"),
            credits(2.5, "credit", "credits")
        ]),
        vec![credits(3.5, "credit", "credits")]
    );
}

#[test]
fn summed_keeps_different_units_separate() {
    assert_eq!(
        summed(vec![
            credits(1.0, "credit", "credits"),
            credits(2.0, "token", "tokens")
        ]),
        vec![
            credits(1.0, "credit", "credits"),
            credits(2.0, "token", "tokens")
        ]
    );
}

#[test]
fn summed_adds_three_of_same_unit() {
    assert_eq!(
        summed(vec![
            credits(1.0, "credit", "credits"),
            credits(2.0, "credit", "credits"),
            credits(3.0, "credit", "credits"),
        ]),
        vec![credits(6.0, "credit", "credits")]
    );
}

#[test]
fn summed_groups_later_duplicate_unit() {
    assert_eq!(
        summed(vec![
            credits(1.0, "credit", "credits"),
            credits(2.0, "token", "tokens"),
            credits(3.0, "credit", "credits"),
        ]),
        vec![
            credits(4.0, "credit", "credits"),
            credits(2.0, "token", "tokens")
        ]
    );
}

#[test]
fn summed_units_are_case_sensitive() {
    assert_eq!(
        summed(vec![
            credits(1.0, "Credit", "Credits"),
            credits(2.0, "credit", "credits")
        ]),
        vec![
            credits(1.0, "Credit", "Credits"),
            credits(2.0, "credit", "credits")
        ]
    );
}

#[test]
fn summed_handles_negative_values() {
    assert_eq!(
        summed(vec![
            credits(1.0, "credit", "credits"),
            credits(-2.5, "credit", "credits")
        ]),
        vec![credits(-1.5, "credit", "credits")]
    );
}

fn hook(
    name: &str,
    trigger: Option<&str>,
    action: &str,
    matcher: Option<&str>,
    enabled: bool,
) -> Hook {
    Hook {
        name: name.to_string().into(),
        trigger: trigger.map(|text| text.to_string().into()),
        action: action.to_string().into(),
        matcher: matcher.map(|text| text.to_string().into()),
        enabled,
    }
}

#[test]
fn parse_hooks_empty_shapes() {
    assert!(parse_hooks(&json!({})).is_empty());
    assert!(parse_hooks(&json!({"hooks": null})).is_empty());
    assert!(parse_hooks(&json!({"hooks": {}})).is_empty());
}

#[test]
fn parse_hooks_full_hook() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "trigger": "PostFileSave",
        "action": {"command": "cargo fmt"},
        "matcher": "\\.rs$",
        "enabled": true,
    }]}));
    assert_eq!(
        hooks,
        [hook(
            "lint",
            Some("PostFileSave"),
            "cargo fmt",
            Some("\\.rs$"),
            true
        )]
    );
}

#[test]
fn parse_hooks_meta_trigger_wins() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "trigger": "top",
        "action": {"command": "x"},
        "_meta": {"trigger": "meta"},
    }]}));
    assert_eq!(hooks[0].trigger.as_deref(), Some("meta"));
}

#[test]
fn parse_hooks_blank_meta_trigger_falls_back() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "trigger": "top",
        "action": {"command": "x"},
        "_meta": {"trigger": "  "},
    }]}));
    assert_eq!(hooks[0].trigger.as_deref(), Some("top"));
}

#[test]
fn parse_hooks_prompt_action_fallback() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "ask",
        "action": {"prompt": "Review this"},
    }]}));
    assert_eq!(hooks[0].action.as_ref(), "Review this");
}

#[test]
fn parse_hooks_command_preferred_over_prompt() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "both",
        "action": {"command": "run", "prompt": "ask"},
    }]}));
    assert_eq!(hooks[0].action.as_ref(), "run");
}

#[test]
fn parse_hooks_blank_command_falls_back_to_prompt() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "both",
        "action": {"command": "  ", "prompt": "ask"},
    }]}));
    assert_eq!(hooks[0].action.as_ref(), "ask");
}

#[test]
fn parse_hooks_missing_action_is_empty() {
    let hooks = parse_hooks(&json!({"hooks": [{"name": "bare"}]}));
    assert_eq!(hooks, [hook("bare", None, "", None, true)]);
}

#[test]
fn parse_hooks_missing_name_is_skipped() {
    let hooks = parse_hooks(&json!({"hooks": [
        {"action": {"command": "x"}},
        {"name": "  "},
        {"name": "kept"},
    ]}));
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].name.as_ref(), "kept");
}

#[test]
fn parse_hooks_meta_matcher_wins() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "matcher": "top",
        "_meta": {"matcher": "meta"},
    }]}));
    assert_eq!(hooks[0].matcher.as_deref(), Some("meta"));
}

#[test]
fn parse_hooks_disabled_by_top_level_false() {
    let hooks = parse_hooks(&json!({"hooks": [{"name": "lint", "enabled": false}]}));
    assert!(!hooks[0].enabled);
}

#[test]
fn parse_hooks_meta_enabled_wins_over_top_false() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "enabled": false,
        "_meta": {"enabled": true},
    }]}));
    assert!(hooks[0].enabled);
}

#[test]
fn parse_hooks_meta_disabled_wins_over_top_true() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "lint",
        "enabled": true,
        "_meta": {"enabled": false},
    }]}));
    assert!(!hooks[0].enabled);
}

#[test]
fn parse_hooks_non_bool_enabled_keeps_true() {
    let hooks = parse_hooks(&json!({"hooks": [{"name": "lint", "enabled": "no"}]}));
    assert!(hooks[0].enabled);
}

#[test]
fn parse_hooks_trims_names_and_actions() {
    let hooks = parse_hooks(&json!({"hooks": [{
        "name": "  lint  ",
        "trigger": "  PostFileSave  ",
        "action": {"command": "  cargo fmt  "},
        "matcher": "  *.rs  ",
    }]}));
    assert_eq!(
        hooks,
        [hook(
            "lint",
            Some("PostFileSave"),
            "cargo fmt",
            Some("*.rs"),
            true
        )]
    );
}

#[test]
fn parse_hooks_skips_non_object_entries() {
    let hooks = parse_hooks(&json!({"hooks": [
        "bare",
        4,
        {"name": "ok", "action": {"command": "echo"}},
    ]}));
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].name.as_ref(), "ok");
}

fn knowledge_entry(name: &str, detail: Option<&str>) -> KnowledgeEntry {
    KnowledgeEntry {
        name: name.to_string().into(),
        detail: detail.map(|text| text.to_string().into()),
    }
}

#[test]
fn parse_knowledge_empty_shapes() {
    assert!(parse_knowledge(&json!({})).is_empty());
    assert!(parse_knowledge(&json!({"entries": null})).is_empty());
    assert!(parse_knowledge(&json!({"entries": {}})).is_empty());
}

#[test]
fn parse_knowledge_name_fallbacks() {
    let entries = parse_knowledge(&json!({"entries": [
        {"name": "named", "description": "described", "path": "/p"},
        {"description": "described"},
        {"path": "/code/app/docs"},
    ]}));
    assert_eq!(
        entries,
        [
            knowledge_entry("named", Some("/p")),
            knowledge_entry("described", None),
            knowledge_entry("/code/app/docs", None),
        ]
    );
}

#[test]
fn parse_knowledge_skips_entries_without_name_description_or_path() {
    let entries = parse_knowledge(&json!({"entries": [
        {"itemCount": 3},
        "bare",
        {"name": "kept"},
    ]}));
    assert_eq!(entries, [knowledge_entry("kept", None)]);
}

#[test]
fn parse_knowledge_detail_with_item_count() {
    let entries = parse_knowledge(&json!({"entries": [
        {"name": "src", "path": "/code/app/src", "itemCount": 12, "indexType": "Fast"},
    ]}));
    assert_eq!(
        entries[0].detail.as_deref(),
        Some("/code/app/src · 12 files · Fast")
    );
}

#[test]
fn parse_knowledge_file_count_fallback() {
    let entries = parse_knowledge(&json!({"entries": [
        {"name": "src", "fileCount": 4},
    ]}));
    assert_eq!(entries[0].detail.as_deref(), Some("4 files"));
}

#[test]
fn parse_knowledge_item_count_wins_over_file_count() {
    let entries = parse_knowledge(&json!({"entries": [
        {"name": "src", "itemCount": 2, "fileCount": 9},
    ]}));
    assert_eq!(entries[0].detail.as_deref(), Some("2 files"));
}

#[test]
fn parse_knowledge_zero_count_is_shown() {
    let entries = parse_knowledge(&json!({"entries": [{"name": "src", "itemCount": 0}]}));
    assert_eq!(entries[0].detail.as_deref(), Some("0 files"));
}

#[test]
fn parse_knowledge_omits_detail_when_path_matches_name() {
    let entries = parse_knowledge(&json!({"entries": [{
        "name": "src",
        "description": "src",
        "path": "src",
        "indexType": "Fast",
    }]}));
    assert_eq!(entries[0].name.as_ref(), "src");
    assert_eq!(entries[0].detail.as_deref(), Some("Fast"));
}

#[test]
fn parse_knowledge_index_type_only() {
    let entries = parse_knowledge(&json!({"entries": [
        {"name": "src", "indexType": "Best"},
    ]}));
    assert_eq!(entries[0].detail.as_deref(), Some("Best"));
}

#[test]
fn parse_knowledge_no_detail_is_none() {
    let entries = parse_knowledge(&json!({"entries": [{"name": "src"}]}));
    assert_eq!(entries[0].detail, None);
}

#[test]
fn parse_knowledge_action_tests() {
    let entries = parse_knowledge(&json!({"entries": [
        {"description": "docs", "path": "/code/app/docs", "fileCount": 3},
    ]}));
    assert_eq!(entries[0].name.as_ref(), "docs");
    assert_eq!(
        entries[0].detail.as_deref(),
        Some("/code/app/docs · 3 files")
    );
}

#[test]
fn code_report_no_status_no_message() {
    assert_eq!(
        code_intelligence_report(&json!({})),
        "Code intelligence reported nothing."
    );
}

#[test]
fn code_report_message_only() {
    assert_eq!(
        code_intelligence_report(&json!({"message": "  Disabled  "})),
        "Disabled"
    );
    assert_eq!(
        code_intelligence_report(&json!({"message": "   "})),
        "Code intelligence reported nothing."
    );
}

#[test]
fn code_report_initialized_true() {
    assert_eq!(
        code_intelligence_report(&json!({"status": {"initialized": true, "lspServers": []}})),
        "Code intelligence is initialized."
    );
}

#[test]
fn code_report_initialized_false() {
    assert_eq!(
        code_intelligence_report(&json!({"status": {"initialized": false}})),
        "Code intelligence is not initialized. Run /code init."
    );
}

#[test]
fn code_report_initialized_non_bool_counts_as_false() {
    assert_eq!(
        code_intelligence_report(&json!({"status": {"initialized": "yes"}})),
        "Code intelligence is not initialized. Run /code init."
    );
}

#[test]
fn code_report_initialized_missing_counts_as_false() {
    assert_eq!(
        code_intelligence_report(&json!({"status": {}})),
        "Code intelligence is not initialized. Run /code init."
    );
}

#[test]
fn code_report_status_non_object_counts_as_false() {
    assert_eq!(
        code_intelligence_report(&json!({"status": "nope"})),
        "Code intelligence is not initialized. Run /code init."
    );
}

#[test]
fn code_report_lists_lsp_servers_with_languages() {
    let report = code_intelligence_report(&json!({"status": {
        "initialized": true,
        "lspServers": [
            {"name": "rust-analyzer", "status": "not_installed", "languages": ["rust"]},
            {"name": "typescript-language-server", "status": "available", "languages": ["typescript", "javascript"]},
        ],
    }}));
    assert_eq!(
        report,
        "Code intelligence is initialized.\nrust-analyzer (rust): not installed\ntypescript-language-server (typescript, javascript): available"
    );
}

#[test]
fn code_report_skips_servers_missing_name_or_status() {
    let report = code_intelligence_report(&json!({"status": {
        "initialized": true,
        "lspServers": [
            {"status": "available"},
            {"name": "nameless"},
            "bare",
            {"name": "kept", "status": "available"},
        ],
    }}));
    assert_eq!(
        report,
        "Code intelligence is initialized.\nkept (): available"
    );
}

#[test]
fn code_report_replaces_underscores_in_status() {
    let report = code_intelligence_report(&json!({"status": {
        "initialized": true,
        "lspServers": [{"name": "srv", "status": "initializing_multiple_servers", "languages": ["go"]}],
    }}));
    assert!(report.ends_with("srv (go): initializing multiple servers"));
}

#[test]
fn code_report_joins_non_string_languages_skipping_them() {
    let report = code_intelligence_report(&json!({"status": {
        "initialized": true,
        "lspServers": [{"name": "srv", "status": "available", "languages": ["rust", 4, null]}],
    }}));
    assert!(report.ends_with("srv (rust): available"));
}

#[test]
fn code_report_handles_missing_languages_list() {
    let report = code_intelligence_report(&json!({"status": {
        "initialized": true,
        "lspServers": [{"name": "srv", "status": "available"}],
    }}));
    assert!(report.ends_with("srv (): available"));
}

macro_rules! usage_lines_cases {
    ($($name:ident: $value:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(usage_lines(&$value), $expected);
            }
        )*
    };
}

usage_lines_cases! {
    usage_lines_empty_object: json!({}) => "";
    usage_lines_root_string: json!("bare") => "";
    usage_lines_root_number: json!(5) => "";
    usage_lines_root_bool: json!(true) => "";
    usage_lines_root_null: json!(null) => "";
    usage_lines_single_field: json!({"plan": "Pro"}) => "";
    usage_lines_nested_field: json!({"limits": {"used": 12}}) => "";
    usage_lines_deep_nested: json!({"a": {"b": {"c": "d"}}}) => "";
    usage_lines_array_field: json!({"items": [{"kind": "chat"}, {"kind": "agent"}]}) => "";
    usage_lines_root_array: json!(["a", "b"]) => "";
    usage_lines_skips_nulls: json!({"a": null}) => "";
    usage_lines_empty_nested_object: json!({"a": {}}) => "";
    usage_lines_negative_number: json!({"n": -3}) => "";
    usage_lines_plan_name: json!({"planName": "KIRO PRO", "unknown": true}) => "Plan: KIRO PRO";
    usage_lines_credit_breakdown: json!({"usageBreakdowns": [
        {"resourceType": "TOKEN", "used": 10, "limit": 50},
        {"resourceType": "CREDIT", "displayName": "Credits", "used": 425, "limit": 1000, "percentage": 42.5},
    ]}) => "Credits: 425 used of 1000 included (42.5%)";
    usage_lines_reset_date: json!({"billingCycleReset": "2027-01-01"}) => "Resets: 2027-01-01";
    usage_lines_bonus_credits: json!({"bonusCredits": [
        {"name": "Trial credits", "used": 0, "total": 500, "daysUntilExpiry": 364},
    ]}) => "Bonus credits: Trial credits — 0 used of 500 (364 days left)";
    usage_lines_overage: json!({"overagesEnabled": true, "overageCapable": false, "userInfo": {"email": "hidden"}}) => "Overages: enabled\nOverage capable: no";
}

#[test]
fn kiro_state_defaults_rewind_off() {
    assert!(!KiroState::default().can_rewind);
}

#[test]
fn kiro_state_defaults_trust_on() {
    assert!(KiroState::default().trust_all_tools);
}

#[test]
fn kiro_state_defaults_optional_values() {
    let state = KiroState::default();
    assert!(state.breakdown.is_none());
    assert!(state.knowledge.is_none());
    assert!(state.sandbox.is_none());
    assert!(state.requested_tab.is_none());
    assert!(state.cli.is_none());
    assert!(state.follow_up.is_none());
    assert!(state.merge.is_none());
    assert!(state.checkpoints.is_none());
    assert!(state.previous_checkpoints.is_none());
}

#[test]
fn kiro_state_defaults_boolean_flags() {
    let state = KiroState::default();
    assert!(!state.enterprise);
    assert!(!state.turn_error_shown);
    assert!(!state.compacting);
    assert!(!state.checkpoints_on_start);
    assert!(!state.keep_checkpoints);
}

#[test]
fn kiro_state_defaults_collections_empty() {
    let state = KiroState::default();
    assert!(state.mcp_servers.is_empty());
    assert!(state.tool_tags.is_empty());
    assert!(state.steering.is_empty());
    assert!(state.hooks.is_empty());
    assert!(state.powers.is_empty());
    assert!(state.context_rules.is_empty());
    assert!(state.session_credits.is_empty());
    assert!(state.last_turn_credits.is_empty());
    assert!(state.prompts.is_empty());
    assert!(state.subtask_tools.is_empty());
    assert!(state.external_urls.is_empty());
    assert!(state.queued_steering.is_empty());
    assert!(state.jobs.is_empty());
    assert!(state.requested_files.is_empty());
}

#[test]
fn kiro_state_message_id_finds_matching_entry() {
    let mut state = KiroState::default();
    state.message_ids.push((2, "msg-2".into()));
    state.message_ids.push((5, "msg-5".into()));
    assert_eq!(state.message_id(2).map(|id| id.as_ref()), Some("msg-2"));
    assert_eq!(state.message_id(5).map(|id| id.as_ref()), Some("msg-5"));
}

#[test]
fn kiro_state_message_id_missing_is_none() {
    let mut state = KiroState::default();
    state.message_ids.push((1, "msg".into()));
    assert_eq!(state.message_id(0), None);
    assert_eq!(state.message_id(2), None);
}

#[test]
fn kiro_state_message_id_returns_first_duplicate() {
    let mut state = KiroState::default();
    state.message_ids.push((1, "first".into()));
    state.message_ids.push((1, "second".into()));
    assert_eq!(state.message_id(1).map(|id| id.as_ref()), Some("first"));
}

fn initialize_response(meta: Value) -> schema::InitializeResponse {
    serde_json::from_value(json!({
        "protocolVersion": 1,
        "agentCapabilities": {"_meta": meta},
    }))
    .unwrap()
}

#[test]
fn read_initialize_enables_rewind_when_checkpoints_true() {
    let mut state = KiroState::default();
    state.read_initialize(&initialize_response(json!({"kiro": {"checkpoints": true}})));
    assert!(state.can_rewind);
}

#[test]
fn read_initialize_disables_rewind_when_checkpoints_false() {
    let mut state = KiroState::default();
    state.read_initialize(&initialize_response(
        json!({"kiro": {"checkpoints": false}}),
    ));
    assert!(!state.can_rewind);
}

#[test]
fn read_initialize_disables_rewind_when_checkpoints_missing() {
    let mut state = KiroState {
        can_rewind: true,
        ..KiroState::default()
    };
    state.read_initialize(&initialize_response(json!({"kiro": {}})));
    assert!(!state.can_rewind);
}

#[test]
fn read_initialize_disables_rewind_when_checkpoints_not_bool() {
    let mut state = KiroState {
        can_rewind: true,
        ..KiroState::default()
    };
    state.read_initialize(&initialize_response(
        json!({"kiro": {"checkpoints": "yes"}}),
    ));
    assert!(!state.can_rewind);
}

#[test]
fn read_initialize_disables_rewind_when_meta_missing() {
    let mut state = KiroState {
        can_rewind: true,
        ..KiroState::default()
    };
    let response: schema::InitializeResponse =
        serde_json::from_value(json!({"protocolVersion": 1})).unwrap();
    state.read_initialize(&response);
    assert!(!state.can_rewind);
}

#[test]
fn reset_session_clears_transient_fields() {
    let mut state = KiroState {
        breakdown: Some(ContextBreakdown::default()),
        context_rules: vec![ContextRule {
            path: "a.rs".into(),
            matched: true,
        }],
        session_credits: vec![credits(1.0, "credit", "credits")],
        last_turn_credits: vec![credits(2.0, "credit", "credits")],
        queued_steering: vec![("id".into(), "text".into())],
        turn_error_shown: true,
        turn_usage: Some(schema::Usage::new(3, 1, 2)),
        compacting: true,
        merge: Some(commands::Merge {
            request_entry: 1,
            destination: crate::thread::kiro::commands::KiroSession {
                id: "s".into(),
                title: "t".into(),
                parent: None,
                created_at: None,
                updated_at: None,
            },
            source_label: "tangent".into(),
            branch: None,
        }),
        jobs: vec![commands::Job {
            id: "j".into(),
            kind: "shell".into(),
            description: "d".into(),
            status: "running".into(),
        }],
        ..KiroState::default()
    };
    state.message_ids.push((0, "m".into()));
    state.user_timestamps.push((0, "t".into()));
    state.subtask_tools.insert("tool".into(), "sub".into());
    state.reset_session();
    assert!(state.breakdown.is_none());
    assert!(state.context_rules.is_empty());
    assert!(state.session_credits.is_empty());
    assert!(state.last_turn_credits.is_empty());
    assert!(state.message_ids.is_empty());
    assert!(state.queued_steering.is_empty());
    assert!(!state.turn_error_shown);
    assert!(state.turn_usage.is_none());
    assert!(!state.compacting);
    assert!(state.merge.is_none());
    assert!(state.user_timestamps.is_empty());
    assert!(state.jobs.is_empty());
    assert!(state.subtask_tools.is_empty());
}

#[test]
fn reset_session_keeps_static_fields() {
    let mut state = KiroState {
        can_rewind: true,
        enterprise: true,
        ..KiroState::default()
    };
    state.trust_all_tools = false;
    state.powers.push("figma".into());
    state.mcp_servers.push(McpServer {
        name: "git".into(),
        state: McpState::Connected,
        error: None,
        tool_count: 1,
        origin: None,
    });
    state.reset_session();
    assert!(state.can_rewind);
    assert!(state.enterprise);
    assert!(!state.trust_all_tools);
    assert_eq!(state.powers, ["figma"]);
    assert_eq!(state.mcp_servers.len(), 1);
}

#[test]
fn reset_session_moves_checkpoints_to_previous() {
    let mut state = KiroState {
        checkpoints: Some(Checkpoints::new(
            Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app")),
            0,
        )),
        ..KiroState::default()
    };
    state.reset_session();
    assert!(state.checkpoints.is_none());
    assert!(state.previous_checkpoints.is_some());
    assert_eq!(
        state
            .previous_checkpoints
            .as_ref()
            .unwrap()
            .repository
            .git_dir,
        PathBuf::from("/tmp/git")
    );
}

#[test]
fn reset_session_without_checkpoints_leaves_previous() {
    let mut state = KiroState {
        previous_checkpoints: Some(Checkpoints::new(
            Repository::new(PathBuf::from("/tmp/old"), PathBuf::from("/code/app")),
            0,
        )),
        ..KiroState::default()
    };
    state.reset_session();
    assert!(state.previous_checkpoints.is_some());
}

#[test]
fn tag_turn_display_and_reference() {
    let tag = Tag::turn(3);
    assert_eq!(tag.to_string(), "3");
    assert_eq!(tag.reference(), "refs/tags/flint-checkpoint/3");
}

#[test]
fn tag_tool_display_and_reference() {
    let tag = Tag {
        turn: 2,
        tool: Some(5),
    };
    assert_eq!(tag.to_string(), "2.5");
    assert_eq!(tag.reference(), "refs/tags/flint-checkpoint/2.5");
}

#[test]
fn tag_ordering_by_turn_then_tool() {
    assert!(Tag::turn(1) < Tag::turn(2));
    assert!(
        Tag::turn(2)
            < Tag {
                turn: 2,
                tool: Some(1)
            }
    );
    assert!(
        Tag {
            turn: 2,
            tool: Some(1)
        } < Tag {
            turn: 2,
            tool: Some(2)
        }
    );
}

#[test]
fn tag_turn_zero_display() {
    assert_eq!(Tag::turn(0).to_string(), "0");
}

macro_rules! parse_tag_cases {
    ($($name:ident: $typed:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(checkpoints::parse_tag($typed), $expected);
            }
        )*
    };
}

parse_tag_cases! {
    parse_tag_plain_turn: "5" => Some(Tag::turn(5));
    parse_tag_trimmed: "  7  " => Some(Tag::turn(7));
    parse_tag_bracketed: "[4]" => Some(Tag::turn(4));
    parse_tag_turn_and_tool: "2.3" => Some(Tag { turn: 2, tool: Some(3) });
    parse_tag_bracketed_tool: "[2.3]" => Some(Tag { turn: 2, tool: Some(3) });
    parse_tag_leading_zero_turn: "01" => Some(Tag::turn(1));
    parse_tag_zero_turn_allowed: "0" => Some(Tag::turn(0));
    parse_tag_zero_tool_rejected: "2.0" => None;
    parse_tag_zero_turn_with_tool_rejected: "0.1" => None;
    parse_tag_missing_tool: "2." => None;
    parse_tag_missing_turn: ".2" => None;
    parse_tag_letters: "abc" => None;
    parse_tag_negative: "-1" => None;
    parse_tag_plus: "+1" => None;
    parse_tag_three_parts: "2.3.4" => None;
    parse_tag_empty: "" => None;
    parse_tag_spaces_inside_brackets: "[ 5 ]" => None;
    parse_tag_unmatched_open_bracket: "[5" => None;
    parse_tag_unmatched_close_bracket: "5]" => None;
    parse_tag_double_dot: "2..3" => None;
}

macro_rules! parse_request_cases {
    ($($name:ident: $words:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let owned: Vec<String> = commands::split_arguments($words);
                assert_eq!(checkpoints::parse_request(&owned), $expected);
            }
        )*
    };
}

parse_request_cases! {
    request_empty_lists: "" => Ok(Request::List { limit: None });
    request_list_lists: "list" => Ok(Request::List { limit: None });
    request_list_limit: "list --limit 5" => Ok(Request::List { limit: Some(5) });
    request_list_limit_zero: "list --limit 0" => Err("Usage: /checkpoint list [--limit N]".into());
    request_list_limit_negative: "list --limit -1" => Err("Usage: /checkpoint list [--limit N]".into());
    request_list_limit_letters: "list --limit ten" => Err("Usage: /checkpoint list [--limit N]".into());
    request_list_limit_missing: "list --limit" => Err("Usage: /checkpoint list [--limit N]".into());
    request_list_extra: "list extra" => Err("Usage: /checkpoint list [--limit N]".into());
    request_init: "init" => Ok(Request::Init);
    request_expand_turn: "expand 2" => Ok(Request::Expand(Tag::turn(2)));
    request_expand_tool_rejected: "expand 2.1" => Err("Usage: /checkpoint expand <tag> (a turn, such as 2)".into());
    request_expand_bad_tag: "expand nope" => Err("Usage: /checkpoint expand <tag> (a turn, such as 2)".into());
    request_expand_no_tag: "expand" => Err("Usage: /checkpoint expand <tag>".into());
    request_expand_extra: "expand 2 3" => Err("Usage: /checkpoint expand <tag>".into());
    request_diff_from: "diff 1" => Ok(Request::Diff { from: Tag::turn(1), to: None });
    request_diff_head: "diff 1 HEAD" => Ok(Request::Diff { from: Tag::turn(1), to: None });
    request_diff_head_case_insensitive: "diff 1 head" => Ok(Request::Diff { from: Tag::turn(1), to: None });
    request_diff_to_tool: "diff 1 2.3" => Ok(Request::Diff { from: Tag::turn(1), to: Some(Tag { turn: 2, tool: Some(3) }) });
    request_diff_bad_to: "diff 1 nope" => Err("Usage: /checkpoint diff <tag1> [tag2|HEAD]".into());
    request_diff_no_from: "diff" => Err("Usage: /checkpoint diff <tag1> [tag2|HEAD]".into());
    request_diff_extra: "diff 1 2 3" => Err("Usage: /checkpoint diff <tag1> [tag2|HEAD]".into());
    request_restore_nothing: "restore" => Ok(Request::Restore { tag: None, hard: false });
    request_restore_hard: "restore --hard" => Ok(Request::Restore { tag: None, hard: true });
    request_restore_tag_and_hard: "restore 2 --hard" => Ok(Request::Restore { tag: Some(Tag::turn(2)), hard: true });
    request_restore_hard_before_tag: "restore --hard 2.1" => Ok(Request::Restore { tag: Some(Tag { turn: 2, tool: Some(1) }), hard: true });
    request_restore_two_tags: "restore 2 3" => Err("Usage: /checkpoint restore [<tag>] [--hard]".into());
    request_restore_bad_tag: "restore nope" => Err("Usage: /checkpoint restore [<tag>] [--hard]".into());
    request_clean: "clean" => Ok(Request::Clean);
    request_clean_extra_ignored: "clean now" => Ok(Request::Clean);
    request_unknown_subcommand: "bogus" => Err("Unknown /checkpoint subcommand: bogus. Use init, list, expand, diff, restore or clean.".into());
}

#[test]
fn enabled_in_meta_without_checkpoint_is_false() {
    assert!(!checkpoints::enabled_in(&client_meta(None)));
    assert!(!checkpoints::enabled_in(&Map::new()));
}

#[test]
fn enabled_in_reads_checkpoint_setting() {
    let meta = client_meta(Some(&json!({"chat.enableCheckpoint": true})));
    assert!(checkpoints::enabled_in(&meta));
}

#[test]
fn enabled_in_checkpoint_false_is_false() {
    let meta = client_meta(Some(&json!({"chat.enableCheckpoint": false})));
    assert!(!checkpoints::enabled_in(&meta));
}

#[test]
fn enabled_in_non_bool_setting_is_false() {
    let meta = client_meta(Some(&json!({"chat.enableCheckpoint": "true"})));
    assert!(!checkpoints::enabled_in(&meta));
}

#[test]
fn enabled_in_non_object_kiro_is_false() {
    let mut meta = Map::new();
    meta.insert("kiro".into(), json!("no"));
    assert!(!checkpoints::enabled_in(&meta));
}

#[test]
fn changes_files_edit_without_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Edit, false));
}

#[test]
fn changes_files_delete_without_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Delete, false));
}

#[test]
fn changes_files_move_without_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Move, false));
}

#[test]
fn changes_files_execute_without_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Execute, false));
}

#[test]
fn changes_files_read_without_diff_does_not_change() {
    assert!(!checkpoints::changes_files(schema::ToolKind::Read, false));
}

#[test]
fn changes_files_search_without_diff_does_not_change() {
    assert!(!checkpoints::changes_files(schema::ToolKind::Search, false));
}

#[test]
fn changes_files_think_without_diff_does_not_change() {
    assert!(!checkpoints::changes_files(schema::ToolKind::Think, false));
}

#[test]
fn changes_files_fetch_without_diff_does_not_change() {
    assert!(!checkpoints::changes_files(schema::ToolKind::Fetch, false));
}

#[test]
fn changes_files_other_without_diff_does_not_change() {
    assert!(!checkpoints::changes_files(schema::ToolKind::Other, false));
}

#[test]
fn changes_files_read_with_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Read, true));
}

#[test]
fn changes_files_search_with_diff_changes() {
    assert!(checkpoints::changes_files(schema::ToolKind::Search, true));
}

macro_rules! parse_numstat_cases {
    ($($name:ident: $output:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(checkpoints::parse_numstat($output), $expected);
            }
        )*
    };
}

parse_numstat_cases! {
    parse_numstat_empty: "" => vec![];
    parse_numstat_single: "3\t1\tsrc/a.rs\0" => vec![FileChange { path: "src/a.rs".into(), lines: Some((3, 1)) }];
    parse_numstat_multiple: "1\t2\ta\0-\t-\tb\0" => vec![FileChange { path: "a".into(), lines: Some((1, 2)) }, FileChange { path: "b".into(), lines: None }];
    parse_numstat_binary: "-\t-\timg.png\0" => vec![FileChange { path: "img.png".into(), lines: None }];
    parse_numstat_one_binary_count: "3\t-\tx\0" => vec![FileChange { path: "x".into(), lines: None }];
    parse_numstat_missing_path: "3\t1\0" => vec![];
    parse_numstat_empty_path: "3\t1\t\0" => vec![];
    parse_numstat_leading_newline: "\n3\t1\ta.rs\0" => vec![FileChange { path: "a.rs".into(), lines: Some((3, 1)) }];
    parse_numstat_invalid_counts: "a\tb\tc\0" => vec![FileChange { path: "c".into(), lines: None }];
    parse_numstat_trailing_empty_record: "3\t1\ta\0\0" => vec![FileChange { path: "a".into(), lines: Some((3, 1)) }];
    parse_numstat_path_with_spaces: "3\t1\tdir/my file.rs\0" => vec![FileChange { path: "dir/my file.rs".into(), lines: Some((3, 1)) }];
    parse_numstat_zero_counts: "0\t0\tempty.rs\0" => vec![FileChange { path: "empty.rs".into(), lines: Some((0, 0)) }];
}

#[test]
fn parse_numstat_reads_multiple_records_in_order() {
    assert_eq!(
        checkpoints::parse_numstat("1\t2\ta\0-\t-\tb\0\n3\t4\tc\0"),
        [
            FileChange {
                path: "a".into(),
                lines: Some((1, 2))
            },
            FileChange {
                path: "b".into(),
                lines: None
            },
            FileChange {
                path: "c".into(),
                lines: Some((3, 4))
            },
        ]
    );
}

macro_rules! parse_paths_cases {
    ($($name:ident: $output:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(checkpoints::parse_paths($output), $expected);
            }
        )*
    };
}

parse_paths_cases! {
    parse_paths_empty: "" => Vec::<String>::new();
    parse_paths_single: "src/a.rs\0" => vec!["src/a.rs".to_string()];
    parse_paths_multiple: "a\0b\0" => vec!["a".to_string(), "b".to_string()];
    parse_paths_leading_newline: "\na.rs\0" => vec!["a.rs".to_string()];
    parse_paths_trailing_null: "a\0\0" => vec!["a".to_string()];
    parse_paths_empty_segments: "a\0\0b\0" => vec!["a".to_string(), "b".to_string()];
    parse_paths_unicode: "日本/語.rs\0" => vec!["日本/語.rs".to_string()];
    parse_paths_spaces_preserved: "dir/my file.rs\0" => vec!["dir/my file.rs".to_string()];
}

#[test]
fn change_line_with_counts() {
    let change = FileChange {
        path: "src/a.rs".into(),
        lines: Some((3, 1)),
    };
    assert_eq!(checkpoints::change_line(&change), "src/a.rs (+3 −1)");
}

#[test]
fn change_line_binary() {
    let change = FileChange {
        path: "img.png".into(),
        lines: None,
    };
    assert_eq!(checkpoints::change_line(&change), "img.png (binary)");
}

#[test]
fn change_line_zero_counts() {
    let change = FileChange {
        path: "a".into(),
        lines: Some((0, 0)),
    };
    assert_eq!(checkpoints::change_line(&change), "a (+0 −0)");
}

macro_rules! change_summary_cases {
    ($($name:ident: $changes:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(checkpoints::change_summary($changes), $expected);
            }
        )*
    };
}

change_summary_cases! {
    change_summary_empty: &[] => "no file changes";
    change_summary_one_text: &[FileChange { path: "a".into(), lines: Some((3, 1)) }] => "1 file (+3 −1)";
    change_summary_one_binary: &[FileChange { path: "a".into(), lines: None }] => "1 file (+0 −0)";
    change_summary_two_text: &[
        FileChange { path: "a".into(), lines: Some((1, 2)) },
        FileChange { path: "b".into(), lines: Some((3, 4)) },
    ] => "2 files (+4 −6)";
    change_summary_binary_and_text: &[
        FileChange { path: "a".into(), lines: None },
        FileChange { path: "b".into(), lines: Some((5, 1)) },
    ] => "2 files (+5 −1)";
    change_summary_three_files: &[
        FileChange { path: "a".into(), lines: Some((1, 0)) },
        FileChange { path: "b".into(), lines: Some((0, 1)) },
        FileChange { path: "c".into(), lines: None },
    ] => "3 files (+1 −1)";
}

#[test]
fn list_report_turns_and_start() {
    let turns = vec![(
        1,
        "fix cache".into(),
        vec![FileChange {
            path: "a.rs".into(),
            lines: Some((2, 1)),
        }],
    )];
    assert_eq!(
        checkpoints::list_report(&turns, 1),
        "Checkpoints:\n[1] fix cache — 1 file (+2 −1)\n[0] When checkpoints started"
    );
}

#[test]
fn list_report_quotes_and_cuts_prompts() {
    let long = "x".repeat(130);
    let turns = vec![(1, "  a\n  b  ".into(), Vec::new())];
    let report = checkpoints::list_report(&turns, 1);
    assert!(report.contains("[1] a b — no file changes"));
    let turns = vec![(1, long.as_str().into(), Vec::new())];
    let report = checkpoints::list_report(&turns, 1);
    assert!(report.contains(&format!("[1] {}… — no file changes", "x".repeat(120))));
}

#[test]
fn list_report_older_checkpoints_plural() {
    let turns = vec![(3, "three".into(), Vec::new())];
    let report = checkpoints::list_report(&turns, 5);
    assert!(report.ends_with("\n… 4 checkpoints older"));
}

#[test]
fn list_report_older_checkpoint_singular() {
    let turns = vec![(2, "two".into(), Vec::new())];
    let report = checkpoints::list_report(&turns, 2);
    assert!(report.ends_with("\n… 1 checkpoint older"));
}

#[test]
fn list_report_empty_turns_total_zero() {
    assert_eq!(
        checkpoints::list_report(&[], 0),
        "Checkpoints:\n[0] When checkpoints started"
    );
}

#[test]
fn expand_report_no_tools() {
    assert_eq!(
        checkpoints::expand_report(2, &[]),
        "[2] ran no tools that change files."
    );
}

#[test]
fn expand_report_tool_without_changes() {
    assert_eq!(
        checkpoints::expand_report(1, &[("Read".into(), Vec::new())]),
        "[1.1] Read: no file changes"
    );
}

#[test]
fn expand_report_multiple_tools_and_changes() {
    let tools = vec![
        (
            "Edit a".into(),
            vec![FileChange {
                path: "a.rs".into(),
                lines: Some((1, 2)),
            }],
        ),
        (
            "Edit b".into(),
            vec![
                FileChange {
                    path: "b.rs".into(),
                    lines: None,
                },
                FileChange {
                    path: "c.rs".into(),
                    lines: Some((3, 0)),
                },
            ],
        ),
    ];
    assert_eq!(
        checkpoints::expand_report(4, &tools),
        "[4.1] Edit a: a.rs (+1 −2)\n[4.2] Edit b: b.rs (binary), c.rs (+3 −0)"
    );
}

#[test]
fn diff_report_no_changes_to_now() {
    assert_eq!(
        checkpoints::diff_report(Tag::turn(1), None, &[]),
        "No file changes between [1] and now."
    );
}

#[test]
fn diff_report_no_changes_to_tag() {
    assert_eq!(
        checkpoints::diff_report(Tag::turn(1), Some(Tag::turn(2)), &[]),
        "No file changes between [1] and [2]."
    );
}

#[test]
fn diff_report_changes_to_now() {
    let changes = [
        FileChange {
            path: "a".into(),
            lines: Some((1, 1)),
        },
        FileChange {
            path: "b".into(),
            lines: None,
        },
    ];
    assert_eq!(
        checkpoints::diff_report(Tag::turn(1), None, &changes),
        "Changes between [1] and now:\na (+1 −1)\nb (binary)"
    );
}

#[test]
fn diff_report_changes_to_tool_tag() {
    let changes = [FileChange {
        path: "a".into(),
        lines: Some((2, 0)),
    }];
    assert_eq!(
        checkpoints::diff_report(
            Tag::turn(1),
            Some(Tag {
                turn: 2,
                tool: Some(3)
            }),
            &changes
        ),
        "Changes between [1] and [2.3]:\na (+2 −0)"
    );
}

#[test]
fn restore_notice_plain_plural() {
    let restored = Restored {
        put_back: 2,
        removed: 0,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 2 files put back"
    );
}

#[test]
fn restore_notice_singular_file() {
    let restored = Restored {
        put_back: 1,
        removed: 0,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 1 file put back"
    );
}

#[test]
fn restore_notice_zero_files() {
    let restored = Restored {
        put_back: 0,
        removed: 0,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(0), &restored),
        "Restored checkpoint [0]: 0 files put back"
    );
}

#[test]
fn restore_notice_removed_singular() {
    let restored = Restored {
        put_back: 1,
        removed: 1,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 1 file put back; removed 1 file created since"
    );
}

#[test]
fn restore_notice_removed_plural() {
    let restored = Restored {
        put_back: 1,
        removed: 2,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 1 file put back; removed 2 files created since"
    );
}

#[test]
fn restore_notice_kept_singular() {
    let restored = Restored {
        put_back: 0,
        removed: 0,
        kept: 1,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 0 files put back; kept 1 file created since (restore with --hard to remove them)"
    );
}

#[test]
fn restore_notice_kept_plural() {
    let restored = Restored {
        put_back: 0,
        removed: 0,
        kept: 3,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 0 files put back; kept 3 files created since (restore with --hard to remove them)"
    );
}

#[test]
fn restore_notice_tool_tag() {
    let restored = Restored {
        put_back: 1,
        removed: 0,
        kept: 0,
    };
    assert_eq!(
        checkpoints::restore_notice(
            Tag {
                turn: 2,
                tool: Some(1)
            },
            &restored
        ),
        "Restored checkpoint [2.1]: 1 file put back"
    );
}

#[test]
fn restore_notice_removed_before_kept() {
    let restored = Restored {
        put_back: 0,
        removed: 1,
        kept: 1,
    };
    assert_eq!(
        checkpoints::restore_notice(Tag::turn(1), &restored),
        "Restored checkpoint [1]: 0 files put back; removed 1 file created since; kept 1 file created since (restore with --hard to remove them)"
    );
}

fn lines_contain(arguments: &[String], first: &str, second: &str) -> bool {
    arguments
        .windows(2)
        .any(|pair| pair[0] == first && pair[1] == second)
}

#[test]
fn repository_arguments_start_with_work_tree_and_git_dir() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&["status"]);
    assert_eq!(
        arguments[..6]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "-C",
            "/code/app",
            "--git-dir",
            "/tmp/git",
            "--work-tree",
            "/code/app",
        ]
    );
}

#[test]
fn repository_arguments_disable_autocrlf() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "core.autocrlf=false"));
}

#[test]
fn repository_arguments_disable_safecrlf() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "core.safecrlf=false"));
}

#[test]
fn repository_arguments_disable_fsmonitor() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "core.fsmonitor=false"));
}

#[test]
fn repository_arguments_disable_gpg_signing() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "commit.gpgsign=false"));
}

#[test]
fn repository_arguments_disable_auto_gc() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "gc.auto=0"));
}

#[test]
fn repository_arguments_set_flint_identity() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(&arguments, "-c", "user.name=Flint"));
    assert!(lines_contain(
        &arguments,
        "-c",
        "user.email=flint@localhost"
    ));
}

#[test]
fn repository_arguments_point_hooks_to_git_dir() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&[]);
    assert!(lines_contain(
        &arguments,
        "-c",
        "core.hooksPath=/tmp/git/no-hooks"
    ));
}

#[test]
fn repository_arguments_append_git_command() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    let arguments = repository.arguments(&["add", "-A"]);
    assert_eq!(
        arguments[arguments.len() - 2..]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["add", "-A"]
    );
}

#[test]
fn repository_arguments_keep_spaces_in_paths() {
    let repository = Repository::new(PathBuf::from("/tmp/git dir"), PathBuf::from("/code/my app"));
    let arguments = repository.arguments(&[]);
    assert!(arguments.contains(&"/tmp/git dir".to_string()));
    assert!(arguments.contains(&"/code/my app".to_string()));
}

#[test]
fn repository_new_keeps_paths() {
    let repository = Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app"));
    assert_eq!(repository.git_dir, PathBuf::from("/tmp/git"));
    assert_eq!(repository.work_tree, PathBuf::from("/code/app"));
}

#[test]
fn repository_new_in_makes_unique_git_dirs() {
    let first = Repository::new_in(Path::new("/tmp/root"), PathBuf::from("/code/app"));
    let second = Repository::new_in(Path::new("/tmp/root"), PathBuf::from("/code/app"));
    assert_ne!(first.git_dir, second.git_dir);
    assert_eq!(first.work_tree, PathBuf::from("/code/app"));
    assert!(first.git_dir.starts_with("/tmp/root"));
    assert!(first.git_dir.to_string_lossy().ends_with(".git"));
}

fn checkpoints_with_turns() -> Checkpoints {
    let mut checkpoints = Checkpoints::new(
        Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app")),
        0,
    );
    checkpoints.turns.push(checkpoints::Turn {
        prompt: "one".into(),
        messages: 1,
        tools: vec!["Edit".into(), "Read".into()],
    });
    checkpoints.turns.push(checkpoints::Turn {
        prompt: "two".into(),
        messages: 2,
        tools: vec!["Run".into()],
    });
    checkpoints
}

#[test]
fn checkpoints_new_starts_empty() {
    let checkpoints = Checkpoints::new(
        Repository::new(PathBuf::from("/tmp/git"), PathBuf::from("/code/app")),
        2,
    );
    assert!(checkpoints.turns.is_empty());
    assert!(checkpoints.running_tools.is_empty());
    assert_eq!(checkpoints.first_message, 2);
}

#[test]
fn checkpoints_exists_turn_zero() {
    let checkpoints = checkpoints_with_turns();
    assert!(checkpoints.exists(Tag::turn(0)));
}

#[test]
fn checkpoints_exists_existing_turns() {
    let checkpoints = checkpoints_with_turns();
    assert!(checkpoints.exists(Tag::turn(1)));
    assert!(checkpoints.exists(Tag::turn(2)));
    assert!(!checkpoints.exists(Tag::turn(3)));
}

#[test]
fn checkpoints_exists_tools() {
    let checkpoints = checkpoints_with_turns();
    assert!(checkpoints.exists(Tag {
        turn: 1,
        tool: Some(1)
    }));
    assert!(checkpoints.exists(Tag {
        turn: 1,
        tool: Some(2)
    }));
    assert!(!checkpoints.exists(Tag {
        turn: 1,
        tool: Some(3)
    }));
    assert!(checkpoints.exists(Tag {
        turn: 2,
        tool: Some(1)
    }));
    assert!(!checkpoints.exists(Tag {
        turn: 2,
        tool: Some(2)
    }));
}

#[test]
fn checkpoints_exists_running_turn() {
    let mut checkpoints = checkpoints_with_turns();
    checkpoints
        .running_tools
        .push(("tool".into(), "Edit".into()));
    assert!(checkpoints.exists(Tag {
        turn: 3,
        tool: Some(1)
    }));
    assert!(!checkpoints.exists(Tag {
        turn: 3,
        tool: Some(2)
    }));
}

#[test]
fn checkpoints_previous_turn() {
    assert_eq!(Checkpoints::previous(Tag::turn(3)), Tag::turn(2));
}

#[test]
fn checkpoints_previous_turn_zero_saturates() {
    assert_eq!(Checkpoints::previous(Tag::turn(0)), Tag::turn(0));
}

#[test]
fn checkpoints_previous_tool() {
    assert_eq!(
        Checkpoints::previous(Tag {
            turn: 2,
            tool: Some(3)
        }),
        Tag {
            turn: 2,
            tool: Some(2)
        }
    );
}

#[test]
fn checkpoints_previous_first_tool() {
    assert_eq!(
        Checkpoints::previous(Tag {
            turn: 2,
            tool: Some(1)
        }),
        Tag::turn(1)
    );
}

#[test]
fn checkpoints_previous_first_tool_of_zero_turn() {
    assert_eq!(
        Checkpoints::previous(Tag {
            turn: 0,
            tool: Some(1)
        }),
        Tag::turn(0)
    );
}
