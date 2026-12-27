#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3287 lines")
)]
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{AppContext as _, Entity, TestAppContext};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{fixtures, *};
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    thread::{
        AgentThread, PendingPermission, SessionChange, StartOptions, ThreadEntry, ThreadEvent,
        ThreadStatus,
        child_sessions::{ChildEntry, ChildState},
    },
};

mod commands;
mod deep_kiro_regression;
mod parsing;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

pub(super) fn session_id() -> String {
    fixture(fixtures::SESSION_NEW)["sessionId"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Sends captured notifications as if they were about `session`.
fn replay(agent: &FakeAgentHandle, frames: &str, session: &str) {
    for mut frame in fixture(frames).as_array().cloned().unwrap() {
        if let Some(params) = frame.get_mut("params").and_then(Value::as_object_mut)
            && params.contains_key("sessionId")
        {
            params.insert("sessionId".into(), json!(session));
        }
        agent.send(frame);
    }
}

fn fail_with(agent: &FakeAgentHandle, id: &Value, error: &str) {
    agent.send(json!({"jsonrpc": "2.0", "id": id, "error": fixture(error)}));
}

/// A Kiro that answers setup with what Kiro CLI 3.13.0 sent, then the
/// notifications that followed, and hands every other message to `script`.
pub(super) fn kiro_agent(
    script: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                agent.respond(id, fixture(fixtures::SESSION_NEW));
                replay(agent, fixtures::SESSION_STARTED, &session_id());
            }
            _ => script(message, agent),
        }
    }))
}

pub(super) fn start(launcher: &Arc<FakeLauncher>, cx: &mut TestAppContext) -> Entity<AgentThread> {
    start_with_prompt(launcher, None, cx)
}

fn start_with_prompt(
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    let prompt = prompt.map(ToOwned::to_owned);
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::KiroCli,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".into(), "--agent-engine=v3".into()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            prompt,
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

fn kiro_agent_with_session(
    session_new: Value,
    script: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                agent.respond(id, session_new.clone());
                replay(agent, fixtures::SESSION_STARTED, &session_id());
            }
            _ => script(message, agent),
        }
    }))
}

fn answer_to(launcher: &FakeLauncher, id: &str) -> Option<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| message["id"] == json!(id) && method(message).is_none())
        .cloned()
}

fn requests(launcher: &FakeLauncher, name: &str) -> Vec<Value> {
    let agents = launcher.agents.lock();
    agents
        .iter()
        .flat_map(|agent| agent.received.lock().clone())
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
        .collect()
}

fn notices(thread: &AgentThread) -> Vec<(String, bool)> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::Notice { text, kind } => Some((text.to_string(), kind.is_error())),
            _ => None,
        })
        .collect()
}

fn send(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) {
    thread.update(cx, |thread, cx| thread.send(text.into(), cx));
    cx.run_until_parked();
}

#[test]
fn agent_settings_follow_the_terminals_defaults_and_cli_json() {
    let defaults = agent_settings(None);
    for feature in [
        "codeIntelligence",
        "knowledge",
        "thinking",
        "largeToolOutputHandler",
        "goal",
    ] {
        assert_eq!(defaults[feature], json!({"enabled": true}), "{feature}");
    }
    assert_eq!(defaults["sessionRecap"], json!({"enabled": false}));
    assert_eq!(defaults["workflows"], json!({"enabled": false}));
    assert!(!defaults.contains_key("checkpoint"));
    assert!(!defaults.contains_key("compaction"));

    let settings = agent_settings(Some(&json!({
        "chat.enableThinking": false,
        "chat.enableCheckpoint": true,
        "chat.enableTangentMode": true,
        "chat.disableAutoCompaction": true,
        "chat.enableSubagent": false,
        "chat.enableWorkflows": true,
        "chat.enableKnowledge": true,
        "knowledge.maxFiles": 500,
        "knowledge.indexType": "Best",
        "compaction.excludeContextWindowPercent": 5,
        "compaction.autoCompactionThreshold": "high",
        "toolSearch.enabled": true,
        "toolSearch.minTokens": 2000,
        "chat.defaultModel": "claude-sonnet-4.5",
    })));
    assert_eq!(settings["thinking"], json!({"enabled": false}));
    assert_eq!(settings["checkpoint"], json!({"enabled": true}));
    assert_eq!(settings["tangentMode"], json!({"enabled": true}));
    assert_eq!(settings["disableAutoCompaction"], json!({"enabled": true}));
    assert_eq!(settings["_subagent"], json!({"enabled": false}));
    assert_eq!(settings["workflows"], json!({"enabled": true}));
    assert_eq!(
        settings["knowledge"],
        json!({"enabled": true, "maxFiles": 500, "indexType": "Best"})
    );
    assert_eq!(
        settings["compaction"],
        json!({"enabled": true, "excludePercent": 5}),
        "a threshold that is not a number is left to Kiro"
    );
    assert_eq!(
        settings["toolSearch"],
        json!({"enabled": true, "minTokens": 2000})
    );

    let meta = client_meta(None);
    assert_eq!(meta["kiro"]["openExternalUrl"], json!(true));
    assert_eq!(meta["kiro"]["hooks"], json!({"enabled": true, "v2": true}));
    assert_eq!(
        meta["kiro"]["settings"]["codeIntelligence"],
        json!({"enabled": true})
    );
}

#[test]
fn commands_split_into_name_and_arguments() {
    assert_eq!(
        parse_command("/context add src/main.rs"),
        Some(("context", "add src/main.rs"))
    );
    assert_eq!(parse_command("  /compact  "), Some(("compact", "")));
    assert_eq!(parse_command("/"), None);
    assert_eq!(parse_command("hello /context"), None);
}

#[test]
fn only_the_commands_kiros_terminal_offers_are_listed() {
    let started = fixture(fixtures::SESSION_STARTED);
    let commands = started
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|frame| frame["params"]["update"]["sessionUpdate"] == "available_commands_update")
        .unwrap()["params"]["update"]["availableCommands"]
        .clone();
    let offered: Vec<&str> = commands
        .as_array()
        .unwrap()
        .iter()
        .filter(|command| offered_command(command["_meta"].as_object()))
        .filter_map(|command| command["name"].as_str())
        .collect();
    assert_eq!(offered, ["goal", "release-notes"]);
}

#[test]
fn consent_is_kept_in_the_scope_the_user_picks() {
    let meta = json!({"kiro": {"consent": {
        "capability": "shell",
        "resource": "cargo test",
        "workspaceRoot": "/code/app",
        "persistableConsent": true,
    }}});
    let consent = Consent::from_request_meta(meta.as_object()).unwrap();
    assert_eq!(consent.capability.as_deref(), Some("shell"));
    assert_eq!(
        Value::Object(
            consent.response_meta(schema::PermissionOptionKind::AllowOnce, ConsentScope::User)
        ),
        json!({"kiro": {"consent": {
            "capability": "shell", "scope": "invocation", "resource": "cargo test",
            "workspaceRoot": "/code/app",
        }}}),
        "a one-time answer covers this call only"
    );
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::AllowAlways,
            ConsentScope::Workspace
        )["kiro"]["consent"]["scope"],
        json!("workspace")
    );
    assert_eq!(
        consent.response_meta(
            schema::PermissionOptionKind::RejectAlways,
            ConsentScope::Session
        )["kiro"]["consent"]["scope"],
        json!("session")
    );
    assert!(Consent::from_request_meta(json!({"other": {}}).as_object()).is_none());
}

#[test]
fn turn_usage_reads_kiros_token_fields() {
    let usage = parse_turn_usage(&json!({"kind": "turn_completion", "tokenUsage": {
        "inputTokens": 1200, "outputTokens": 300, "cacheReadInputTokens": 800,
        "cacheWriteInputTokens": 40,
    }}))
    .unwrap();
    assert_eq!(
        (usage.input_tokens, usage.output_tokens, usage.total_tokens),
        (1200, 300, 1500)
    );
    assert_eq!(usage.cached_read_tokens, Some(800));
    assert_eq!(usage.cached_write_tokens, Some(40));
    assert!(parse_turn_usage(&json!({"promptTurnSummaries": [], "status": "failed"})).is_none());
}

#[gpui::test]
async fn a_session_shows_what_kiro_reports_at_its_start(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);

    let initialize = requests(&launcher, "initialize");
    let client_kiro = &initialize[0]["clientCapabilities"]["_meta"]["kiro"];
    assert_eq!(client_kiro["hooks"]["v2"], json!(true));
    assert_eq!(client_kiro["openExternalUrl"], json!(true));

    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let kiro = thread.kiro().unwrap();
        assert!(kiro.can_rewind);
        assert_eq!(
            kiro.sandbox.as_ref().map(|(status, _)| status.to_string()),
            Some("unavailable".into())
        );
        assert_eq!(
            kiro.hooks
                .iter()
                .map(|hook| (
                    hook.name.to_string(),
                    hook.trigger.clone(),
                    hook.action.to_string()
                ))
                .collect::<Vec<_>>(),
            [(
                "lint-on-save".to_string(),
                Some("PostFileSave".into()),
                "cargo fmt".to_string()
            )]
        );
        assert_eq!(
            kiro.tool_tags
                .iter()
                .map(|tag| tag.tag.to_string())
                .collect::<Vec<_>>(),
            ["read", "write", "shell"]
        );
        assert!(
            kiro.steering
                .iter()
                .any(|document| document.name == "style")
        );
        let breakdown = kiro.breakdown.as_ref().unwrap();
        assert_eq!(breakdown.percent, 1.);
        assert_eq!(breakdown.threshold, Some(80.));
        assert!(
            breakdown
                .files
                .iter()
                .any(|file| file.name.contains("steering/style.md"))
        );
        assert_eq!(thread.context_percent, Some(1.));
        assert_eq!(
            kiro.prompts
                .iter()
                .map(|prompt| prompt.name.to_string())
                .collect::<Vec<_>>(),
            ["goal", "release-notes"]
        );

        let mode = thread
            .options
            .iter()
            .find(|option| option.id == "mode")
            .unwrap();
        assert_eq!(mode.current, "reviewer");
        assert_eq!(
            mode.choices
                .iter()
                .map(|choice| (choice.value.to_string(), choice.group.clone()))
                .take(4)
                .collect::<Vec<_>>(),
            [
                ("vibe".to_string(), Some("Kiro".into())),
                ("spec".to_string(), Some("Kiro".into())),
                ("plan".to_string(), Some("Kiro".into())),
                ("reviewer".to_string(), Some("Your agents".into())),
            ]
        );
        assert!(
            thread
                .options
                .iter()
                .any(|option| is_session_setting(&option.id)),
            "the session settings are kept for the panel"
        );
        let names: Vec<_> = thread
            .commands
            .iter()
            .map(|command| command.name.to_string())
            .collect();
        assert!(!names.contains(&"reviewer".to_string()), "{names:?}");
        for name in [
            "release-notes",
            "context",
            "compact",
            "tools",
            "knowledge",
            "rewind",
        ] {
            assert!(names.contains(&name.to_string()), "{name} in {names:?}");
        }
    });
}

#[gpui::test]
async fn a_missing_login_offers_kiros_sign_in(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE_SIGNED_OUT)),
            Some("session/new") => fail_with(agent, id, fixtures::AUTH_REQUIRED),
            _ => {}
        }
    }));
    let thread = start(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        let ThreadStatus::Failed(reason) = &thread.status else {
            panic!("{:?}", thread.status);
        };
        assert!(reason.contains("Authentication required"), "{reason}");
        assert!(thread.needs_sign_in());
        assert_eq!(thread.features.auth_methods[0].id, "kiro-login");
        assert!(!thread.kiro().unwrap().can_rewind);
    });
}

#[gpui::test]
async fn a_failed_turn_shows_kiros_error_once(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            replay(agent, fixtures::PROMPT_FAILED, &session_id());
            fail_with(agent, &message["id"], fixtures::PROMPT_ERROR);
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    thread.read_with(cx, |thread, _| {
        let notices = notices(thread);
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(
            notices[0]
                .0
                .starts_with("Something went wrong: [Error] HTTP 403")
        );
        assert!(notices[0].1);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(
            thread.kiro().unwrap().message_id(0).is_some(),
            "the turn can be rewound to"
        );
        assert!(thread.last_turn.is_none(), "a failed turn has no credits");
    });

    // An error Kiro did not show first still reaches the transcript, with
    // the details Kiro gives beside "Internal error".
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            fail_with(agent, &message["id"], fixtures::PROMPT_ERROR);
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            notices(thread),
            [(
                "session/prompt failed: Internal error: HTTP 403 (-32603)".to_string(),
                true
            )]
        );
    });
}

#[gpui::test]
async fn an_mcp_server_that_fails_is_reported(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    replay(&launcher.agent(), fixtures::MCP_FAILED, &session_id());
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().unwrap();
        assert_eq!(kiro.mcp_servers.len(), 1);
        let server = &kiro.mcp_servers[0];
        assert_eq!(server.name, "broken-server");
        assert_eq!(server.state, McpState::Failed);
        assert!(server.error.as_deref().unwrap().contains("sandbox"));
        let notices = notices(thread);
        assert_eq!(notices.len(), 1);
        assert!(
            notices[0]
                .0
                .starts_with("MCP server \"broken-server\" failed to connect")
        );
    });

    // Notifications about another session are not this one's.
    replay(&launcher.agent(), fixtures::MCP_FAILED, "sess_other");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(notices(thread).len(), 1));
}

/// A Kiro that answers the terminal's commands with what Kiro CLI 3.13.0
/// answered.
fn commanded_kiro() -> Arc<FakeLauncher> {
    kiro_agent(|message, agent| {
        let id = &message["id"];
        let subcommand = message["params"]["subcommand"].as_str();
        match method(message) {
            Some("_kiro/session/context") => match subcommand {
                Some("add") => agent.respond(id, fixture(fixtures::CONTEXT_ADD)),
                _ => agent.respond(id, fixture(fixtures::CONTEXT_SHOW)),
            },
            Some("_kiro/hooks/list") => fail_with(agent, id, fixtures::HOOKS_LIST_DISABLED),
            Some("_kiro/account/getUsage") => agent.respond(id, fixture(fixtures::USAGE_FAILED)),
            Some("_kiro/codeIntelligence") => agent.respond(id, fixture(fixtures::CODE_STATUS)),
            Some("_kiro/knowledge") => match subcommand {
                Some("add") => agent.respond(id, fixture(fixtures::KNOWLEDGE_ADD)),
                _ => agent.respond(id, json!({"success": true, "entries": []})),
            },
            Some("_kiro/permissions/presets/list") => {
                if message["params"].get("sessionId").is_some() {
                    agent.fail(
                        id,
                        "Invalid params: sessionId is not a param of these methods",
                    );
                } else {
                    agent.respond(id, fixture(fixtures::PRESETS));
                }
            }
            Some("_kiro/session/compact") => agent.respond(id, json!({"success": true})),
            Some("session/set_config_option") => {
                agent.respond(id, fixture(fixtures::SET_MODE_PLAN))
            }
            Some("session/new") => {}
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    })
}

#[gpui::test]
async fn the_terminals_commands_run_through_kiros_methods(cx: &mut TestAppContext) {
    let launcher = commanded_kiro();
    let thread = start(&launcher, cx);

    send(&thread, "/context add main.rs", cx);
    assert_eq!(
        requests(&launcher, "_kiro/session/context"),
        [
            json!({"sessionId": session_id(), "subcommand": "add", "path": "main.rs"}),
            json!({"sessionId": session_id(), "subcommand": "show"}),
        ]
    );
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().unwrap();
        assert_eq!(kiro.context_rules.len(), 1);
        assert_eq!(kiro.context_rules[0].path, "main.rs");
        assert!(kiro.context_rules[0].matched);
        assert_eq!(
            notices(thread),
            [("Added 'main.rs' to context".to_string(), false)]
        );
        assert!(
            thread
                .entries
                .iter()
                .all(|entry| !matches!(entry, ThreadEntry::User { .. })),
            "a command is no message to the agent"
        );
    });

    send(&thread, "/hooks", cx);
    send(&thread, "/usage", cx);
    send(&thread, "/code", cx);
    send(&thread, "/knowledge add src /code/app", cx);
    send(&thread, "/permissions", cx);
    send(&thread, "/autonomous on", cx);
    send(&thread, "/model", cx);
    send(&thread, "/compact keep the API notes", cx);
    assert_eq!(
        requests(&launcher, "_kiro/codeIntelligence"),
        [json!({"sessionId": session_id(), "subcommand": "status"})]
    );
    assert_eq!(
        requests(&launcher, "_kiro/knowledge")[0],
        json!({"sessionId": session_id(), "subcommand": "add", "name": "src", "path": "/code/app"})
    );
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/list"),
        [json!({})]
    );
    assert_eq!(
        requests(&launcher, "_kiro/session/compact"),
        [json!({"sessionId": session_id(), "value": "keep the API notes"})]
    );
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    assert!(requests(&launcher, "session/prompt").is_empty());
    thread.read_with(cx, |thread, _| {
        let notices = notices(thread);
        let texts: Vec<&str> = notices.iter().map(|(text, _)| text.as_str()).collect();
        assert!(
            notices.contains(&(
                "_kiro/hooks/list failed: Internal error: _kiro/hooks/list is not available when v2Hooks is disabled (-32603)"
                    .to_string(),
                true
            )),
            "{texts:#?}"
        );
        assert!(
            texts.iter().any(|text| text.starts_with("Failed to retrieve usage information")),
            "{texts:#?}"
        );
        assert!(
            texts.iter().any(|text| text.starts_with("Code intelligence is not initialized.")
                && text.contains("rust-analyzer")),
            "{texts:#?}"
        );
        assert!(texts.iter().any(|text| text.starts_with("Indexing 'src' in background")));
        assert!(texts.iter().any(|text| text.starts_with("Permission presets")
            && text.contains("Allow all")));
        assert!(texts.contains(
            &"Autonomous mode not enabled: the command sandbox is unavailable on this machine."
        ));
        assert!(texts.contains(&"Kiro has not loaded its models yet. Try again in a moment."));
    });

    send(&thread, "/agent plan", cx);
    assert_eq!(
        requests(&launcher, "session/set_config_option"),
        [json!({"sessionId": session_id(), "configId": "mode", "value": "plan"})]
    );
    send(&thread, "/agent nobody", cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .options
                .iter()
                .find(|option| option.id == "mode")
                .unwrap()
                .current,
            "plan"
        );
        assert!(
            notices(thread)
                .last()
                .unwrap()
                .0
                .starts_with("Unknown mode: nobody")
        );
    });

    // Prompts and commands Kiro does not have go to the agent as text, as
    // the terminal sends them.
    send(&thread, "/release-notes v2", cx);
    assert_eq!(
        requests(&launcher, "session/prompt")[0]["prompt"][0]["text"],
        json!("/release-notes v2")
    );

    // A new session keeps the agent.
    send(&thread, "/clear", cx);
    let new_sessions = requests(&launcher, "session/new");
    assert_eq!(new_sessions.len(), 2);
    assert_eq!(
        new_sessions[1]["_meta"],
        json!({"kiro": {
            "modeId": "plan",
            "policyPreset": ["approve-for-me", "edit-workspace", "read-only-shell"],
        }})
    );
}

#[gpui::test]
async fn messages_join_the_running_turn(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = kiro_agent({
        let pending_turn = pending_turn.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") => *pending_turn.lock() = Some(message["id"].clone()),
            Some("_session/steer") => {
                agent.respond(&message["id"], fixture(fixtures::STEER));
                let steering = fixture(fixtures::STEERING);
                let queued = steering[0].clone();
                agent.send(queued);
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "review the parser", cx);
    send(&thread, "also check tests", cx);
    assert_eq!(
        requests(&launcher, "_session/steer"),
        [json!({"sessionId": session_id(), "message": "also check tests"})]
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.kiro().unwrap().queued_steering,
            [(
                "steer-6b0cbcfc-7c0e-4b5b-bc21-3657a1eca636".into(),
                "also check tests".into()
            )]
        );
    });

    let steering = fixture(fixtures::STEERING);
    launcher.agent().send(steering[1].clone());
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.kiro().unwrap().queued_steering.is_empty());
        assert!(thread.queue().is_paused());
        let queued = thread
            .queue()
            .iter()
            .map(|queued| queued.message.text.to_string())
            .collect::<Vec<_>>();
        assert_eq!(queued, ["also check tests"]);
        assert!(!thread.entries.iter().any(
            |entry| matches!(entry, ThreadEntry::User { text } if text == "also check tests")
        ));
    });
    let turn = pending_turn.lock().take().unwrap();
    launcher
        .agent()
        .respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.queue().is_paused());
        assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    });
}

#[gpui::test]
async fn a_steered_message_kiro_delivered_stays_out_of_the_queue(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = kiro_agent({
        let pending_turn = pending_turn.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") => *pending_turn.lock() = Some(message["id"].clone()),
            Some("_session/steer") => {
                agent.respond(&message["id"], fixture(fixtures::STEER));
                agent.send(fixture(fixtures::STEERING)[0].clone());
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "review the parser", cx);
    send(&thread, "also check tests", cx);
    launcher.agent().update(
        &session_id(),
        json!({
            "sessionUpdate": "session_info_update",
            "_meta": {"kiro": {
                "kind": "steering_injected",
                "messageId": "steer-6b0cbcfc-7c0e-4b5b-bc21-3657a1eca636",
            }},
        }),
    );
    launcher
        .agent()
        .send(fixture(fixtures::STEERING)[1].clone());
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.queue().is_empty());
        assert!(!thread.queue().is_paused());
        assert!(thread.entries.iter().any(
            |entry| matches!(entry, ThreadEntry::User { text } if text == "also check tests")
        ));
    });
    let turn = pending_turn.lock().take().unwrap();
    launcher
        .agent()
        .respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

#[gpui::test]
async fn an_unmatched_bracket_in_a_steered_message_hides_nothing_else(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "work", cx);
    send(&thread, "fix the regex [a-z", cx);
    let agent = launcher.agent();
    let session = session_id();
    for text in [
        "Before. [STEERING steer-1: fix the regex [a",
        "-z] After.",
        " More.",
    ] {
        agent.update(
            &session,
            json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
            }),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let answer = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        assert_eq!(answer, "Before.  After. More.");
    });
}

#[gpui::test]
async fn kiro_hides_steering_markers_across_streamed_chunks(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = kiro_agent({
        let pending_turn = pending_turn.clone();
        move |message, _| match method(message) {
            Some("session/prompt") => *pending_turn.lock() = Some(message["id"].clone()),
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "work", cx);
    let agent = launcher.agent();
    let session = session_id();
    for text in [
        "Before [STEE",
        "RING steer-70748cdf: fixed [the link](https://example.com)] after",
        " tail [STEE",
    ] {
        agent.update(
            &session,
            json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
            }),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let answer = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        assert_eq!(answer, "Before  after tail ");
    });
    let turn = pending_turn.lock().take().unwrap();
    agent.respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let answer = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        assert_eq!(answer, "Before  after tail [STEE");
    });
}

#[gpui::test]
async fn kiro_replayed_edits_get_their_diff_from_raw_input(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "edit-call",
            "title": "Edit File",
            "kind": "edit",
            "status": "pending",
            "rawInput": {"path": "/code/app/src/main.rs", "oldStr": "one\ntwo\n", "newStr": "one\nthree\n"},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "edit-call",
            "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "Replaced text in /code/app/src/main.rs"}}],
            "rawInput": {"path": "/code/app/src/main.rs", "oldStr": "one\ntwo\n", "newStr": "one\nthree\n"},
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("edit-call").expect("the edit tool");
        assert_eq!(tool.diffs.len(), 1);
        let diff = &tool.diffs[0];
        assert_eq!(diff.path(), std::path::Path::new("/code/app/src/main.rs"));
        assert_eq!(diff.file.old_text.as_deref(), Some("one\ntwo\n"));
        assert_eq!(diff.file.new_text, "one\nthree\n");
        assert_eq!((diff.added, diff.removed), (1, 1));
    });
}

#[gpui::test]
async fn rewinding_forks_the_session_at_the_turn(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/prompt") => {
                let assigned = fixture(fixtures::PROMPT_FAILED)[0].clone();
                agent.update(&session_id(), assigned["params"]["update"].clone());
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            Some("session/fork") => agent.respond(id, fixture(fixtures::FORK)),
            Some("session/load") => {
                let fork = fixture(fixtures::FORK)["sessionId"]
                    .as_str()
                    .unwrap()
                    .to_string();
                replay(agent, fixtures::LOAD_REPLAY, &fork);
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.read_with(cx, |thread, _| assert!(thread.can_rewind_kiro(0)));
    let changes = Arc::new(Mutex::new(Vec::new()));
    let _subscription = cx.update(|cx| {
        cx.subscribe(&thread, {
            let changes = changes.clone();
            move |_, event: &ThreadEvent, _| {
                if let ThreadEvent::SessionChanged { change, .. } = event {
                    changes.lock().push(*change);
                }
            }
        })
    });
    thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
    cx.run_until_parked();

    assert_eq!(
        *changes.lock(),
        [SessionChange::Switched],
        "Kiro keeps the original conversation, so the window keeps it too"
    );
    let forks = requests(&launcher, "session/fork");
    assert_eq!(
        forks,
        [json!({
            "sessionId": session_id(),
            "cwd": "/code/app",
            "_meta": {"kiro": {
                "messageId": "d746116d-a691-4e49-b7bf-a456c09ec938",
                "createdReason": "rewind",
            }},
        })]
    );
    let fork = fixture(fixtures::FORK)["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        requests(&launcher, "session/load")[0]["sessionId"],
        json!(fork)
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(fork.as_str()));
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(
            thread.entries.iter().any(
                |entry| matches!(entry, ThreadEntry::User { text } if text == "also check tests")
            ),
            "the fork's history is replayed"
        );
        assert!(
            thread.kiro().unwrap().message_id(0).is_none(),
            "a steering message is no turn to rewind to"
        );
    });
}

#[gpui::test]
async fn permissions_carry_kiros_consent(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/permissions/presets/remove") {
            agent.respond(&message["id"], fixture(fixtures::PRESET_REMOVED));
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/permissions policies ask-for-approval", cx);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.approves_all_tools());
    });
    let ask = |id: &str| {
        launcher.agent().ask(
            id,
            "session/request_permission",
            json!({
                "sessionId": session_id(),
                "toolCall": {"toolCallId": format!("tool-{id}"), "title": "cargo test"},
                "options": [
                    {"optionId": "allow_once", "name": "Yes", "kind": "allow_once"},
                    {"optionId": "allow_always", "name": "Always", "kind": "allow_always"},
                    {"optionId": "reject_once", "name": "No", "kind": "reject_once"},
                ],
                "_meta": {"kiro": {"consent": {
                    "capability": "shell", "resource": "cargo test",
                    "workspaceRoot": "/code/app", "persistableConsent": true,
                }}},
            }),
        )
    };
    ask("permission-1");
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        let request_id = thread.permissions[0].request_id.clone();
        thread.answer_permission_in_scope(
            &request_id,
            schema::PermissionOptionId::new("allow_always"),
            ConsentScope::Workspace,
            cx,
        );
    });
    cx.run_until_parked();

    let responses = |id: &str| {
        launcher
            .agent()
            .received
            .lock()
            .iter()
            .find(|message| message["id"] == json!(id) && method(message).is_none())
            .cloned()
            .unwrap()
    };
    let consent = json!({"kiro": {"consent": {
        "capability": "shell", "scope": "workspace", "resource": "cargo test",
        "workspaceRoot": "/code/app",
    }}});
    let answer = responses("permission-1");
    assert_eq!(answer["result"]["_meta"], consent);
    assert_eq!(
        answer["result"]["outcome"]["optionId"],
        json!("allow_always")
    );
    assert_eq!(answer["result"]["outcome"]["_meta"], consent);

    send(&thread, "/tools trust-all", cx);
    ask("permission-2");
    cx.run_until_parked();
    let answer = responses("permission-2");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    assert_eq!(
        answer["result"]["_meta"]["kiro"]["consent"]["scope"],
        json!("invocation")
    );
    thread.read_with(cx, |thread, _| assert!(thread.permissions.is_empty()));
}

#[gpui::test]
async fn kiros_requests_are_answered(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let agent = launcher.agent();
    agent.ask(
        "open-1",
        "_kiro/openExternalUrl",
        json!({"url": "https://example.invalid/oauth", "serverName": "github"}),
    );
    agent.ask("other-1", "_kiro/userInput", json!({"prompt": "?"}));
    cx.run_until_parked();
    let response = |id: &str| {
        agent
            .received
            .lock()
            .iter()
            .find(|message| message["id"] == json!(id) && method(message).is_none())
            .cloned()
            .unwrap()
    };
    assert_eq!(response("open-1")["result"], json!({"success": true}));
    assert_eq!(response("other-1")["error"]["code"], json!(-32601));
    thread.read_with(cx, |thread, _| {
        let urls = &thread.kiro().unwrap().external_urls;
        assert_eq!(urls.len(), 1);
        assert_eq!(urls[0].server.as_deref(), Some("github"));
        assert_eq!(
            notices(thread),
            [(
                "The github MCP server asks you to sign in.".to_string(),
                false
            )]
        );
    });
}

#[gpui::test]
async fn turn_credits_and_tokens_come_from_kiros_summaries(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let session = session_id();
        agent.update(
            &session,
            json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                "kind": "turn_completion", "status": "completed", "elapsedTime": 2100,
                "promptTurnSummaries": [
                    {"usage": 0.25, "unit": "credit", "unitPlural": "credits", "requestId": "r1"},
                    {"usage": 0.5, "unit": "credit", "unitPlural": "credits", "requestId": "r2"},
                ],
                "tokenUsage": {"inputTokens": 900, "outputTokens": 100},
            }}}),
        );
        agent.update(
            &session,
            json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                "kind": "session_usage",
                "credits": [{"usage": 1.75, "unit": "credit", "unitPlural": "credits"}],
            }}}),
        );
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.clone().unwrap();
        assert_eq!(turn.credits, Some(0.75));
        assert_eq!(
            (turn.input_tokens, turn.output_tokens),
            (Some(900), Some(100))
        );
        assert_eq!(thread.credits, Some(1.75));
        let kiro = thread.kiro().unwrap();
        assert_eq!(kiro.session_credits[0].label(), "1.75 credits");
        assert_eq!(kiro.last_turn_credits[0].label(), "0.75 credits");
    });
}

#[gpui::test]
async fn panels_and_renames_read_kiros_answers(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/hooks/list") => agent.respond(id, fixture(fixtures::HOOKS_LIST)),
            Some("_kiro/codeIntelligence") => agent.respond(id, fixture(fixtures::CODE_DISABLED)),
            Some("_kiro/session/recap") => fail_with(agent, id, fixtures::UNKNOWN_METHOD_ERROR),
            Some("_kiro/session/rename") => {
                agent.respond(id, json!({"success": true}));
                let mut title = fixture(fixtures::RENAME_TITLE);
                title["params"]["sessionId"] = json!(session_id());
                agent.send(title);
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, _| thread.kiro.as_mut().unwrap().hooks.clear());
    send(&thread, "/hooks", cx);
    send(&thread, "/code", cx);
    send(&thread, "/recap", cx);
    send(&thread, "/rename Renamed by Flint", cx);
    send(&thread, "/session-id", cx);
    send(&thread, "/copy", cx);
    assert_eq!(
        requests(&launcher, "_kiro/hooks/list"),
        [json!({"sessionId": session_id(), "trigger": "all", "includeDisabled": true})]
    );
    thread.update(cx, |thread, _| {
        assert_eq!(thread.take_requested_kiro_tab(), Some(KiroTab::Hooks));
        let hooks = &thread.kiro().unwrap().hooks;
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].matcher.as_deref(), Some("\\.rs$"));
        assert!(hooks[0].enabled);
        assert_eq!(thread.title, "Renamed by Flint");
        let notices = notices(thread);
        assert_eq!(
            notices,
            [
                ("Code intelligence is not enabled for this session".to_string(), true),
                (
                    "_kiro/session/recap failed: Internal error: [PersistenceClassification] Ext method \"_kiro/no/such/method\" has no persistence classification. Add it to KnownExtMethod in persistence-classification.ts. (-32603)"
                        .to_string(),
                    true
                ),
                (format!("Session id: {}", session_id()), false),
                ("Kiro has not responded yet.".to_string(), true),
            ]
        );
    });
}

fn permission_request(tool_call_id: &str) -> Value {
    json!({
        "sessionId": session_id(),
        "toolCall": {
            "toolCallId": tool_call_id,
            "title": "cargo test",
            "kind": "execute",
            "status": "pending",
        },
        "options": [
            {"optionId": "allow_once", "name": "Yes", "kind": "allow_once"},
            {"optionId": "reject_once", "name": "No", "kind": "reject_once"},
        ],
        "_meta": {"kiro": {"consent": {
            "capability": "shell",
            "resource": "cargo test",
            "workspaceRoot": "/code/app",
            "persistableConsent": true,
        }}},
    })
}

#[gpui::test]
async fn kiro_approves_everything_until_it_is_told_to_ask(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/set_config_option") => {
                let mut session = fixture(fixtures::SESSION_NEW);
                if let Some(option) = session["configOptions"].as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(
                    id,
                    json!({"configOptions": session["configOptions"].clone()}),
                );
            }
            Some("_kiro/permissions/presets/remove") => {
                agent.respond(id, fixture(fixtures::PRESET_REMOVED))
            }
            Some("_kiro/permissions/presets/add") => {
                agent.respond(id, fixture(fixtures::PRESET_ADDED))
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        assert!(thread.approves_all_tools(), "a new session does not ask");
    });
    let new_session = &requests(&launcher, "session/new")[0];
    assert_eq!(
        new_session["_meta"]["kiro"]["policyPreset"],
        json!(["approve-for-me", "edit-workspace", "read-only-shell"])
    );
    let choose = |value: &'static str, cx: &mut TestAppContext| {
        thread.update(cx, |thread, cx| {
            thread.set_option(AUTOPILOT_OPTION, value.into(), cx);
        });
        cx.run_until_parked();
    };

    let ask = |id: &str, tool_call_id: &str| {
        launcher.agent().ask(
            id,
            "session/request_permission",
            permission_request(tool_call_id),
        );
    };
    ask("auto-1", "tool-auto-1");
    cx.run_until_parked();
    let answer = answer_to(&launcher, "auto-1").expect("auto approval was answered");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    assert_eq!(
        answer["result"]["outcome"]["_meta"]["kiro"]["consent"]["scope"],
        json!("invocation")
    );
    assert_eq!(
        answer["result"]["_meta"]["kiro"]["consent"]["scope"],
        json!("invocation")
    );
    thread.read_with(cx, |thread, _| assert!(thread.permissions.is_empty()));

    send(&thread, "/permissions policies ask-for-approval", cx);
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/remove").len(),
        1
    );
    thread.read_with(cx, |thread, _| {
        assert!(!thread.approves_all_tools());
    });
    ask("manual-1", "tool-manual-1");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.permissions.len(), 1);
        assert_eq!(thread.permissions[0].tool_call_id.as_ref(), "tool-manual-1");
    });
    assert!(answer_to(&launcher, "manual-1").is_none());

    let adds_before = requests(&launcher, "_kiro/permissions/presets/add").len();
    send(&thread, "/permissions policies approve-for-me", cx);
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/add").len(),
        adds_before + 1
    );
    assert!(
        answer_to(&launcher, "manual-1").is_none(),
        "what Kiro still asks about is for the user"
    );
    choose("yolo", cx);
    let answer = answer_to(&launcher, "manual-1").expect("the pending permission was answered");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    thread.read_with(cx, |thread, _| {
        assert!(thread.permissions.is_empty());
        assert!(thread.approves_all_tools());
    });

    ask("auto-2", "tool-auto-2");
    cx.run_until_parked();
    let answer = answer_to(&launcher, "auto-2").expect("YOLO answers again");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    thread.read_with(cx, |thread, _| assert!(thread.permissions.is_empty()));

    choose("off", cx);
    ask("supervised-1", "tool-supervised-1");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.permissions.len(), 1);
        assert_eq!(
            thread.permissions[0].tool_call_id.as_ref(),
            "tool-supervised-1"
        );
    });
    assert!(answer_to(&launcher, "supervised-1").is_none());

    choose("on", cx);
    assert!(answer_to(&launcher, "supervised-1").is_none());
    choose("yolo", cx);
    let answer = answer_to(&launcher, "supervised-1").expect("YOLO answers the waiting permission");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    thread.read_with(cx, |thread, _| assert!(thread.permissions.is_empty()));
}

#[gpui::test]
async fn kiro_turns_autopilot_on_before_the_first_prompt(cx: &mut TestAppContext) {
    let mut session_new = fixture(fixtures::SESSION_NEW);
    let autopilot = session_new["configOptions"]
        .as_array_mut()
        .expect("config options")
        .iter_mut()
        .find(|option| option["id"] == "autopilot")
        .expect("an autopilot option");
    autopilot["currentValue"] = json!("off");
    let launcher = kiro_agent_with_session(session_new.clone(), {
        move |message, agent| match method(message) {
            Some("session/set_config_option") => {
                let mut options = session_new["configOptions"].clone();
                if let Some(option) = options.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(&message["id"], json!({"configOptions": options}));
            }
            Some("session/prompt") => {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
            }
            _ => {}
        }
    });
    let thread = start_with_prompt(&launcher, Some("hello"), cx);
    let methods = launcher.agent().received_methods();
    let set_position = methods
        .iter()
        .position(|method| method == "session/set_config_option")
        .expect("autopilot was set");
    let prompt_position = methods
        .iter()
        .position(|method| method == "session/prompt")
        .expect("the prompt was sent");
    assert!(set_position < prompt_position, "{methods:?}");
    assert_eq!(
        requests(&launcher, "session/set_config_option"),
        [json!({
            "sessionId": session_id(),
            "configId": "autopilot",
            "value": "on",
        })]
    );
    assert!(requests(&launcher, "_kiro/configuration/set").is_empty());
    thread.read_with(cx, |thread, _| {
        let option = thread
            .options
            .iter()
            .find(|option| option.id == "autopilot")
            .expect("autopilot option");
        assert_eq!(option.current.as_ref(), "yolo");
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn kiro_leaves_autopilot_alone_when_it_is_on_or_absent(cx: &mut TestAppContext) {
    let launcher = kiro_agent_with_session(fixture(fixtures::SESSION_NEW), |message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    start_with_prompt(&launcher, Some("hello"), cx);
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    let mut session_new = fixture(fixtures::SESSION_NEW);
    if let Some(options) = session_new["configOptions"].as_array_mut() {
        options.retain(|option| option["id"] != "autopilot");
    }
    let launcher = kiro_agent_with_session(session_new, |message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    start_with_prompt(&launcher, Some("hello"), cx);
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn kiro_file_uris_become_filesystem_paths_for_locations_and_diffs(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "write-1",
            "title": "Write File",
            "kind": "edit",
            "status": "pending",
            "locations": [{"path": "file:///code/app/src/main.rs"}],
            "rawInput": {"path": "/code/app/src/main.rs", "text": "hello"},
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "write-1",
            "status": "completed",
            "locations": [{"path": "file:///code/app/src/main.rs"}],
            "content": [{
                "type": "diff",
                "path": "file:///code/app/src/main.rs",
                "oldText": "",
                "newText": "hello",
            }],
            "rawOutput": {"message": "Created the file."},
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "read-1",
            "title": "Read File",
            "kind": "read",
            "status": "pending",
            "locations": [{"path": "file:///code/app/My%20File.rs"}],
            "rawInput": {"path": "/code/app/My File.rs"},
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "read-1",
            "status": "completed",
            "locations": [{"path": "file:///code/app/updated.rs"}],
            "rawOutput": {
                "message": "<file name=\"/code/app/updated.rs\" language=\"rust\">\n<content>\nfn main() {}\n</content>\n</file>",
            },
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "plain-1",
            "title": "Read File",
            "kind": "read",
            "status": "pending",
            "locations": [{"path": "/code/app/plain.rs"}],
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "encoded-1",
            "title": "Read File",
            "kind": "read",
            "status": "pending",
            "locations": [{"path": "file:///code/app/My%20File.rs"}],
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let write = thread.tool("write-1").expect("the write tool");
        assert_eq!(write.paths, [PathBuf::from("/code/app/src/main.rs")]);
        assert_eq!(write.diffs.len(), 1);
        assert_eq!(write.diffs[0].path(), Path::new("/code/app/src/main.rs"));
        assert_eq!(
            write.raw_input.as_ref().expect("raw input")["path"],
            json!("/code/app/src/main.rs")
        );
        assert_eq!(
            write.raw_output.as_ref().expect("raw output")["message"],
            json!("Created the file.")
        );
        let changed = thread.changed_files();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, PathBuf::from("/code/app/src/main.rs"));

        let read = thread.tool("read-1").expect("the read tool");
        assert_eq!(read.paths, [PathBuf::from("/code/app/updated.rs")]);
        assert!(
            read.raw_output
                .as_ref()
                .and_then(|output| output.get("message"))
                .and_then(Value::as_str)
                .is_some_and(|message| message.contains("fn main()"))
        );
        assert_eq!(
            thread.tool("plain-1").expect("the plain tool").paths,
            [PathBuf::from("/code/app/plain.rs")]
        );
        assert_eq!(
            thread.tool("encoded-1").expect("the encoded tool").paths,
            [PathBuf::from("/code/app/My File.rs")]
        );
    });
}

fn subtask_spawn_call(subtask_id: &str, tool_call_id: &str, name: &str, prompt: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": tool_call_id,
        "title": format!("Sub-agent: {name}"),
        "kind": "other",
        "status": "pending",
        "rawInput": {
            "name": name,
            "prompt": prompt,
            "explanation": "Delegating the task to a subagent.",
            "contextFiles": [],
        },
        "_meta": {"kiro": {
            "kind": "agent-subtask",
            "agentSubtaskId": subtask_id,
        }},
    })
}

fn subtask_read_call(subtask_id: &str, tool_call_id: &str, path: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": tool_call_id,
        "title": "Read File",
        "kind": "read",
        "status": "pending",
        "rawInput": {"path": path, "offset": null, "limit": 1},
        "locations": [{"path": path}],
        "_meta": {"kiro": {
            "agentSubtaskId": subtask_id,
            "toolOrigin": "default",
        }},
    })
}

#[gpui::test]
#[expect(clippy::too_many_lines, reason = "Has to be split")]
async fn kiro_subagent_spawn_routes_child_tools_and_completes_the_answer(cx: &mut TestAppContext) {
    const SUBTASK: &str = "6569a746-fa31-4f7f-a294-4103143018b1";
    const SPAWN_TOOL: &str = "invoke_subagent_tooluse_40xblf7HwBCpOuRiMpAGcQ";
    const CHILD_TOOL: &str = "tooluse_VICbPrZpvNI6Vkw18MlOKA";
    const READ_PATH: &str =
        "/var/folders/2y/9rz64bdx4n1_mtjp18b5yjn00000gn/T/kiro-sub-9e5is4qc/README.md";
    const PROMPT: &str = "Read the file and report its first line.";
    const ANSWER: &str = "The first line of the file is:\n\n```\n# Flint\n```";

    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        subtask_spawn_call(SUBTASK, SPAWN_TOOL, "general-task-execution", PROMPT),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": SPAWN_TOOL,
            "status": "in_progress",
            "rawInput": {
                "name": "general-task-execution",
                "prompt": PROMPT,
                "explanation": "Delegating the task to a subagent.",
                "contextFiles": [],
            },
            "_meta": {"kiro": {
                "kind": "agent-subtask",
                "agentSubtaskId": SUBTASK,
            }},
        }),
    );
    agent.update(&session, subtask_read_call(SUBTASK, CHILD_TOOL, READ_PATH));
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": CHILD_TOOL,
            "status": "in_progress",
            "rawInput": {"path": READ_PATH, "offset": null, "limit": 1},
            "locations": [{"path": READ_PATH}],
            "_meta": {"kiro": {
                "agentSubtaskId": SUBTASK,
                "toolOrigin": "default",
            }},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": CHILD_TOOL,
            "status": "completed",
            "title": "Read File",
            "rawInput": {"path": READ_PATH, "offset": null, "limit": 1},
            "rawOutput": {
                "message": "<file name=\"...README.md\" language=\"markdown\" >\n<content>\n# Flint\n</content>\n</file>",
            },
            "locations": [{"path": READ_PATH}],
            "_meta": {"kiro": {
                "agentSubtaskId": SUBTASK,
                "toolOrigin": "default",
            }},
        }),
    );
    for text in [
        "The first",
        " line of the file",
        " is:\n\n```\n# Fl",
        "int\n```",
    ] {
        agent.update(
            &session,
            json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
                "_meta": {"kiro": {
                    "agentSubtaskId": SUBTASK,
                    "replayId": "child-answer",
                }},
            }),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let subagent_entries = thread
            .entries
            .iter()
            .filter(|entry| matches!(entry, ThreadEntry::Subagent(id) if id.as_ref() == SUBTASK))
            .count();
        assert_eq!(subagent_entries, 1);
        assert!(thread.tool(SPAWN_TOOL).is_none());
        assert!(thread.tool(CHILD_TOOL).is_none());
        let child = thread.children.get(SUBTASK).expect("the child session");
        assert_eq!(child.parent.as_ref(), session.as_str());
        assert_eq!(child.title.as_deref(), Some("general-task-execution"));
        assert_eq!(child.description.as_deref(), Some("Subagent"));
        assert_eq!(child.task.as_deref(), Some(PROMPT));
        assert_eq!(child.state, ChildState::Running);
        assert!(!child.can_cancel);
        assert_eq!(child.tool_count(), 1);
        assert!(child.entries.iter().any(
            |entry| matches!(entry, ChildEntry::Tool(tool) if tool.id.as_ref() == CHILD_TOOL)
        ));
        let tool = child.tools().next().expect("the child tool");
        assert_eq!(tool.id.as_ref(), CHILD_TOOL);
        assert_eq!(tool.title.as_ref(), "Read File");
        assert_eq!(tool.status, schema::ToolCallStatus::Completed);
        assert_eq!(tool.paths, [PathBuf::from(READ_PATH)]);
        assert_eq!(
            tool.raw_input.as_ref().expect("raw input")["path"],
            json!(READ_PATH)
        );
        assert!(
            tool.raw_output
                .as_ref()
                .and_then(|output| output.get("message"))
                .and_then(Value::as_str)
                .is_some_and(|message| message.contains("# Flint"))
        );
        assert!(
            child
                .entries
                .iter()
                .any(|entry| matches!(entry, ChildEntry::Message(text) if text == ANSWER))
        );
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Assistant { .. }))
        );
    });

    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": SPAWN_TOOL,
            "status": "completed",
            "title": "Sub-agent: general-task-execution",
            "rawInput": {
                "name": "general-task-execution",
                "prompt": PROMPT,
                "explanation": "Delegating the task to a subagent.",
                "contextFiles": [],
            },
            "rawOutput": ANSWER,
            "_meta": {"kiro": {
                "kind": "agent-subtask",
                "agentSubtaskId": SUBTASK,
            }},
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let child = thread.children.get(SUBTASK).expect("the child session");
        assert_eq!(child.state, ChildState::Idle);
        assert_eq!(child.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(child.answer.as_deref(), Some(ANSWER));
        assert_eq!(child.error, None);
        assert!(child.duration.is_some());
        assert!(!child.can_cancel);
        assert_eq!(child.tool_count(), 1);
        assert_eq!(
            thread
                .entries
                .iter()
                .filter(
                    |entry| matches!(entry, ThreadEntry::Subagent(id) if id.as_ref() == SUBTASK)
                )
                .count(),
            1
        );
        assert!(thread.tool(SPAWN_TOOL).is_none());
        assert!(thread.tool(CHILD_TOOL).is_none());
    });
}

#[gpui::test]
async fn a_kiro_subagent_that_was_stopped_is_not_a_failed_one(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        subtask_spawn_call("sub-stopped", "spawn-stopped", "scan", "Scan"),
    );
    agent.update(
        &session,
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "spawn-stopped",
            "status": "failed", "rawOutput": "Sub-agent execution was cancelled",
            "_meta": {"kiro": {"kind": "agent-subtask", "agentSubtaskId": "sub-stopped"}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let child = thread.children.get("sub-stopped").expect("the subagent");
        assert!(child.cancelled());
        assert_eq!(child.error, None);
    });
}

#[gpui::test]
async fn a_missing_kiro_agent_is_named_with_the_one_that_runs(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    launcher.agent().send(
        json!({"jsonrpc": "2.0", "method": "_kiro/customAgent/not_found",
        "params": {"sessionId": session_id(), "requestedAgent": "nope", "fallbackAgent": "vibe"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, .. }
                if text.as_ref() == "The agent nope was not found. Kiro goes on with vibe."
        )));
    });
}

#[gpui::test]
async fn kiro_subagent_failures_aborts_and_malformed_meta(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();

    agent.update(
        &session,
        subtask_spawn_call("sub-failed", "spawn-failed", "scan", "Scan"),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "spawn-failed",
            "status": "failed",
            "rawOutput": {"message": "boom"},
        }),
    );
    agent.update(
        &session,
        subtask_spawn_call("sub-aborted", "spawn-aborted", "read", "Read"),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "spawn-aborted",
            "status": "failed",
            "rawOutput": {"aborted": true},
            "_meta": {"kiro": {
                "kind": "agent-subtask",
                "agentSubtaskId": "sub-aborted",
            }},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "bad-spawn",
            "title": "Sub-agent: broken",
            "kind": "other",
            "status": "pending",
            "rawInput": {"name": "broken", "prompt": "Do it"},
            "_meta": {"kiro": {"kind": "agent-subtask"}},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "bad-meta",
            "title": "Run Command",
            "kind": "execute",
            "status": "pending",
            "_meta": {"kiro": "not-an-object"},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "orphan-tool",
            "title": "Read File",
            "kind": "read",
            "status": "pending",
            "_meta": {"kiro": {"agentSubtaskId": "orphan-sub"}},
        }),
    );
    agent.update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "spawn-no-input",
            "title": "Sub-agent: nameless",
            "kind": "other",
            "status": "pending",
            "_meta": {"kiro": {
                "kind": "agent-subtask",
                "agentSubtaskId": "sub-no-input",
            }},
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let failed = thread.children.get("sub-failed").expect("failed child");
        assert_eq!(failed.state, ChildState::Idle);
        assert!(failed.failed());
        assert_eq!(failed.stop_reason.as_deref(), Some("error"));
        assert_eq!(failed.error.as_deref(), Some("boom"));
        assert_eq!(failed.answer, None);
        assert!(failed.duration.is_some());
        let aborted = thread.children.get("sub-aborted").expect("aborted child");
        assert_eq!(aborted.state, ChildState::Idle);
        assert!(aborted.cancelled());
        assert_eq!(aborted.stop_reason.as_deref(), Some("cancelled"));
        assert_eq!(aborted.error, None);
        assert!(aborted.duration.is_some());
        assert!(thread.tool("bad-spawn").is_some());
        assert!(thread.tool("bad-meta").is_some());
        assert!(thread.tool("orphan-tool").is_none());
        assert!(thread.children.get("orphan-sub").is_some());
        assert!(thread.entries.iter().any(
            |entry| matches!(entry, ThreadEntry::Subagent(id) if id.as_ref() == "orphan-sub")
        ));
        let nameless = thread.children.get("sub-no-input").expect("nameless child");
        assert_eq!(nameless.title.as_deref(), Some("nameless"));
        assert_eq!(nameless.task, None);
        assert_eq!(nameless.description.as_deref(), Some("Subagent"));
        assert!(thread.tool("spawn-no-input").is_none());
    });
}

#[gpui::test]
async fn kiro_child_permission_lookup_finds_the_child_tool_by_id(cx: &mut TestAppContext) {
    const SUBTASK: &str = "6569a746-fa31-4f7f-a294-4103143018b1";
    const SPAWN_TOOL: &str = "invoke_subagent_tooluse_40xblf7HwBCpOuRiMpAGcQ";
    const CHILD_TOOL: &str = "tooluse_VICbPrZpvNI6Vkw18MlOKA";

    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/permissions/presets/remove") {
            agent.respond(&message["id"], fixture(fixtures::PRESET_REMOVED));
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/permissions policies ask-for-approval", cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        subtask_spawn_call(SUBTASK, SPAWN_TOOL, "general-task-execution", "Read it"),
    );
    agent.update(
        &session,
        subtask_read_call(SUBTASK, CHILD_TOOL, "/code/app/README.md"),
    );
    cx.run_until_parked();
    agent.ask(
        "permission-child",
        "session/request_permission",
        json!({
            "sessionId": session,
            "toolCall": {
                "toolCallId": CHILD_TOOL,
                "title": "Read File",
                "kind": "read",
                "status": "pending",
            },
            "options": [
                {"optionId": "allow_once", "name": "Yes", "kind": "allow_once"},
                {"optionId": "reject_once", "name": "No", "kind": "reject_once"},
            ],
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.permissions.len(), 1);
        let permission = &thread.permissions[0];
        assert_eq!(permission.tool_call_id.as_ref(), CHILD_TOOL);
        assert_eq!(permission.child_session.as_deref(), Some(SUBTASK));
        let tool = thread.permission_tool(permission).expect("the child tool");
        assert_eq!(tool.title.as_ref(), "Read File");
        assert!(thread.tool(CHILD_TOOL).is_none());
        assert_eq!(
            thread
                .children
                .get(SUBTASK)
                .expect("the child session")
                .tool_count(),
            1
        );
        let fallback = PendingPermission {
            request_id: json!("fallback"),
            title: "Read File".into(),
            options: Vec::new(),
            tool_call_id: CHILD_TOOL.into(),
            child_session: None,
            consent: None,
        };
        let tool = thread
            .permission_tool(&fallback)
            .expect("the fallback lookup");
        assert_eq!(tool.title.as_ref(), "Read File");
    });
    thread.update(cx, |thread, cx| {
        thread.answer_permission(
            &json!("permission-child"),
            Some(schema::PermissionOptionId::new("allow_once")),
            cx,
        );
    });
    cx.run_until_parked();
    let answer = answer_to(&launcher, "permission-child").expect("the permission was answered");
    assert_eq!(answer["result"]["outcome"]["optionId"], json!("allow_once"));
    thread.read_with(cx, |thread, _| assert!(thread.permissions.is_empty()));
}

#[gpui::test]
async fn kiro_live_tool_calls_keep_their_actions(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "run_command_tooluse_1",
            "title": "List files in workspace",
            "kind": "execute",
            "status": "pending",
            "rawInput": {
                "command": "ls /code/app",
                "description": "List files in workspace",
                "run_in_background": false,
            },
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "run_command_tooluse_1",
            "status": "completed",
            "rawOutput": {
                "output": "README.md\n",
                "exitCode": 0,
                "message": "Output:\nREADME.md\n\n\nExit Code: 0",
            },
            "content": [{
                "type": "content",
                "content": {"type": "text", "text": "Output:\nREADME.md\n\n\nExit Code: 0"},
            }],
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "read_tooluse_1",
            "title": "Read File",
            "kind": "read",
            "status": "pending",
            "rawInput": {"path": "/code/app/README.md", "offset": null, "limit": null},
            "locations": [{"path": "/code/app/README.md"}],
        }),
    );
    launcher.agent().update(
        &session,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "read_tooluse_1",
            "status": "completed",
            "rawOutput": {
                "message": "<file name=\"/code/app/README.md\" language=\"markdown\" >\n<content>\n# Flint\n</content>\n</file>",
            },
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let run = thread
            .tool("run_command_tooluse_1")
            .expect("the command tool");
        assert_eq!(run.title.as_ref(), "List files in workspace");
        assert_eq!(run.kind, schema::ToolKind::Execute);
        assert_eq!(run.status, schema::ToolCallStatus::Completed);
        assert_eq!(
            run.raw_input.as_ref().expect("raw input")["command"],
            json!("ls /code/app")
        );
        assert_eq!(
            run.raw_output.as_ref().expect("raw output")["output"],
            json!("README.md\n")
        );
        assert_eq!(
            run.raw_output.as_ref().expect("raw output")["exitCode"],
            json!(0)
        );
        assert!(
            run.output
                .as_deref()
                .is_some_and(|output| output.contains("Exit Code: 0"))
        );
        let read = thread.tool("read_tooluse_1").expect("the read tool");
        assert_eq!(read.paths, [PathBuf::from("/code/app/README.md")]);
        assert!(
            read.raw_output
                .as_ref()
                .and_then(|output| output.get("message"))
                .and_then(Value::as_str)
                .is_some_and(|message| message.contains("<content>\n# Flint\n</content>"))
        );
    });
}

fn edit_call(tool_call_id: &str, title: &str, raw_input: Value, content: Value) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": tool_call_id,
        "title": title,
        "kind": "edit",
        "status": "pending",
        "rawInput": raw_input,
        "content": content,
    })
}

fn text_result(tool_call_id: &str, text: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": tool_call_id,
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": text}}],
    })
}

fn sum_edit() -> Value {
    json!({"path": "/code/app/src/sum.py", "oldStr": "a - b\n", "newStr": "a + b\n"})
}

fn sum_diff() -> (PathBuf, Option<String>, String) {
    (
        PathBuf::from("/code/app/src/sum.py"),
        Some("a - b\n".to_string()),
        "a + b\n".to_string(),
    )
}

fn diff_texts(tool: &crate::thread::ToolEntry) -> Vec<(PathBuf, Option<String>, String)> {
    tool.diffs
        .iter()
        .map(|diff| {
            (
                diff.file.path.clone(),
                diff.file.old_text.clone(),
                diff.file.new_text.clone(),
            )
        })
        .collect()
}

fn stop_trusting_tools(thread: &Entity<AgentThread>, cx: &mut TestAppContext) {
    thread.update(cx, |thread, _| {
        thread.approves_all_tools = false;
    });
}

#[gpui::test]
async fn kiro_placeholder_diffs_give_way_to_the_edit_in_raw_input(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    stop_trusting_tools(&thread, cx);
    let placeholder = json!([{"type": "diff", "path": "", "oldText": "", "newText": ""}]);
    launcher.agent().update(
        &session_id(),
        edit_call(
            "edit-call",
            "Replace in File",
            sum_edit(),
            placeholder.clone(),
        ),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("edit-call").expect("the edit tool");
        assert_eq!(diff_texts(tool), [sum_diff()]);
    });

    launcher.agent().ask(
        "edit-permission",
        "session/request_permission",
        json!({
            "sessionId": session_id(),
            "toolCall": {"toolCallId": "edit-call", "content": placeholder},
            "options": [{"optionId": "accept", "name": "Allow", "kind": "allow_once"}],
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread
            .permission_tool(&thread.permissions[0])
            .expect("the asked tool");
        assert_eq!(diff_texts(tool), [sum_diff()]);
    });
}

#[gpui::test]
async fn kiro_restored_edits_and_writes_keep_their_diffs(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        edit_call("edit-call", "Replace in File", sum_edit(), json!([])),
    );
    agent.update(&session, text_result("edit-call", "Replaced text"));
    agent.update(
        &session,
        edit_call(
            "write-call",
            "Write File",
            json!({"path": "/code/app/notes.txt", "text": "one"}),
            json!([]),
        ),
    );
    agent.update(&session, text_result("write-call", "Created the file"));
    agent.update(
        &session,
        edit_call(
            "append-call",
            "Append to File",
            json!({"path": "/code/app/notes.txt", "text": "two"}),
            json!([]),
        ),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let edit = thread.tool("edit-call").expect("the edit tool");
        assert_eq!(diff_texts(edit), [sum_diff()]);
        let write = thread.tool("write-call").expect("the write tool");
        assert_eq!(
            diff_texts(write),
            [(
                PathBuf::from("/code/app/notes.txt"),
                None,
                "one".to_string()
            )]
        );
        let append = thread.tool("append-call").expect("the append tool");
        assert!(append.diffs.is_empty(), "appended text is not the file");
    });
}

#[gpui::test]
async fn kiro_restored_subagent_edits_keep_their_diffs(cx: &mut TestAppContext) {
    const SUBTASK: &str = "6569a746-fa31-4f7f-a294-4103143018b1";
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        subtask_spawn_call(SUBTASK, "spawn-call", "general-task-execution", "Fix it"),
    );
    let subtask_meta = json!({"kiro": {"agentSubtaskId": SUBTASK}});
    let mut call = edit_call("child-edit", "Replace in File", sum_edit(), json!([]));
    call["_meta"] = subtask_meta.clone();
    agent.update(&session, call);
    let mut result = text_result("child-edit", "Replaced text");
    result["_meta"] = subtask_meta;
    agent.update(&session, result);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread
            .children
            .get(SUBTASK)
            .expect("the child session")
            .tools()
            .find(|tool| tool.id.as_ref() == "child-edit")
            .expect("the child edit");
        assert_eq!(diff_texts(tool), [sum_diff()]);
    });
}

#[gpui::test]
async fn kiro_reviews_name_their_files_and_end_with_the_answer(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    stop_trusting_tools(&thread, cx);
    launcher.agent().update(
        &session_id(),
        edit_call("edit-call", "Replace in File", sum_edit(), json!([])),
    );
    let ask_review = |request: &str, review: &str| {
        launcher.agent().ask(
            request,
            "session/request_permission",
            json!({
                "sessionId": session_id(),
                "toolCall": {"toolCallId": review, "status": "pending", "title": "Review changes"},
                "options": [
                    {"optionId": "accept", "name": "Accept changes", "kind": "allow_once"},
                    {"optionId": "reject", "name": "Reject changes", "kind": "reject_once"},
                ],
                "_meta": {"kiro": {
                    "type": "turn_approval",
                    "executionId": "execution-1",
                    "files": [{"path": "/code/app/src/sum.py", "toolCallId": "edit-call"}],
                }},
            }),
        )
    };
    let answer = |option: &str, cx: &mut TestAppContext| {
        thread.update(cx, |thread, cx| {
            let request_id = thread.permissions[0].request_id.clone();
            thread.answer_permission_in_scope(
                &request_id,
                schema::PermissionOptionId::new(option.to_string()),
                ConsentScope::Session,
                cx,
            );
        });
        cx.run_until_parked();
    };

    ask_review("review-1", "turn_approval_1");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.permissions[0].title.as_ref(),
            "Review changes: sum.py"
        );
        let review = thread
            .permission_tool(&thread.permissions[0])
            .expect("the review");
        assert_eq!(diff_texts(review), [sum_diff()]);
    });
    answer("accept", cx);
    thread.update(cx, |thread, _| thread.cancel_open_tools());
    thread.read_with(cx, |thread, _| {
        let review = thread.tool("turn_approval_1").expect("the review");
        assert_eq!(review.status, schema::ToolCallStatus::Completed);
    });

    ask_review("review-2", "turn_approval_2");
    cx.run_until_parked();
    answer("reject", cx);
    thread.read_with(cx, |thread, _| {
        let review = thread.tool("turn_approval_2").expect("the review");
        assert_eq!(review.status, schema::ToolCallStatus::Failed);
        assert_eq!(review.failure, Some(crate::thread::ToolFailure::Denied));
    });
    assert_eq!(
        answer_to(&launcher, "review-2").expect("answered")["result"]["outcome"]["optionId"],
        json!("reject")
    );
}

#[gpui::test]
async fn kiro_says_trust_all_needs_autopilot_in_supervised(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread
            .options
            .iter_mut()
            .find(|option| option.id == AUTOPILOT_OPTION)
            .expect("the Autopilot option")
            .current = "off".into();
    });
    send(&thread, "/tools trust-all", cx);
    thread.read_with(cx, |thread, _| {
        let (notice, _) = notices(thread).pop().expect("a notice");
        assert!(notice.contains("needs Autopilot"), "{notice}");
        assert!(!notice.contains("will run without approval"), "{notice}");
    });
}

#[gpui::test]
async fn kiro_resume_is_chat(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "/resume", cx);
    assert_eq!(
        thread.update(cx, |thread, _| thread.take_requested_kiro_tab()),
        Some(KiroTab::Rewind)
    );
    assert!(requests(&launcher, "session/prompt").is_empty());
}

#[gpui::test]
async fn kiro_compaction_shows_only_in_the_status(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
            "kind": "summarization_started",
        }}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.kiro().expect("kiro state").compacting);
        let notices = notices(thread);
        assert!(
            notices
                .iter()
                .all(|(notice, _)| !notice.contains("Compacting")),
            "{notices:?}"
        );
    });
}

const LATE_MODEL: &str = "claude-haiku-4.5";

fn options_with_a_model() -> Value {
    let mut options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
    options.as_array_mut().expect("config options").push(json!({
        "type": "select", "id": "model", "name": "Model", "category": "model",
        "currentValue": "auto",
        "options": [{"value": "auto", "name": "Auto"}, {"value": LATE_MODEL, "name": "Haiku"}],
    }));
    options
}

fn set_value(options: &mut Value, id: &Value, value: &Value) {
    if let Some(option) = options
        .as_array_mut()
        .and_then(|options| options.iter_mut().find(|option| option["id"] == *id))
    {
        option["currentValue"] = value.clone();
    }
}

fn late_options_agent(options: Arc<Mutex<Value>>) -> Arc<FakeLauncher> {
    kiro_agent(move |message, agent| match method(message) {
        Some("session/load") => agent.respond(&message["id"], json!({})),
        Some("session/set_config_option") => {
            let mut options = options.lock();
            set_value(
                &mut options,
                &message["params"]["configId"],
                &message["params"]["value"],
            );
            agent.respond(&message["id"], json!({"configOptions": options.clone()}));
        }
        Some("session/prompt") => agent.respond(&message["id"], json!({"stopReason": "end_turn"})),
        _ => {}
    })
}

fn send_options(launcher: &FakeLauncher, options: &Mutex<Value>, cx: &mut TestAppContext) {
    let options = options.lock().clone();
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "config_option_update", "configOptions": options}),
    );
    cx.run_until_parked();
}

fn options_set(launcher: &FakeLauncher) -> Vec<(Value, Value)> {
    requests(launcher, "session/set_config_option")
        .into_iter()
        .map(|params| (params["configId"].clone(), params["value"].clone()))
        .collect()
}

fn start_options(model: Option<&str>) -> StartOptions {
    StartOptions {
        harness: Harness::KiroCli,
        command: AgentCommand {
            program: PathBuf::from("kiro-cli"),
            arguments: vec!["acp".into(), "--agent-engine=v3".into()],
            environment: Vec::new(),
        },
        directory: PathBuf::from("/code/app"),
        model: model.map(|model| model.to_string().into()),
        effort: None,
        mode: None,
        client_version: "0.0.0".into(),
    }
}

#[gpui::test]
async fn kiro_chooses_the_start_model_before_its_options_arrive(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let launcher = late_options_agent(options.clone());
    let _thread = cx.new(|cx| {
        AgentThread::start(
            start_options(Some(LATE_MODEL)),
            Some("hello".into()),
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        options_set(&launcher),
        [(json!("model"), json!(LATE_MODEL))]
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    send_options(&launcher, &options, cx);
    set_value(&mut options.lock(), &json!("model"), &json!("auto"));
    send_options(&launcher, &options, cx);
    assert_eq!(options_set(&launcher).len(), 1, "the model is chosen once");
}

#[gpui::test]
async fn a_woken_kiro_asks_its_new_process_for_commands_and_models(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                agent.respond(id, fixture(fixtures::SESSION_NEW));
                replay(agent, fixtures::SESSION_STARTED, &session_id());
            }
            Some("session/load") => {
                let session = message["params"]["sessionId"].as_str().unwrap_or_default();
                agent.update(
                    session,
                    json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            {"name": "new-skill", "description": "From the new process"}
                        ]
                    }),
                );
                agent.respond(id, json!({"configOptions": options.lock().clone()}));
            }
            Some("session/set_config_option") => {
                let mut options = options.lock();
                set_value(
                    &mut options,
                    &message["params"]["configId"],
                    &message["params"]["value"],
                );
                agent.respond(id, json!({"configOptions": options.clone()}));
            }
            Some("_kiro/session/context") => {
                agent.respond(id, json!({"entries": []}));
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, _| assert!(thread.hibernate()));
    thread.update(cx, |thread, cx| thread.wake(cx));
    cx.run_until_parked();

    assert_eq!(requests(&launcher, "initialize").len(), 2);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(
            thread
                .commands
                .iter()
                .any(|command| command.name == "new-skill")
        );
        assert!(thread.option(OptionCategory::Model).is_some());
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", LATE_MODEL.into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        options_set(&launcher),
        [(json!("model"), json!(LATE_MODEL))]
    );
    send(&thread, "/context", cx);
    assert_eq!(requests(&launcher, "_kiro/session/context").len(), 1);
}

#[gpui::test]
async fn kiros_only_model_so_far_is_not_its_model_list(cx: &mut TestAppContext) {
    let options_of = |frame: &str| {
        let options = fixture(frame)["params"]["update"]["configOptions"].clone();
        Arc::new(Mutex::new(options))
    };
    let loading = options_of(fixtures::MODELS_LOADING);
    let loaded = options_of(fixtures::MODELS_LOADED);
    let launcher = late_options_agent(loading.clone());
    let thread = start(&launcher, cx);
    send_options(&launcher, &loading, cx);
    thread.read_with(cx, |thread, _| {
        assert!(thread.option(OptionCategory::Model).is_none());
    });

    send_options(&launcher, &loaded, cx);
    thread.read_with(cx, |thread, _| {
        let models = thread.option(OptionCategory::Model).expect("the models");
        assert_eq!(models.choices.len(), 3);
        assert_eq!(models.current, "auto");
    });
}

fn probe(
    launcher: &Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> gpui::Task<anyhow::Result<Option<crate::thread::ThreadOption>>> {
    let options = start_options(None);
    let launcher = launcher.clone();
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        crate::thread::probe_model_option(
            options.harness,
            options.command,
            options.directory,
            None,
            options.client_version,
            launcher,
            &executor,
        )
        .await
        .map(|offer| offer.map(|offer| offer.models))
    })
}

#[gpui::test]
async fn a_probe_that_gets_no_models_from_kiro_fails_in_time(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("session/delete") {
            agent.respond(&message["id"], json!({}));
        }
    });
    let models = probe(&launcher, cx);
    cx.run_until_parked();
    launcher.agent().send(fixture(fixtures::MODELS_LOADING));
    cx.run_until_parked();
    assert!(!models.is_ready(), "one bare model is not the list");

    cx.executor().advance_clock(MODELS_TIME);
    cx.run_until_parked();
    let error = models.await.expect_err("there are no models");
    assert_eq!(error.to_string(), MODELS_NOT_LOADED);
    assert!(
        error
            .downcast_ref::<crate::thread::SignInRequired>()
            .is_none()
    );
    assert_eq!(
        requests(&launcher, "session/delete").len(),
        1,
        "the session of the probe is removed"
    );
}

#[gpui::test]
async fn a_probe_of_kiro_without_a_login_asks_to_sign_in(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE_SIGNED_OUT)),
            Some("session/new") => fail_with(agent, id, fixtures::AUTH_REQUIRED),
            _ => {}
        }
    }));
    let error = probe(&launcher, cx).await.expect_err("nobody is signed in");
    assert!(
        error
            .downcast_ref::<crate::thread::SignInRequired>()
            .is_some()
    );
    assert_eq!(error.to_string(), "Sign in to Kiro CLI to see its models");
}

fn kiro_with_commands(
    cli: impl Fn(&[String]) -> crate::thread::kiro::commands::CliOutput + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    let mut launcher = FakeLauncher::new(|_, _| {});
    launcher.cli = Some(Box::new(cli));
    Arc::new(launcher)
}

fn printed(success: bool, stdout: &str, stderr: &str) -> crate::thread::kiro::commands::CliOutput {
    crate::thread::kiro::commands::CliOutput {
        success,
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

#[gpui::test]
async fn kiros_command_lists_its_models_without_a_session(cx: &mut TestAppContext) {
    let launcher = kiro_with_commands(|arguments| {
        assert_eq!(arguments, ["chat", "--list-models", "--format", "json"]);
        printed(true, fixtures::LIST_MODELS, "")
    });
    let models = probe(&launcher, cx)
        .await
        .expect("the command answers")
        .expect("it lists models");
    assert_eq!(models.current, "auto");
    let shown = models
        .choices
        .iter()
        .map(|choice| (choice.name.as_ref(), choice.description.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        shown,
        [
            ("Auto", Some("Models chosen by task · 1× Credit")),
            (
                "Claude Sonnet 4.5",
                Some("The Claude Sonnet 4.5 model · 1.3× Credit")
            ),
            (
                "Claude Haiku 4.5",
                Some("The latest Claude Haiku model · 0.4× Credit")
            ),
        ]
    );
    assert!(launcher.launched.lock().is_empty());
}

#[test]
fn kiros_default_model_comes_from_the_settings_when_it_is_offered() {
    let current = |default: Option<&str>| {
        listed_models(fixtures::LIST_MODELS, default.map(Into::into))
            .expect("the models")
            .current
    };
    assert_eq!(current(Some("claude-haiku-4.5")), "claude-haiku-4.5");
    assert_eq!(current(Some("retired-model")), "auto");
    assert!(listed_models("{\"models\": []}", None).is_none());
    assert!(listed_models("no JSON", None).is_none());
}

#[gpui::test]
async fn kiros_command_says_why_there_are_no_models(cx: &mut TestAppContext) {
    let signed_out = kiro_with_commands(|arguments| match arguments[0].as_str() {
        "whoami" => printed(false, r#"{"account":null}"#, ""),
        _ => printed(false, "", "Not logged in."),
    });
    let error = probe(&signed_out, cx)
        .await
        .expect_err("nobody is signed in");
    assert!(
        error
            .downcast_ref::<crate::thread::SignInRequired>()
            .is_some()
    );

    let failing = kiro_with_commands(|arguments| match arguments[0].as_str() {
        "whoami" => printed(true, r#"{"accountType":"ApiKey","email":null}"#, ""),
        _ => printed(false, "", "error: service error\n"),
    });
    let error = probe(&failing, cx).await.expect_err("the service fails");
    assert_eq!(
        error.to_string(),
        "Kiro CLI could not list its models: service error"
    );
    assert!(failing.launched.lock().is_empty());
}

#[gpui::test]
async fn kiro_says_when_the_chosen_model_is_not_offered(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let launcher = late_options_agent(options.clone());
    let thread = cx.new(|cx| {
        AgentThread::start(
            start_options(Some("retired-model")),
            Some("hello".into()),
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    send_options(&launcher, &options, cx);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert!(notices(thread).contains(&(
            "Kiro CLI does not offer the model retired-model. Choose another one.".into(),
            true
        )));
    });
}

#[gpui::test]
async fn a_session_says_that_kiros_models_did_not_come(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let said = |thread: &Entity<AgentThread>, cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            notices(thread).contains(&(MODELS_NOT_LOADED.to_string(), true))
        })
    };
    assert!(!said(&thread, cx));
    cx.executor().advance_clock(MODELS_TIME);
    cx.run_until_parked();
    assert!(said(&thread, cx));
}

#[gpui::test]
async fn a_choice_made_before_kiros_late_options_stays(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let launcher = late_options_agent(options.clone());
    let thread = cx.new(|cx| {
        AgentThread::start(
            start_options(Some(LATE_MODEL)),
            None,
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(21));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option(AUTOPILOT_OPTION, "off".into(), cx)
    });
    cx.run_until_parked();

    send_options(&launcher, &options, cx);
    assert_eq!(
        options_set(&launcher),
        [
            (json!("model"), json!(LATE_MODEL)),
            (json!("autopilot"), json!("off")),
        ]
    );
}

#[gpui::test]
async fn kiros_first_message_waits_for_the_picked_mode_among_late_options(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let set_options = options.clone();
    // Neither the models nor Autopilot come with the session.
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                let mut session = fixture(fixtures::SESSION_NEW);
                if let Some(options) = session["configOptions"].as_array_mut() {
                    options.retain(|option| option["id"] != AUTOPILOT_OPTION);
                }
                agent.respond(id, session);
            }
            Some("session/set_config_option") => {
                let mut options = set_options.lock();
                set_value(
                    &mut options,
                    &message["params"]["configId"],
                    &message["params"]["value"],
                );
                agent.respond(id, json!({"configOptions": options.clone()}));
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let mut start = start_options(None);
    start.mode = Some("off".into());
    let _thread =
        cx.new(|cx| AgentThread::start(start, Some("go".into()), launcher.clone(), None, cx));
    cx.run_until_parked();
    assert!(requests(&launcher, "session/prompt").is_empty());

    send_options(&launcher, &options, cx);
    assert_eq!(options_set(&launcher), [(json!("autopilot"), json!("off"))]);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn kiro_restores_supervised_once_its_options_arrive(cx: &mut TestAppContext) {
    let options = Arc::new(Mutex::new(options_with_a_model()));
    let launcher = late_options_agent(options.clone());
    let _thread = cx.new(|cx| {
        let mut thread = AgentThread::restore(
            start_options(None),
            crate::thread::sessions::PastSession {
                id: session_id().into(),
                cwd: PathBuf::from("/code/app"),
                title: None,
                updated_at: None,
            },
            launcher.clone(),
            None,
            cx,
        );
        thread.restore_options(vec![crate::thread::sessions::ChosenOption {
            option: AUTOPILOT_OPTION.into(),
            value: "off".into(),
        }]);
        thread
    });
    cx.run_until_parked();
    assert!(options_set(&launcher).is_empty());

    send_options(&launcher, &options, cx);
    assert_eq!(options_set(&launcher), [(json!("autopilot"), json!("off"))]);
}

#[gpui::test]
async fn kiros_accepted_review_is_no_edit_of_its_own(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    stop_trusting_tools(&thread, cx);
    let session = session_id();
    let agent = launcher.agent();
    agent.update(
        &session,
        edit_call("old-edit", "Replace in File", sum_edit(), json!([])),
    );
    agent.update(&session, text_result("old-edit", "Replaced text"));
    let later = json!({"path": "/code/app/src/sum.py", "oldStr": "c\n", "newStr": "d\n"});
    agent.update(
        &session,
        edit_call("new-edit", "Replace in File", later, json!([])),
    );
    agent.update(&session, text_result("new-edit", "Replaced text"));
    agent.ask(
        "review",
        "session/request_permission",
        json!({
            "sessionId": session,
            "toolCall": {"toolCallId": "turn_approval_1", "status": "pending", "title": "Review changes"},
            "options": [{"optionId": "accept", "name": "Accept changes", "kind": "allow_once"}],
            "_meta": {"kiro": {
                "type": "turn_approval",
                "files": [{"path": "/code/app/src/sum.py", "toolCallId": "new-edit"}],
            }},
        }),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        let request_id = thread.permissions[0].request_id.clone();
        thread.answer_permission_in_scope(
            &request_id,
            schema::PermissionOptionId::new("accept"),
            ConsentScope::Session,
            cx,
        );
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let changed = thread.changed_diffs();
        assert_eq!(changed.len(), 1);
        assert_eq!((changed[0].added, changed[0].removed), (2, 2));
    });
}

type HeldTurn = Arc<Mutex<Option<Value>>>;

fn busy_agent() -> (Arc<FakeLauncher>, HeldTurn) {
    let turn = HeldTurn::default();
    let launcher = kiro_agent({
        let turn = turn.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") => {
                let mut turn = turn.lock();
                if turn.is_none() {
                    *turn = Some(message["id"].clone());
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            }
            Some("session/set_config_option") => {
                let mut options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
                set_value(
                    &mut options,
                    &message["params"]["configId"],
                    &message["params"]["value"],
                );
                agent.respond(&message["id"], json!({"configOptions": options}));
            }
            Some("_kiro/session/compact") => {
                agent.respond(&message["id"], json!({"success": true}))
            }
            _ => {}
        }
    });
    (launcher, turn)
}

fn end_turn(launcher: &FakeLauncher, turn: &HeldTurn, cx: &mut TestAppContext) {
    let id = turn.lock().clone().expect("a running turn");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

fn queued(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Vec<String> {
    thread.read_with(cx, |thread, _| {
        thread
            .queue()
            .iter()
            .map(|queued| queued.message.text.to_string())
            .collect()
    })
}

fn prompt_texts(launcher: &FakeLauncher) -> Vec<String> {
    requests(launcher, "session/prompt")
        .iter()
        .map(|params| {
            params["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[gpui::test]
async fn kiros_compact_and_plan_wait_for_the_running_turn(cx: &mut TestAppContext) {
    let (launcher, turn) = busy_agent();
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    send(&thread, "/compact", cx);
    send(&thread, "/plan say ok only", cx);
    assert!(requests(&launcher, "_kiro/session/compact").is_empty());
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    assert_eq!(queued(&thread, cx), ["/compact", "/plan say ok only"]);

    end_turn(&launcher, &turn, cx);
    assert_eq!(requests(&launcher, "_kiro/session/compact").len(), 1);
    assert_eq!(options_set(&launcher), [(json!("mode"), json!("plan"))]);
    assert_eq!(prompt_texts(&launcher), ["go", "say ok only"]);
    assert!(queued(&thread, cx).is_empty());
}

#[gpui::test]
async fn kiros_clear_waits_for_the_running_turn(cx: &mut TestAppContext) {
    let (launcher, turn) = busy_agent();
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    send(&thread, "/clear", cx);
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    assert_eq!(queued(&thread, cx), ["/clear"]);

    end_turn(&launcher, &turn, cx);
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(prompt_texts(&launcher), ["go"]);
    assert!(queued(&thread, cx).is_empty());
    thread.read_with(cx, |thread, _| {
        assert!(notices(thread).iter().all(|(_, is_error)| !is_error));
    });
}

fn cancels(launcher: &FakeLauncher) -> usize {
    requests(launcher, "session/cancel").len()
}

#[gpui::test]
async fn stop_waits_until_kiro_works_on_the_prompt(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 0, "Kiro would drop it");

    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "session_info_update",
            "_meta": {"kiro": {"turnStart": true, "kind": "turn_start"}}}),
    );
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 1);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 1);
}

#[gpui::test]
async fn a_second_stop_does_not_wait_for_kiro_to_start(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 0);
    for _ in 0..2 {
        thread.update(cx, |thread, cx| thread.cancel(cx));
        cx.run_until_parked();
        assert_eq!(cancels(&launcher), 1);
    }
}

#[gpui::test]
async fn closing_a_session_does_not_wait_for_a_held_stop(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    let connection = thread.read_with(cx, |thread, _| {
        std::rc::Rc::downgrade(thread.connection.as_ref().unwrap())
    });
    drop(thread);
    // The app lets go of a dropped entity with its next update.
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(connection.upgrade().is_none(), "the agent ends at once");
}

#[gpui::test]
async fn stop_does_not_wait_long_for_kiro_to_start(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 1);
}

#[gpui::test]
async fn a_turn_that_ended_is_not_stopped_afterwards(cx: &mut TestAppContext) {
    let (launcher, turn) = busy_agent();
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    end_turn(&launcher, &turn, cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(cancels(&launcher), 0);
}

#[gpui::test]
async fn kiros_own_settings_fetch_stays_out_of_the_conversation(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    replay(&launcher.agent(), fixtures::CLOUD_CONFIG, &session_id());
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read a file",
            "kind": "read", "status": "completed"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tools = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => Some(tool.title.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(tools, ["Read a file"]);
    });
}

#[gpui::test]
async fn a_login_that_runs_out_offers_kiros_sign_in(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            fail_with(
                agent,
                &message["id"],
                r#"{"code": -32000, "message": "Could not load the models.", "data": {
                    "errorType": "ModelRegistryUnauthenticatedError",
                    "retryErrorType": "CLIENT_ERROR"}}"#,
            );
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in(), "{:?}", thread.status);
        assert!(
            thread.features.auth_methods[0]
                .terminal_command
                .as_deref()
                .is_some_and(|command| command.ends_with(" login"))
        );
    });
}

#[gpui::test]
async fn a_kiro_that_does_not_know_a_preset_starts_without_it(cx: &mut TestAppContext) {
    for (known, name) in [
        (
            &["edit-workspace", "read-only-shell"][..],
            "Ask before commands",
        ),
        (&[], "Ask for approval"),
    ] {
        let (initialize, new_session) = (
            fixture(fixtures::INITIALIZE),
            fixture(fixtures::SESSION_NEW),
        );
        let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, initialize.clone()),
                Some("session/new") => {
                    let presets = message["params"]["_meta"]["kiro"]["policyPreset"].as_array();
                    let is_known = presets.is_none_or(|presets| {
                        presets
                            .iter()
                            .all(|preset| known.iter().any(|known| preset == known))
                    });
                    if is_known {
                        agent.respond(id, new_session.clone());
                    } else {
                        let error = fixture(fixtures::PRESET_UNKNOWN);
                        agent.send(json!({"jsonrpc": "2.0", "id": id, "error": error}));
                    }
                }
                _ => {}
            }
        }));
        let thread = start(&launcher, cx);
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(
                thread.session_id(),
                Some(session_id().as_str()),
                "{known:?}"
            );
            assert!(thread.approves_all_tools());
            assert_eq!(asking_name(thread), name);
        });
    }
}

fn asking_name(thread: &AgentThread) -> String {
    thread
        .options
        .iter()
        .find(|option| option.id == AUTOPILOT_OPTION)
        .and_then(|option| option.choices.iter().find(|choice| choice.value == "on"))
        .map(|choice| choice.name.to_string())
        .unwrap_or_default()
}

#[gpui::test]
async fn approve_for_me_shows_only_where_it_takes_effect(cx: &mut TestAppContext) {
    for (status, name) in [
        ("needs-classifier", "Ask before commands"),
        ("applies", "Approve for me"),
    ] {
        let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
                Some("session/new") => {
                    let mut session = fixture(fixtures::SESSION_NEW);
                    session["_meta"]["kiro"]["presetStores"][0]["read"]["presets"] =
                        json!([{"id": "approve-for-me", "status": status}]);
                    agent.respond(id, session);
                }
                _ => {}
            }
        }));
        let thread = start(&launcher, cx);
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| assert_eq!(asking_name(thread), name));
        thread.update(cx, |thread, cx| thread.new_conversation(cx));
        cx.run_until_parked();
        let asked = &requests(&launcher, "session/new")[1]["_meta"]["kiro"]["policyPreset"];
        if status == "applies" {
            assert_eq!(asked, &json!(["approve-for-me"]), "nothing else is needed");
        } else {
            assert_eq!(
                asked,
                &json!(["approve-for-me", "edit-workspace", "read-only-shell"])
            );
        }
    }
}
