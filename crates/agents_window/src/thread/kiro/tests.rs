use std::{path::PathBuf, sync::Arc};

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
    thread::{AgentThread, StartOptions, ThreadEntry, ThreadStatus},
};

mod commands;
mod parsing;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn session_id() -> String {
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
fn kiro_agent(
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

fn start(launcher: &Arc<FakeLauncher>, cx: &mut TestAppContext) -> Entity<AgentThread> {
    let launcher = launcher.clone();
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
                client_version: "0.0.0".into(),
            },
            None,
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

fn requests(launcher: &FakeLauncher, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
        .collect()
}

fn notices(thread: &AgentThread) -> Vec<(String, bool)> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::Notice { text, is_error } => Some((text.to_string(), *is_error)),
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
        assert!(texts.contains(&"Kiro offers no models in this session."));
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
        json!({"kiro": {"modeId": "plan"}})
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
    let turn = pending_turn.lock().take().unwrap();
    launcher
        .agent()
        .respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.kiro().unwrap().queued_steering.is_empty());
        assert_eq!(requests(&launcher, "session/prompt").len(), 1);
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
    thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
    cx.run_until_parked();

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
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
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

    // `/tools trust-all` answers every later prompt once, on its own.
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
