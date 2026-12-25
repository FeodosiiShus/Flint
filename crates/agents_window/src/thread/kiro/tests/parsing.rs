//! Unit tests of what the Kiro module reads from Kiro's frames and the
//! user's settings, and of the text it shows for them.

use std::path::Path;

use agent_client_protocol_schema::v1 as schema;
use serde_json::{Value, json};

use super::{fixture, fixtures};
use crate::thread::{
    OptionCategory, OptionChoice, OptionSource, ThreadOption,
    kiro::*,
    sessions::{AgentFeatures, SignIn},
};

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

fn session_new_options() -> Vec<schema::SessionConfigOption> {
    serde_json::from_value(fixture(fixtures::SESSION_NEW)["configOptions"].clone()).unwrap()
}

fn select_choices(raw: &schema::SessionConfigOption) -> Vec<schema::SessionConfigSelectOption> {
    let schema::SessionConfigKind::Select(select) = &raw.kind else {
        panic!("not a select");
    };
    match &select.options {
        schema::SessionConfigSelectOptions::Ungrouped(choices) => choices.clone(),
        _ => panic!("grouped"),
    }
}

fn sign_in(id: &str, terminal_command: Option<&str>) -> SignIn {
    SignIn {
        id: id.to_string().into(),
        name: id.to_string().into(),
        description: None,
        terminal_command: terminal_command.map(|command| command.to_string().into()),
    }
}

#[test]
fn kiros_login_is_run_in_a_terminal_with_its_program() {
    let mut features = AgentFeatures {
        auth_methods: vec![
            sign_in("kiro-login", None),
            sign_in("other", None),
            sign_in("already", Some("x login")),
        ],
        ..AgentFeatures::default()
    };
    run_sign_in_in_terminal(
        &mut features,
        Path::new("/Applications/Kiro CLI.app/kiro-cli"),
    );
    assert_eq!(
        features.auth_methods[0].terminal_command.as_deref(),
        Some("'/Applications/Kiro CLI.app/kiro-cli' login")
    );
    assert_eq!(features.auth_methods[1].terminal_command, None);
    assert_eq!(
        features.auth_methods[2].terminal_command.as_deref(),
        Some("x login")
    );

    let mut signed_out = AgentFeatures::from_initialize(
        &serde_json::from_value(fixture(fixtures::INITIALIZE_SIGNED_OUT)).unwrap(),
    );
    run_sign_in_in_terminal(&mut signed_out, Path::new("kiro-cli"));
    assert_eq!(
        signed_out.auth_methods[0].terminal_command.as_deref(),
        Some("kiro-cli login")
    );

    // Started with a login, Kiro names only sign-ins that renew it.
    let mut signed_in = AgentFeatures::from_initialize(
        &serde_json::from_value(fixture(fixtures::INITIALIZE)).unwrap(),
    );
    run_sign_in_in_terminal(&mut signed_in, Path::new("kiro-cli"));
    assert_eq!(
        signed_in
            .auth_methods
            .iter()
            .map(|sign_in| (sign_in.id.as_ref(), sign_in.terminal_command.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("kiro-login", Some("kiro-cli login")),
            ("aws-builder-id", None),
            ("aws-iam-identity-center", None),
        ]
    );
}

#[test]
fn commands_parse_with_any_spacing_and_text() {
    assert_eq!(parse_command("/model\tclaude  "), Some(("model", "claude")));
    assert_eq!(
        parse_command("/tangent   ünïcode name"),
        Some(("tangent", "ünïcode name"))
    );
    assert_eq!(parse_command("/日本 語"), Some(("日本", "語")));
    assert_eq!(parse_command(""), None);
    assert_eq!(parse_command("   "), None);
    assert_eq!(parse_command("/ space"), None);
    assert_eq!(parse_command("//double"), Some(("/double", "")));
    assert_eq!(parse_command("/chat\nnew"), Some(("chat", "new")));
}

#[test]
fn the_command_table_is_unique_and_offered_in_the_menu() {
    let names: Vec<&str> = COMMANDS.iter().map(|(name, _, _)| *name).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "no command is listed twice");
    for name in [
        "chat",
        "tangent",
        "spawn",
        "checkpoint",
        "mcp",
        "model",
        "agent",
        "permissions",
        "powers",
        "memories",
        "workflow",
        "jobs",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    let menu = local_commands();
    assert_eq!(menu.len(), COMMANDS.len());
    assert!(menu.iter().all(|command| !command.description.is_empty()));
    let chat = menu.iter().find(|command| command.name == "chat").unwrap();
    assert!(chat.hint.as_deref().unwrap().contains("save"));
    assert_eq!(
        menu.iter()
            .find(|command| command.name == "clear")
            .unwrap()
            .hint,
        None
    );
}

#[test]
fn offered_commands_leave_out_agents() {
    for kind in ["custom-agent", "agent", "mode"] {
        let meta = json!({"kiro": {"type": kind}});
        assert!(!offered_command(meta.as_object()), "{kind}");
    }
    for meta in [
        json!({"kiro": {"type": "prompt"}}),
        json!({"kiro": {"type": 3}}),
        json!({"kiro": {}}),
        json!({}),
    ] {
        assert!(offered_command(meta.as_object()), "{meta}");
    }
    assert!(offered_command(None));
}

#[test]
fn agent_settings_ignore_malformed_and_unknown_entries() {
    let settings = agent_settings(Some(&json!({
        "chat.enableThinking": "yes",
        "chat.enableWorkflows": 1,
        "toolSearch.enabled": true,
        "toolSearch.minPct": "ten",
        "toolSearch.minTokens": 2000,
        "compaction.excludeMessages": 4,
        "some.unknownSetting": true,
    })));
    assert_eq!(
        settings["thinking"],
        json!({"enabled": true}),
        "a string is no switch"
    );
    assert_eq!(settings["workflows"], json!({"enabled": false}));
    assert_eq!(
        settings["toolSearch"],
        json!({"enabled": true, "minTokens": 2000})
    );
    assert_eq!(
        settings["compaction"],
        json!({"excludeMessages": 4, "enabled": true})
    );
    assert!(!settings.contains_key("some.unknownSetting"));
    assert_eq!(agent_settings(Some(&json!([1, 2]))), agent_settings(None));
    assert_eq!(
        agent_settings(Some(&json!("cli.json"))),
        agent_settings(None)
    );
    assert!(!agent_settings(None).contains_key("toolSearch"));

    let meta = client_meta(None);
    assert_eq!(meta["kiro"]["openExternalUrl"], json!(true));
    assert_eq!(meta["kiro"]["hooks"], json!({"enabled": true, "v2": true}));
    assert_eq!(
        meta["kiro"]["settings"],
        Value::Object(agent_settings(None))
    );
    assert!(read_settings_file(Path::new("/nonexistent/home")).is_none());
}

#[test]
fn session_settings_and_switches() {
    assert!(is_session_setting("memoryReflection"));
    assert!(!is_session_setting("mode"));
    assert!(!is_session_setting(""));
    let on = option(
        "autopilot",
        OptionCategory::Other,
        "on",
        vec![choice("on", "On", None), choice("off", "Off", None)],
    );
    assert_eq!(toggled(&on), Some((true, "off".into())));
    let enabled = option(
        "contentCollection",
        OptionCategory::Other,
        "disabled",
        vec![
            choice("enabled", "Enabled", None),
            choice("disabled", "Disabled", None),
        ],
    );
    assert_eq!(toggled(&enabled), Some((false, "enabled".into())));
    let three = option(
        "x",
        OptionCategory::Other,
        "a",
        vec![
            choice("a", "A", None),
            choice("b", "B", None),
            choice("c", "C", None),
        ],
    );
    assert_eq!(toggled(&three), None);
    let same = option(
        "x",
        OptionCategory::Other,
        "a",
        vec![choice("a", "A", None), choice("a", "A again", None)],
    );
    assert_eq!(toggled(&same), None);
}

#[test]
fn choices_are_listed_and_matched_by_value_or_name() {
    let models = option(
        "model",
        OptionCategory::Model,
        "auto",
        vec![
            choice("auto", "Auto", Some("1× credits")),
            choice("claude-sonnet-4.5", "Claude Sonnet 4.5", None),
        ],
    );
    assert_eq!(
        choices_report(&models),
        "model:\n● Auto — 1× credits\n○ Claude Sonnet 4.5"
    );
    assert_eq!(
        matching_choice(&models, "CLAUDE-SONNET-4.5").unwrap().value,
        "claude-sonnet-4.5"
    );
    assert_eq!(
        matching_choice(&models, " claude sonnet 4.5 ")
            .unwrap()
            .value,
        "claude-sonnet-4.5"
    );
    assert!(matching_choice(&models, "sonnet").is_none());
    assert!(matching_choice(&models, "").is_none());
    let empty = option("model", OptionCategory::Model, "", Vec::new());
    assert_eq!(choices_report(&empty), "model:\n");
}

#[test]
fn presets_are_listed_with_what_they_allow() {
    assert_eq!(
        presets_report(&json!({"presets": [
            {"id": "allow-all", "name": "Allow all", "description": "Every tool"},
            {"id": "read-only-shell"},
            {"description": "nameless"},
        ]})),
        "Permission presets (turn one on with /permissions add <preset>):\nAllow all (allow-all) — Every tool\nread-only-shell"
    );
    assert_eq!(
        presets_report(&json!({})),
        "Kiro offers no permission presets."
    );
    assert_eq!(
        presets_report(&json!({"presets": {}})),
        "Kiro offers no permission presets."
    );
}

#[test]
fn snapshots_read_kiros_notifications() {
    assert_eq!(
        parse_tool_tags(&json!({"tags": [
            {"tag": "read", "description": "Reads files"},
            {"tag": "  ", "source": "mcp"},
            {"source": "mcp"},
            {"tag": "figma", "source": "mcp"},
        ]})),
        [
            ToolTag {
                tag: "read".into(),
                source: "builtin".into(),
                description: Some("Reads files".into()),
            },
            ToolTag {
                tag: "figma".into(),
                source: "mcp".into(),
                description: None,
            },
        ]
    );
    assert!(parse_tool_tags(&json!({"tags": null})).is_empty());

    let documents = parse_steering_documents(&json!({"documents": [
        {"name": "style", "scope": "workspace", "inclusion": "always", "uri": "file:///code/app/.kiro/steering/style.md"},
        {"scope": "user"},
        {"name": "日本語"},
    ]}));
    assert_eq!(documents.len(), 2);
    assert_eq!(documents[0].inclusion.as_deref(), Some("always"));
    assert_eq!(documents[1].name, "日本語");
    assert_eq!(documents[1].scope, None);
    assert!(parse_steering_documents(&json!([])).is_empty());

    assert_eq!(
        parse_powers(&json!({"powers": [{"name": "figma"}, {"id": "stripe"}, {}, "loose"]})),
        ["figma", "stripe"]
    );
    assert!(parse_powers(&json!({})).is_empty());
}

#[test]
fn mcp_servers_read_their_state() {
    let servers = parse_mcp_servers(&json!({"servers": [
        {"name": "git", "status": "connected", "tools": [{}, {}]},
        {"name": "slow", "status": "connecting"},
        {"name": "off", "status": "disabled"},
        {"name": "sso", "status": "failed", "failedAuthorization": true},
        {"name": "broken", "status": "failed", "errorMessage": " spawn ENOENT "},
        {"name": "odd", "status": "something-new"},
        {"status": "connected"},
        {"name": "user", "_meta": {"kiro": {"resource": {"source": {"origin": "user"}}}}},
    ]}));
    let states: Vec<(&str, McpState)> = servers
        .iter()
        .map(|server| (server.name.as_ref(), server.state))
        .collect();
    assert_eq!(
        states,
        [
            ("git", McpState::Connected),
            ("slow", McpState::Connecting),
            ("off", McpState::Disabled),
            ("sso", McpState::NeedsSignIn),
            ("broken", McpState::Failed),
            ("odd", McpState::Failed),
            ("user", McpState::Failed),
        ]
    );
    assert_eq!(servers[0].tool_count, 2);
    assert_eq!(servers[4].error.as_deref(), Some("spawn ENOENT"));
    assert_eq!(servers[6].origin.as_deref(), Some("user"));
    assert!(parse_mcp_servers(&json!({})).is_empty());
    assert!(parse_mcp_servers(&json!({"servers": "many"})).is_empty());
}

#[test]
fn context_breakdowns_read_both_shapes() {
    let breakdown = parse_context_breakdown(&json!({
        "usagePercentage": 140.0,
        "summarizationThreshold": 80.0,
        "breakdown": {
            "tools": {"tokens": 900, "percent": 4.5},
            "contextFiles": {"tokens": 100, "percent": 0.5, "items": [
                {"name": "AGENTS.md", "tokens": 100, "percent": 0.5},
                {"name": "~/.kiro/skills/review/SKILL.md", "tokens": 0, "percent": 0, "progressivelyLoaded": true},
                {"tokens": 3},
            ]},
            "sessionFiles": {"items": [{"name": "src/main.rs"}]},
        },
    }))
    .unwrap();
    assert_eq!(breakdown.percent, 100., "the percentage is clamped");
    assert_eq!(breakdown.threshold, Some(80.));
    let parts: Vec<&str> = breakdown
        .parts
        .iter()
        .map(|part| part.name.as_ref())
        .collect();
    assert_eq!(parts, ["Context files", "Tools", "Session files"]);
    assert_eq!(breakdown.parts[2].tokens, 0);
    let files: Vec<&str> = breakdown
        .files
        .iter()
        .map(|file| file.name.as_ref())
        .collect();
    assert_eq!(files, ["AGENTS.md", "src/main.rs"]);

    let nested = parse_context_breakdown(&json!({"contextUsage": {
        "usagePercentage": -5, "summarizationThreshold": 70,
    }}))
    .unwrap();
    assert_eq!((nested.percent, nested.threshold), (0., Some(70.)));
    assert!(nested.parts.is_empty());
    assert!(parse_context_breakdown(&json!({"usagePercentage": "12"})).is_none());
    assert!(parse_context_breakdown(&json!({})).is_none());
}

#[test]
fn usage_reports_readable_plan_credits_reset_bonus_and_overage() {
    let data = json!({
        "planName": "KIRO PRO",
        "billingCycleReset": "2027-01-01",
        "overagesEnabled": true,
        "overageCapable": false,
        "usageBreakdowns": [
            {"resourceType": "TOKEN", "displayName": "Tokens", "used": 10, "limit": 50},
            {"resourceType": "CREDIT", "displayName": "Credits", "used": 425, "limit": 1000, "percentage": 42.5, "overageRate": 0.04, "hasLimit": true},
        ],
        "bonusCredits": [
            {"name": "Trial credits", "used": 0, "total": 500, "daysUntilExpiry": 364},
        ],
        "userInfo": {"email": "hidden@example.com"},
        "unknown": true
    });
    assert_eq!(
        super::super::usage_lines(&data),
        "Plan: KIRO PRO\nCredits: 425 used of 1000 included (42.5%)\nResets: 2027-01-01\nBonus credits: Trial credits — 0 used of 500 (364 days left)\nOverages: enabled\nOverage capable: no"
    );
}

#[test]
fn credits_are_labelled_with_their_unit() {
    let credits = |value: f64, unit: &str, plural: &str| Credits {
        value,
        unit: unit.to_string().into(),
        unit_plural: plural.to_string().into(),
    };
    assert_eq!(credits(1.0, "credit", "credits").label(), "1.00 credit");
    assert_eq!(credits(1.004, "credit", "credits").label(), "1.00 credit");
    assert_eq!(credits(0.5, "credit", "credits").label(), "0.50 credits");
    assert_eq!(credits(9.999, "credit", "credits").label(), "10.00 credits");
    assert_eq!(credits(10.0, "credit", "credits").label(), "10.0 credits");
    assert_eq!(credits(1234.56, "", "").label(), "1234.6");
    assert_eq!(credits(0.0, "crédit", "crédits").label(), "0.00 crédits");
}

#[test]
fn model_fallbacks_are_told_for_the_main_turn_only() {
    assert_eq!(
        fallback_notice(
            &json!({"from": "Opus", "to": "Sonnet", "trigger": "refusal"}),
            "model_fallback"
        )
        .as_deref(),
        Some("Opus refused; Sonnet answered instead.")
    );
    assert_eq!(
        fallback_notice(
            &json!({"from": "Opus", "trigger": "availability"}),
            "model_fallback"
        )
        .as_deref(),
        Some("Opus is unavailable.")
    );
    assert_eq!(
        fallback_notice(&json!({"to": "Sonnet"}), "model_fallback_promoted").as_deref(),
        Some("Sonnet now answers for the model in this session.")
    );
    assert_eq!(
        fallback_notice(&json!({"from": "Opus", "trigger": 5}), "model_fallback").as_deref(),
        Some("Opus failed.")
    );
    assert_eq!(
        fallback_notice(
            &json!({"from": "Opus", "agentSubtaskId": "sub-1"}),
            "model_fallback"
        ),
        None
    );
}

#[test]
fn hooks_knowledge_and_code_intelligence_read_kiros_answers() {
    let hooks = super::super::parse_hooks(&fixture(fixtures::HOOKS_LIST));
    assert!(!hooks.is_empty());
    let parsed = super::super::parse_hooks(&json!({"hooks": [
        {"name": "lint", "trigger": "postToolUse", "action": {"command": "cargo clippy"}, "enabled": false},
        {"name": "ask", "_meta": {"trigger": "stop", "matcher": "*.rs", "enabled": true}, "action": {"prompt": "Review"}},
        {"name": "bare"},
        {"action": {"command": "nameless"}},
    ]}));
    assert_eq!(parsed.len(), 3);
    assert_eq!(
        (parsed[0].action.as_ref(), parsed[0].enabled),
        ("cargo clippy", false)
    );
    assert_eq!(
        (
            parsed[1].trigger.as_deref(),
            parsed[1].matcher.as_deref(),
            parsed[1].action.as_ref()
        ),
        (Some("stop"), Some("*.rs"), "Review")
    );
    assert_eq!((parsed[2].action.as_ref(), parsed[2].enabled), ("", true));

    let knowledge = super::super::parse_knowledge(&json!({"entries": [
        {"name": "src", "path": "/code/app/src", "itemCount": 12, "indexType": "Fast"},
        {"path": "/code/app/docs"},
        {"fileCount": 3},
    ]}));
    assert_eq!(knowledge.len(), 2);
    assert_eq!(
        knowledge[0].detail.as_deref(),
        Some("/code/app/src · 12 files · Fast")
    );
    assert_eq!(knowledge[1].name, "/code/app/docs");
    assert_eq!(
        knowledge[1].detail, None,
        "the path is not repeated as detail"
    );

    assert!(
        super::super::code_intelligence_report(&fixture(fixtures::CODE_STATUS))
            .starts_with("Code intelligence is not initialized.")
    );
    assert_eq!(
        super::super::code_intelligence_report(
            &json!({"status": {"initialized": true, "lspServers": [
                {"name": "rust-analyzer", "status": "not_installed", "languages": ["rust"]},
                {"name": "nameless"},
            ]}})
        ),
        "Code intelligence is initialized.\nrust-analyzer (rust): not installed"
    );
    assert_eq!(
        super::super::code_intelligence_report(&json!({"message": "Disabled"})),
        "Disabled"
    );
    assert_eq!(
        super::super::code_intelligence_report(&json!({})),
        "Code intelligence reported nothing."
    );
}

#[test]
fn usage_leaves_unknown_fields_out() {
    assert_eq!(
        super::super::usage_lines(&json!({
            "plan": "Pro",
            "limits": {"credits": 1000, "used": 12.5, "overage": null},
            "breakdown": [{"kind": "chat"}, {"kind": "agent"}],
            "active": true,
        })),
        ""
    );
    assert_eq!(super::super::usage_lines(&json!({})), "");
    assert_eq!(super::super::usage_lines(&json!("bare")), "");
}

#[test]
fn agents_are_grouped_as_the_terminal_lists_them() {
    let raw = session_new_options();
    let mode = raw
        .iter()
        .find(|option| option.id.0.as_ref() == "mode")
        .unwrap();
    let raw_choices = select_choices(mode);
    let mut agents = option(
        "mode",
        OptionCategory::Mode,
        "reviewer",
        raw_choices
            .iter()
            .map(|raw| choice(raw.value.0.as_ref(), &raw.name, None))
            .collect(),
    );
    group_agents(&mut agents, &raw_choices);
    let grouped: Vec<(&str, &str)> = agents
        .choices
        .iter()
        .map(|choice| (choice.value.as_ref(), choice.group.as_deref().unwrap()))
        .collect();
    assert_eq!(grouped[0], ("vibe", "Kiro"));
    assert_eq!(grouped[1], ("spec", "Kiro"));
    assert_eq!(grouped[2], ("plan", "Kiro"));
    assert_eq!(grouped[3], ("reviewer", "Your agents"));
    assert!(
        grouped[4..]
            .iter()
            .all(|(_, group)| *group == "More Kiro agents")
    );

    let mut unknown = option(
        "mode",
        OptionCategory::Mode,
        "x",
        vec![choice("x", "X", None)],
    );
    group_agents(&mut unknown, &[]);
    assert_eq!(unknown.choices[0].group.as_deref(), Some("Your agents"));
}

#[test]
fn options_are_decorated_with_rates_and_categories() {
    let raw: Vec<schema::SessionConfigOption> = serde_json::from_value(json!([
        {"type": "select", "id": "model", "name": "Model", "category": "model", "currentValue": "auto", "options": [
            {"value": "auto", "name": "Auto", "description": "Picks for you", "_meta": {"kiro": {"rateMultiplier": 1, "rateUnit": "credit"}}},
            {"value": "opus", "name": "Opus", "_meta": {"kiro": {"rateMultiplier": 2.2}}},
            {"value": "free", "name": "Free", "_meta": {"kiro": {"rateMultiplier": "none"}}},
            {"value": "plain", "name": "Plain"},
        ]},
        {"type": "select", "id": "effortLevel", "name": "Effort", "currentValue": "high", "options": [
            {"value": "high", "name": "High"},
        ]},
    ]))
    .unwrap();
    let mut options = vec![
        option(
            "model",
            OptionCategory::Model,
            "auto",
            vec![
                choice("auto", "Auto", Some("Picks for you")),
                choice("opus", "Opus", None),
                choice("free", "Free", None),
                choice("plain", "Plain", None),
            ],
        ),
        option(
            "effortLevel",
            OptionCategory::Other,
            "high",
            vec![choice("high", "High", None)],
        ),
        option("missing", OptionCategory::Other, "", Vec::new()),
    ];
    decorate_options(&mut options, &raw);
    let descriptions: Vec<Option<&str>> = options[0]
        .choices
        .iter()
        .map(|choice| choice.description.as_deref())
        .collect();
    assert_eq!(
        descriptions,
        [
            Some("Picks for you · 1× credit"),
            Some("2.2× credits"),
            None,
            None
        ]
    );
    assert_eq!(options[1].category, OptionCategory::Thinking);
    assert_eq!(options[2].category, OptionCategory::Other);
}

#[test]
fn consent_reads_whatever_kiro_sends() {
    let partial = json!({"kiro": {"consent": {"triggeringResource": "rm -rf build", "persistableConsent": "no"}}});
    let consent = Consent::from_request_meta(partial.as_object()).unwrap();
    assert_eq!(consent.resource.as_deref(), Some("rm -rf build"));
    assert_eq!(consent.capability, None);
    assert!(consent.persistable, "an unreadable flag keeps the default");
    let empty = json!({"kiro": {"consent": {}}});
    assert!(Consent::from_request_meta(empty.as_object()).is_some());
    assert!(Consent::from_request_meta(None).is_none());
    assert!(Consent::from_request_meta(json!({"kiro": 1}).as_object()).is_none());
    assert_eq!(
        ConsentScope::ALL.map(ConsentScope::label),
        ["for this session", "in this workspace", "for your user"]
    );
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
fn turn_usage_reads_every_shape_kiro_uses() {
    let flat =
        parse_turn_usage(&json!({"outputTokens": 10, "uncachedInputTokens": 5, "cachedTokens": 2}))
            .unwrap();
    assert_eq!((flat.input_tokens, flat.total_tokens), (5, 15));
    assert_eq!(flat.cached_read_tokens, Some(2));
    let metrics =
        parse_turn_usage(&json!({"metrics": {"outputTokens": 1, "totalTokens": 99}})).unwrap();
    assert_eq!((metrics.input_tokens, metrics.total_tokens), (0, 99));
    assert!(parse_turn_usage(&json!({"usage": {"inputTokens": 5}})).is_none());
    assert!(parse_turn_usage(&json!({"outputTokens": -1})).is_none());
    assert!(parse_turn_usage(&json!(null)).is_none());
}

#[test]
fn a_new_session_carries_the_agent_model_and_effort_over() {
    assert_eq!(new_session_meta(&[]), None);
    let toggle = option("autopilot", OptionCategory::Other, "on", Vec::new());
    assert_eq!(new_session_meta(std::slice::from_ref(&toggle)), None);

    let mode = option("mode", OptionCategory::Mode, "plan", Vec::new());
    let model = option(
        "model",
        OptionCategory::Model,
        "claude-sonnet-4.5",
        Vec::new(),
    );
    let effort = option("effortLevel", OptionCategory::Thinking, "high", Vec::new());
    assert_eq!(
        new_session_meta(&[toggle, mode, model.clone(), effort]),
        json!({"kiro": {"modeId": "plan", "modelId": "claude-sonnet-4.5", "effortLevel": "high"}})
            .as_object()
            .cloned()
    );
    assert_eq!(
        new_session_meta(std::slice::from_ref(&model)),
        json!({"kiro": {"modelId": "claude-sonnet-4.5"}})
            .as_object()
            .cloned()
    );

    // An option without a value says nothing, and the first model wins
    // when an agent advertises two.
    let unset = option("effortLevel", OptionCategory::Thinking, "", Vec::new());
    let second_model = option("legacy-model", OptionCategory::Model, "auto", Vec::new());
    assert_eq!(
        new_session_meta(&[unset, model, second_model]),
        json!({"kiro": {"modelId": "claude-sonnet-4.5"}})
            .as_object()
            .cloned()
    );
    let unicode = option("mode", OptionCategory::Mode, "ревьюер", Vec::new());
    assert_eq!(
        new_session_meta(&[unicode]),
        json!({"kiro": {"modeId": "ревьюер"}}).as_object().cloned()
    );
}
