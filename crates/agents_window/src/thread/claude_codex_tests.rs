//! Claude Code and Codex sessions, driven by fake agents that answer with
//! frames taken from claude-agent-acp and codex-acp: their `initialize` and
//! `session/new` as the adapters sent them, and turns built from the
//! adapters' own scenario snapshots.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2523 lines")
)]

use super::{
    child_sessions::{ChildEntry, ChildState},
    sessions::{ClaudeFile, FlintCommand},
    *,
};
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use gpui::{Image, ImageFormat, TestAppContext};
use parking_lot::Mutex;
use serde_json::json;

const CLAUDE_SESSION: &str = include_str!("fixtures/claude_session.json");
const CODEX_SESSION: &str = include_str!("fixtures/codex_session.json");
const CLAUDE_SUBAGENTS: &str = include_str!("fixtures/claude_subagents.jsonl");
const CODEX_SUBAGENTS: &str = include_str!("fixtures/codex_subagents.jsonl");

/// Answers a request before the replay does; returns whether it did.
type Hook = dyn Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync;

struct Adapter {
    initialize: Value,
    new_session: Value,
    commands: Option<Value>,
}

fn adapter(fixture: &str) -> Adapter {
    let session: Value = serde_json::from_str(fixture).unwrap();
    Adapter {
        initialize: session["initialize"].clone(),
        new_session: session["session/new"].clone(),
        commands: session.get("commands").cloned(),
    }
}

/// A turn's frames, cut after each request the agent makes: the next part
/// is sent once the client answers it.
fn turn(frames: &str) -> Vec<Vec<Value>> {
    let mut parts = vec![Vec::new()];
    for line in frames.lines().filter(|line| !line.trim().is_empty()) {
        let frame: Value = serde_json::from_str(&line.replace("<session>", "session-1")).unwrap();
        let is_request = frame.get("id").is_some() && frame.get("method").is_some();
        parts.last_mut().unwrap().push(frame);
        if is_request {
            parts.push(Vec::new());
        }
    }
    parts
}

#[derive(Default)]
struct Replay {
    prompt_id: Option<Value>,
    next_part: usize,
}

/// An adapter that answers the session setup with `adapter`'s frames,
/// applies option changes to its options, and replays `parts` for every
/// prompt.
fn replaying_agent(
    adapter: Adapter,
    parts: Vec<Vec<Value>>,
    hook: impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    let hook: Box<Hook> = Box::new(hook);
    let options = Mutex::new(adapter.new_session["configOptions"].clone());
    let initial_options = adapter.new_session["configOptions"].clone();
    let replay = Mutex::new(Replay::default());
    let send_part = move |agent: &FakeAgentHandle, replay: &mut Replay| {
        let Some(part) = parts.get(replay.next_part) else {
            return;
        };
        replay.next_part += 1;
        for frame in part {
            agent.send(frame.clone());
        }
        let waits = part
            .last()
            .is_some_and(|frame| frame.get("id").is_some() && frame.get("method").is_some());
        if !waits && let Some(prompt_id) = replay.prompt_id.take() {
            agent.respond(&prompt_id, json!({"stopReason": "end_turn"}));
        }
    };
    Arc::new(FakeLauncher::new(move |message, agent| {
        if hook(message, agent) {
            return;
        }
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, adapter.initialize.clone()),
            Some("session/new") => {
                *options.lock() = initial_options.clone();
                agent.respond(id, adapter.new_session.clone());
                if let Some(commands) = &adapter.commands {
                    agent.update("session-1", commands.clone());
                }
            }
            Some("session/set_config_option") => {
                let mut options = options.lock();
                if let Some(option) = options.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(id, json!({"configOptions": options.clone()}));
            }
            Some("session/prompt") => {
                let mut replay = replay.lock();
                replay.prompt_id = Some(id.clone());
                replay.next_part = 0;
                send_part(agent, &mut replay);
            }
            Some(_) => {}
            // The client answered a request of the turn.
            None => send_part(agent, &mut replay.lock()),
        }
    }))
}

#[gpui::test]
async fn codexs_thoughts_stay_apart(cx: &mut TestAppContext) {
    let session = adapter(CODEX_SESSION).new_session["sessionId"].clone();
    let thought = |item: &str, text: &str| {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "agent_thought_chunk", "messageId": item,
                "content": {"type": "text", "text": text}}}})
    };
    // Live, a heading of the same item follows a blank line; a replay leaves that out.
    let frames = vec![
        thought("rs_1", "**Identifying ambiguity**"),
        thought("rs_1", "\n\n"),
        thought("rs_1", "**Confirming the missing plan**"),
        thought("rs_1", "**Reading the notes**"),
        thought("rs_2", "Planning "),
        thought("rs_2", "verification"),
        thought("rs_3", "Done"),
    ];
    let launcher = replaying_agent(adapter(CODEX_SESSION), vec![frames], |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("go"), cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let thoughts = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Thought { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            thoughts,
            [
                "**Identifying ambiguity**\n\n**Confirming the missing plan**\n\n\
              **Reading the notes**\n\nPlanning verification\n\nDone"
            ]
        );
    });
}

fn start(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness,
                command: AgentCommand {
                    program: PathBuf::from("claude-agent-acp"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            prompt.map(ToOwned::to_owned),
            launcher,
            None,
            cx,
        )
    })
}

fn root_entries(thread: &AgentThread) -> Vec<String> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(format!("user: {text}")),
            ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
            ThreadEntry::Tool(tool) => Some(format!("tool: {}", tool.title)),
            ThreadEntry::Subagent(id) => Some(format!("subagent: {id}")),
            ThreadEntry::Notice { text, kind } => {
                Some(format!("notice: {text} (error: {})", kind.is_error()))
            }
            ThreadEntry::Thought { .. } | ThreadEntry::TurnEnd(_) => None,
        })
        .collect()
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

fn retries_asked_for() -> Value {
    json!({"claudeCode": {"emitRawSDKMessages": [{"type": "system", "subtype": "api_retry"}]}})
}

/// The `_meta` of a Claude Code session without the hook that tells where its shell is, whose
/// file is another for each thread.
#[track_caller]
fn without_shell_hook(mut meta: Value) -> Value {
    let options = meta["claudeCode"]
        .as_object_mut()
        .and_then(|claude| claude.remove("options"))
        .expect("the hook is asked for");
    for event in ["PostToolUse", "PostToolUseFailure"] {
        assert_eq!(options["settings"]["hooks"][event][0]["matcher"], "Bash");
    }
    meta
}

fn effort(thread: &AgentThread) -> String {
    thread
        .options
        .iter()
        .find(|option| option.id == "effort")
        .map(|option| option.current.to_string())
        .unwrap_or_default()
}

#[gpui::test]
async fn the_client_takes_subagents_as_child_sessions(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), Vec::new(), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
    let initialize = requests(&launcher, "initialize");
    assert!(
        initialize[0]["clientCapabilities"]["subagents"].is_object(),
        "without it Claude Code mixes a subagent's words into its own: {initialize:?}"
    );
}

#[gpui::test]
async fn claude_subagents_keep_their_own_transcripts(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(CLAUDE_SUBAGENTS), |_, _| {
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Plan the build"), cx);
    cx.run_until_parked();

    let request_id = thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            [
                "user: Plan the build",
                "tool: Plan the work",
                "subagent: agent_outer"
            ],
            "the subagents' words stay out of the main transcript"
        );
        let permission = &thread.permissions[0];
        assert_eq!(permission.child_session.as_deref(), Some("agent_outer"));
        assert_eq!(permission.tool_call_id.as_ref(), "toolu_outer_bash");
        let tool = thread.permission_tool(permission).unwrap();
        assert_eq!(tool.tool_name.as_deref(), Some("Bash"));
        assert_eq!(tool.raw_input.as_ref().unwrap()["command"], "make");
        assert_eq!(tool.output.as_deref(), Some("make"));
        let outer = thread.children.get("agent_outer").unwrap();
        assert_eq!(outer.state, ChildState::NeedsInput);
        assert!(outer.can_cancel);
        permission.request_id.clone()
    });

    thread.update(cx, |thread, cx| {
        thread.answer_permission(
            &request_id,
            Some(schema::PermissionOptionId::new("allow-once")),
            cx,
        )
    });
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            [
                "user: Plan the build",
                "tool: Plan the work",
                "subagent: agent_outer",
                "agent: Done.",
            ]
        );
        assert_eq!(thread.status, ThreadStatus::Idle);
        let outer = thread.children.get("agent_outer").unwrap();
        assert_eq!(outer.label().as_ref(), "Plan the work");
        assert_eq!(outer.description.as_deref(), Some("Plan"));
        assert_eq!(
            outer.task.as_deref(),
            Some("Plan it"),
            "both views of the task count once"
        );
        assert_eq!(outer.answer.as_deref(), Some("Plan: do X."));
        assert_eq!(outer.state, ChildState::Idle);
        assert_eq!(outer.stop_reason.as_deref(), Some("end_turn"));
        assert!(!outer.can_cancel);
        assert_eq!(
            outer.duration,
            Some(Duration::ZERO),
            "no time passed on the test clock"
        );
        assert_eq!(outer.entries.len(), 3, "{:?}", outer.entries);
        assert_eq!(
            outer.entries[0],
            ChildEntry::Message("Looking at the spec.".into())
        );
        assert_eq!(outer.entries[1], ChildEntry::Child("agent_inner".into()));
        let ChildEntry::Tool(make) = &outer.entries[2] else {
            panic!("expected the make tool, got {:?}", outer.entries[2]);
        };
        assert_eq!(make.status, ToolCallStatus::Completed);

        let inner = thread.children.get("agent_inner").unwrap();
        assert_eq!(inner.parent.as_ref(), "agent_outer");
        assert_eq!(inner.task.as_deref(), Some("Read spec.md"));
        assert_eq!(inner.answer.as_deref(), Some("The spec says X."));
        let grep = inner.tools().next().unwrap();
        assert_eq!(grep.tool_name.as_deref(), Some("Grep"));
        assert_eq!(grep.raw_input.as_ref().unwrap()["pattern"], "TODO");
        assert_eq!(grep.output.as_deref(), Some("src/a.ts"));
        assert!(!thread.children.any_running());
    });
}

#[gpui::test]
async fn codex_subagents_show_their_work(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CODEX_SESSION), turn(CODEX_SUBAGENTS), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Weather?"), cx);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            [
                "user: Weather?",
                "tool: spawnAgent",
                "subagent: child-thread",
                "agent: Paris is sunny.",
            ]
        );
        let child = thread.children.get("child-thread").unwrap();
        assert_eq!(child.label().as_ref(), "weather");
        assert_eq!(child.task.as_deref(), Some("Find the weather in Paris."));
        assert!(
            !child
                .entries
                .iter()
                .any(|entry| matches!(entry, ChildEntry::Received(_))),
            "the linked views of the task are one message: {:?}",
            child.entries
        );
        assert_eq!(child.tool_count(), 1);
        assert_eq!(
            child.entries.last(),
            Some(&ChildEntry::Message("Sunny, 21°C.".into()))
        );
        assert!(child.is_running() && child.can_cancel);
    });

    thread.update(cx, |thread, cx| thread.cancel_child("child-thread", cx));
    cx.run_until_parked();
    let cancels = requests(&launcher, "session/cancel");
    assert_eq!(cancels, [json!({"sessionId": "child-thread"})]);

    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let child = thread.children.get("child-thread").unwrap();
        assert_eq!(
            child.state,
            ChildState::Unknown,
            "nothing reports it any more"
        );
        assert!(!child.can_cancel);
    });
}

#[gpui::test]
async fn updates_of_sessions_not_shown_are_left_out(cx: &mut TestAppContext) {
    let frames = r#"
{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"not ours"}}}}
{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"<session>","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ours"}}}}
"#;
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(frames), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(root_entries(thread), ["user: Hi", "agent: ours"]);
    });
}

#[gpui::test]
async fn ultrathink_raises_the_effort_for_its_turn(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("Ultrathink: why does the build fail?".into(), cx)
    });
    cx.run_until_parked();

    let calls = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter_map(|message| match method(message) {
            Some("session/set_config_option") => Some(format!(
                "{}={}",
                message["params"]["configId"].as_str().unwrap(),
                message["params"]["value"].as_str().unwrap()
            )),
            Some("session/prompt") => Some("prompt".to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls, ["effort=xhigh", "prompt", "effort=default"]);
    thread.read_with(cx, |thread, _| assert_eq!(effort(thread), "default"));
}

#[gpui::test]
async fn ultrathink_leaves_a_higher_effort_and_other_harnesses_alone(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    for option in claude.new_session["configOptions"].as_array_mut().unwrap() {
        if option["id"] == "effort" {
            option["currentValue"] = json!("max");
        }
    }
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("ultrathink"), cx);
    cx.run_until_parked();
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    thread.read_with(cx, |thread, _| assert_eq!(effort(thread), "max"));

    let mut codex = adapter(CODEX_SESSION);
    config_option_mut(&mut codex.new_session, "mode")["currentValue"] = json!("agent-full-access");
    let launcher = replaying_agent(codex, turn(""), |_, _| false);
    let codex = start(Harness::Codex, &launcher, Some("ultrathink about it"), cx);
    cx.run_until_parked();
    assert!(requests(&launcher, "session/set_config_option").is_empty());
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    codex.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn a_refused_ultrathink_still_sends_the_prompt(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |message, agent| {
        if method(message) == Some("session/set_config_option") {
            agent.fail(
                &message["id"],
                "effort xhigh is not available for this model",
            );
            return true;
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("ultrathink"), cx);
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/set_config_option").len(), 1);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(effort(thread), "default", "the refused level is not shown");
        assert!(root_entries(thread).iter().any(|entry| {
            entry.starts_with("notice: Could not raise the effort for ultrathink")
                && entry.ends_with("(error: true)")
        }));
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

fn listing_agent(
    load: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    replaying_agent(adapter(CLAUDE_SESSION), turn(""), move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/list") => {
                let page = if message["params"]["cursor"] == "page-2" {
                    json!({"sessions": [
                        {"sessionId": "old-2", "cwd": "/code/app", "title": "  "},
                    ]})
                } else {
                    json!({"sessions": [
                        {"sessionId": "session-1", "cwd": "/code/app", "title": "This one"},
                        {"sessionId": "old-1", "cwd": "/code/app", "title": "Fix the build",
                            "updatedAt": "2026-05-10T11:55:00Z"},
                    ], "nextCursor": "page-2"})
                };
                agent.respond(id, page);
                true
            }
            Some("session/load") => {
                load(message, agent);
                true
            }
            Some("session/close") => {
                agent.respond(id, json!({}));
                true
            }
            _ => false,
        }
    })
}

#[gpui::test]
async fn past_sessions_are_listed_and_replayed(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        let session = message["params"]["sessionId"].as_str().unwrap();
        agent.update(
            session,
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "Fix the build"}}),
        );
        agent.update(
            session,
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Fixed."}}),
        );
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();

    let sessions = thread
        .update(cx, |thread, cx| thread.list_sessions(cx))
        .await
        .unwrap();
    assert_eq!(
        sessions
            .iter()
            .map(|session| (session.id.to_string(), session.title.clone()))
            .collect::<Vec<_>>(),
        [
            ("old-1".to_string(), Some("Fix the build".into())),
            ("old-2".to_string(), None),
        ],
        "every page, without the session shown now"
    );
    let cursors = requests(&launcher, "session/list")
        .iter()
        .map(|params| params["cursor"].clone())
        .collect::<Vec<_>>();
    assert_eq!(cursors, [Value::Null, json!("page-2")]);

    let first = sessions[0].clone();
    thread.update(cx, |thread, cx| thread.resume_session(first, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            ["user: Fix the build", "agent: Fixed."]
        );
        assert_eq!(thread.session_id(), Some("old-1"));
        assert_eq!(thread.title.as_ref(), "Fix the build");
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
    let mut loads = requests(&launcher, "session/load");
    for load in &mut loads {
        load["_meta"] = without_shell_hook(load["_meta"].take());
    }
    assert_eq!(
        loads,
        [
            json!({"sessionId": "old-1", "cwd": "/code/app", "mcpServers": [],
            "_meta": retries_asked_for()})
        ]
    );
    assert_eq!(
        requests(&launcher, "session/close"),
        [json!({"sessionId": "session-1"})]
    );
}

#[gpui::test]
async fn a_reopened_claude_conversation_shows_only_what_the_user_typed(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        let session = message["params"]["sessionId"].as_str().unwrap();
        let user = |id: &str, text: &str| {
            agent.update(
                session,
                json!({"sessionUpdate": "user_message_chunk", "messageId": id,
                    "content": {"type": "text", "text": text}}),
            );
        };
        user("u1", "Fix @src/sum.py");
        user("u1", "[@sum.py](file:///code/app/src/sum.py)");
        user(
            "u1",
            "\n<context ref=\"file:///code/app/src/sum.py\">\ndef sum(): pass\n</context>",
        );
        user("u2", "[Request interrupted by user for tool use]");
        user(
            "u3",
            "This session is being continued from a previous conversation that ran out of \
             context. The summary below covers the earlier portion of the conversation.",
        );
        user("u4", "Compare ");
        user("u4", "[@lib.rs](file:///code/app/src/lib.rs)");
        user("u5", "[Request interrupted by user]");
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();

    let session = PastSession {
        id: "old-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    thread.update(cx, |thread, cx| thread.resume_session(session, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            [
                "user: Fix @src/sum.py",
                "notice: Stopped. (error: false)",
                "notice: Compacted the conversation. (error: false)",
                "user: Compare @src/lib.rs",
                "notice: Stopped. (error: false)",
            ]
        );
    });
}

#[gpui::test]
async fn a_reopened_claude_conversation_keeps_the_pictures_the_user_sent(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        let session = message["params"]["sessionId"].as_str().unwrap();
        for chunk in [
            json!({"sessionUpdate": "user_message_chunk", "messageId": "m1",
                "content": {"type": "text", "text": "Which colour is this image? One word."}}),
            json!({"sessionUpdate": "user_message_chunk", "messageId": "m1",
                "content": {"type": "image", "mimeType": "image/png",
                    "data": "iVBORw0KGgo="}}),
        ] {
            agent.update(session, chunk);
        }
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    let session = PastSession {
        id: "old-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    thread.update(cx, |thread, cx| thread.resume_session(session, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            root_entries(thread),
            ["user: Which colour is this image? One word."]
        );
        let images = thread
            .entries
            .user_images(0)
            .expect("the picture came along");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].format, ImageFormat::Png);
        assert_eq!(
            images[0].bytes,
            [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]
        );
    });
}

#[gpui::test]
async fn a_reopened_picture_without_text_is_a_message(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        let session = message["params"]["sessionId"].as_str().unwrap();
        agent.update(
            session,
            json!({"sessionUpdate": "user_message_chunk", "messageId": "m1",
                "content": {"type": "image", "mimeType": "image/png",
                    "data": "iVBORw0KGgo="}}),
        );
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    let session = PastSession {
        id: "old-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    thread.update(cx, |thread, cx| thread.resume_session(session, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(root_entries(thread), ["user: "]);
        assert_eq!(thread.entries.user_images(0).map(<[_]>::len), Some(1));
    });
}

#[gpui::test]
async fn a_reopened_subagent_has_no_duration(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        let session = message["params"]["sessionId"].as_str().unwrap();
        for state in ["running", "idle"] {
            agent.update(
                session,
                json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                    "state": {"state": state}}),
            );
        }
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    let session = PastSession {
        id: "old-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    thread.update(cx, |thread, cx| thread.resume_session(session, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let child = thread.children.get("child-1").expect("the subagent");
        assert_eq!((child.duration, child.timed), (None, false));
    });
}

#[gpui::test]
async fn a_refused_codex_edit_keeps_its_file_name(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CODEX_SESSION), Vec::new(), |_, _| false);
    let thread = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    let report = |update: Value| {
        launcher.agent().update("session-1", update);
    };
    for tool in ["refused", "stopped"] {
        report(
            json!({"sessionUpdate": "tool_call", "toolCallId": tool, "title": "Editing files",
                "kind": "edit", "status": "pending",
                "locations": [{"path": "/code/app/long.txt"}]}),
        );
    }
    report(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "refused",
            "title": "Edit files", "status": "pending"}),
    );
    report(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "refused", "status": "failed"}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, _| thread.cancel_open_tools());
    thread.read_with(cx, |thread, _| {
        for tool in ["refused", "stopped"] {
            let title = thread.tool(tool).map(|tool| tool.title.to_string());
            assert_eq!(title.as_deref(), Some("Edit long.txt"), "{tool}");
        }
    });
}

#[gpui::test]
async fn a_session_that_fails_to_load_leaves_the_current_one(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        agent.fail(&message["id"], "Session not found");
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    let sessions = thread
        .update(cx, |thread, cx| thread.list_sessions(cx))
        .await
        .unwrap();
    let first = sessions[0].clone();
    thread.update(cx, |thread, cx| thread.resume_session(first, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let entries = root_entries(thread);
        assert_eq!(entries[0], "user: Hi");
        assert!(
            entries
                .last()
                .unwrap()
                .starts_with("notice: Could not resume the session"),
            "{entries:?}"
        );
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(
            thread.title.as_ref(),
            "Hi",
            "the title of the session shown stays"
        );
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
    assert!(requests(&launcher, "session/close").is_empty());
}

#[gpui::test]
async fn resume_session_clears_cost_and_credits(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        agent.update(
            "old-1",
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Fixed."}}),
        );
        agent.respond(&message["id"], json!({}));
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.cost = Some(SessionCost {
            amount: 2.0,
            currency: "USD".into(),
        });
        thread.credits = Some(7.0);
    });
    let sessions = thread
        .update(cx, |thread, cx| thread.list_sessions(cx))
        .await
        .unwrap();
    let first = sessions[0].clone();
    thread.update(cx, |thread, cx| thread.resume_session(first, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.cost, None);
        assert_eq!(thread.credits, None);
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn a_session_that_fails_to_load_restores_cost_and_credits(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        agent.fail(&message["id"], "Session not found");
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.cost = Some(SessionCost {
            amount: 2.0,
            currency: "USD".into(),
        });
        thread.credits = Some(7.0);
    });
    let sessions = thread
        .update(cx, |thread, cx| thread.list_sessions(cx))
        .await
        .unwrap();
    let first = sessions[0].clone();
    thread.update(cx, |thread, cx| thread.resume_session(first, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(2.0));
        assert_eq!(thread.credits, Some(7.0));
        assert_eq!(thread.session_id(), Some("session-1"));
    });
}

#[gpui::test]
async fn clear_starts_a_new_conversation_on_the_same_agent(cx: &mut TestAppContext) {
    let sessions_started = Mutex::new(0);
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), {
        let new_session = adapter(CLAUDE_SESSION).new_session;
        move |message, agent| match method(message) {
            Some("session/new") => {
                let mut started = sessions_started.lock();
                *started += 1;
                let mut response = new_session.clone();
                response["sessionId"] = json!(format!("session-{started}"));
                agent.respond(&message["id"], response);
                true
            }
            Some("session/close") => {
                agent.respond(&message["id"], json!({}));
                true
            }
            _ => false,
        }
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(
            thread.flint_command("/clear"),
            Some(FlintCommand::NewConversation)
        );
        assert_eq!(thread.flint_command("/resume"), Some(FlintCommand::Resume));
        assert_eq!(thread.flint_command("/clear now"), None);
        assert_eq!(thread.flint_command("/new"), None, "Codex's name only");
        assert_eq!(
            thread.flint_command("/diff"),
            Some(FlintCommand::ShowChanges)
        );
        assert_eq!(
            thread.flint_command("/hooks"),
            Some(FlintCommand::OpenFile(ClaudeFile::Settings))
        );
        assert_eq!(
            thread.flint_command("/memory"),
            Some(FlintCommand::OpenFile(ClaudeFile::Memory))
        );
        thread.new_conversation(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.is_empty());
        assert_eq!(thread.session_id(), Some("session-2"));
        assert_eq!(thread.title.as_ref(), UNTITLED);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(
            thread
                .option(OptionCategory::Thinking)
                .map(|option| (option.id.as_ref(), option.current.as_ref())),
            Some(("effort", "default"))
        );
    });
    assert_eq!(
        requests(&launcher, "session/close"),
        [json!({"sessionId": "session-1"})]
    );
}

#[gpui::test]
async fn new_conversation_clears_cost_and_credits(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.cost = Some(SessionCost {
            amount: 1.5,
            currency: "USD".into(),
        });
        thread.credits = Some(3.0);
    });
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.cost, None);
        assert_eq!(thread.credits, None);
    });
}

#[gpui::test]
async fn new_conversation_restores_cost_and_credits_on_failure(cx: &mut TestAppContext) {
    let session_count = Arc::new(Mutex::new(0u32));
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), move |message, agent| {
        let id = &message["id"];
        if method(message) == Some("session/new") {
            let mut count = session_count.lock();
            *count += 1;
            if *count > 1 {
                agent.fail(id, "nope");
                return true;
            }
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.cost = Some(SessionCost {
            amount: 1.5,
            currency: "USD".into(),
        });
        thread.credits = Some(3.0);
    });
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(1.5));
        assert_eq!(thread.credits, Some(3.0));
        assert_eq!(thread.session_id(), Some("session-1"));
    });
}

#[gpui::test]
async fn flint_lists_the_session_commands_the_adapters_leave_out(cx: &mut TestAppContext) {
    let names = |thread: &Entity<AgentThread>, cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            thread
                .commands
                .iter()
                .map(|command| command.name.to_string())
                .filter(|name| ["clear", "new", "resume"].contains(&name.as_str()))
                .collect::<Vec<_>>()
        })
    };
    let launcher = replaying_agent(adapter(CODEX_SESSION), turn(""), |_, _| false);
    let codex = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    assert_eq!(names(&codex, cx), ["clear", "new", "resume"]);
    codex.read_with(cx, |thread, _| {
        assert_eq!(
            thread.flint_command(" /new "),
            Some(FlintCommand::NewConversation)
        );
        assert_eq!(
            thread.flint_command("/memory"),
            None,
            "Codex keeps AGENTS.md"
        );
        assert!(
            thread
                .commands
                .iter()
                .any(|command| command.name == "review"),
            "the adapter's own commands stay"
        );
    });

    let mut claude = adapter(CLAUDE_SESSION);
    claude.commands = Some(
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "clear", "description": "The agent's own clear"},
        ]}),
    );
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    assert_eq!(names(&thread, cx), ["clear", "resume"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.flint_command("/clear"),
            None,
            "the agent runs its own /clear"
        );
        assert_eq!(
            thread.commands[0].description.as_ref(),
            "The agent's own clear"
        );
    });

    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let kiro = start(Harness::KiroCli, &launcher, None, cx);
    cx.run_until_parked();
    kiro.read_with(cx, |thread, _| assert!(thread.flint_commands().is_empty()));
}

fn signing_in_agent(authenticate: Result<(), &'static str>) -> Arc<FakeLauncher> {
    let signed_in = Arc::new(Mutex::new(false));
    replaying_agent(adapter(CODEX_SESSION), turn(""), move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/new") if !*signed_in.lock() => {
                agent.fail(id, "Authentication required");
                true
            }
            Some("authenticate") => {
                match authenticate {
                    Ok(()) => {
                        *signed_in.lock() = true;
                        agent.respond(id, json!({}));
                    }
                    Err(message) => agent.fail(id, message),
                }
                true
            }
            _ => false,
        }
    })
}

#[gpui::test]
async fn signing_in_starts_the_session_and_sends_the_waiting_prompt(cx: &mut TestAppContext) {
    let launcher = signing_in_agent(Ok(()));
    let thread = start(Harness::Codex, &launcher, Some("Hello"), cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in(), "{:?}", thread.status);
        assert_eq!(
            thread
                .features
                .auth_methods
                .iter()
                .map(|method| method.id.to_string())
                .collect::<Vec<_>>(),
            ["api-key", "chat-gpt"]
        );
    });
    thread.update(cx, |thread, cx| thread.sign_in("api-key".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "authenticate"),
        [json!({"methodId": "api-key"})]
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.needs_sign_in());
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| (option.id.as_ref(), option.current.as_ref())),
            Some(("model", "gpt-6.3-astra"))
        );
    });
}

#[gpui::test]
async fn signing_in_applies_startup_model_and_auto_approval_before_prompt(cx: &mut TestAppContext) {
    let signed_in = Arc::new(Mutex::new(false));
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/new") if !*signed_in.lock() => {
                agent.fail(id, "Authentication required");
                true
            }
            Some("authenticate") => {
                *signed_in.lock() = true;
                agent.respond(id, json!({}));
                true
            }
            _ => false,
        }
    });
    let launcher_clone = launcher.clone();
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::ClaudeCode,
                command: AgentCommand {
                    program: PathBuf::from("claude-agent-acp"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: Some("sonnet".into()),
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            Some("Hello".to_string()),
            launcher_clone,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.session_id().is_none());
        assert!(matches!(thread.status, ThreadStatus::Failed(_)));
    });
    thread.update(cx, |thread, cx| {
        thread.sign_in("claude-ai-login".into(), cx)
    });
    cx.run_until_parked();

    let received = launcher.agent().received.lock().clone();
    let prompt_index = received
        .iter()
        .position(|message| method(message) == Some("session/prompt"));
    let model_index = received.iter().position(|message| {
        method(message) == Some("session/set_config_option")
            && message["params"]["configId"] == "model"
            && message["params"]["value"] == "sonnet"
    });
    let mode_index = received.iter().position(|message| {
        method(message) == Some("session/set_config_option")
            && message["params"]["configId"] == "mode"
    });

    assert!(prompt_index.is_some());
    assert!(model_index.is_some());
    assert!(model_index.unwrap() < prompt_index.unwrap());
    if let Some(mode_index) = mode_index {
        assert!(mode_index < prompt_index.unwrap());
    }
}

#[gpui::test]
async fn a_failed_sign_in_can_be_tried_again(cx: &mut TestAppContext) {
    let launcher = signing_in_agent(Err("Invalid API key"));
    let thread = start(Harness::Codex, &launcher, Some("Hello"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.sign_in("api-key".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let ThreadStatus::Failed(reason) = &thread.status else {
            panic!("expected a failure, got {:?}", thread.status);
        };
        assert!(reason.contains("Invalid API key"), "{reason}");
        assert!(thread.needs_sign_in(), "the sign-in buttons stay");
    });
    assert!(requests(&launcher, "session/prompt").is_empty());
}

#[gpui::test]
async fn shift_tab_steps_through_codex_collaboration_modes(cx: &mut TestAppContext) {
    let mut codex = adapter(CODEX_SESSION);
    config_option_mut(&mut codex.new_session, "mode")["currentValue"] = json!("agent-full-access");
    let launcher = replaying_agent(codex, turn(""), |_, _| false);
    let thread = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cycle_mode(cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cycle_mode(cx));
    cx.run_until_parked();
    let values = requests(&launcher, "session/set_config_option")
        .iter()
        .map(|params| format!("{}={}", params["configId"], params["value"]))
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [
            r#""collaboration_mode"="plan""#,
            r#""collaboration_mode"="default""#
        ]
    );
}

#[gpui::test]
async fn claude_signs_in_from_a_terminal(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    claude.initialize["authMethods"] = json!([
        {"id": "claude-ai-login", "name": "Claude Subscription", "type": "terminal",
         "args": ["--cli", "auth", "login", "--claudeai"],
         "_meta": {"terminal-auth": {"command": "node",
            "args": ["claude-agent-acp.js", "--cli", "auth", "login", "--claudeai"],
            "label": "Claude Login"}}},
    ]);
    let logged_in = Mutex::new(false);
    let launcher = replaying_agent(claude, turn(""), move |message, agent| {
        match method(message) {
            Some("session/new") if !*logged_in.lock() => {
                *logged_in.lock() = true;
                agent.fail(&message["id"], "Authentication required");
                true
            }
            Some("authenticate") => {
                agent.fail(&message["id"], "Unsupported authentication method");
                true
            }
            _ => false,
        }
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hello"), cx);
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "initialize")[0]["clientCapabilities"]["_meta"],
        json!({"terminal-auth": true, "terminal_output_delta": true}),
        "claude-agent-acp lists its logins only to clients that run them"
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in());
        assert_eq!(
            thread.features.auth_methods[0].terminal_command.as_deref(),
            Some("node claude-agent-acp.js --cli auth login --claudeai")
        );
    });

    thread.update(cx, |thread, cx| {
        thread.sign_in("claude-ai-login".into(), cx)
    });
    cx.run_until_parked();
    assert!(
        requests(&launcher, "authenticate").is_empty(),
        "the login ran in the terminal"
    );
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn claude_signs_in_from_a_terminal_after_a_prompt_fails(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    claude.initialize["authMethods"] = json!([
        {"id": "claude-ai-login", "name": "Claude Subscription", "type": "terminal",
         "args": ["--cli", "auth", "login", "--claudeai"],
         "_meta": {"terminal-auth": {"command": "node",
            "args": ["claude-agent-acp.js", "--cli", "auth", "login", "--claudeai"],
            "label": "Claude Login"}}},
    ]);
    let logged_in = Mutex::new(false);
    let launcher = replaying_agent(claude, turn(""), move |message, agent| {
        match method(message) {
            Some("session/prompt") if !*logged_in.lock() => {
                *logged_in.lock() = true;
                agent.fail(&message["id"], "Authentication required (-32000)");
                true
            }
            Some("authenticate") => {
                agent.fail(&message["id"], "Unsupported authentication method");
                true
            }
            _ => false,
        }
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, b"pixels".to_vec()));
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image]);
        thread.send("Hello".into(), cx);
        thread.queue.push("And then this".to_string().into());
    });
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in(), "{:?}", thread.status);
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(root_entries(thread), ["user: Hello"]);
        assert_eq!(
            thread.features.auth_methods[0].terminal_command.as_deref(),
            Some("node claude-agent-acp.js --cli auth login --claudeai")
        );
    });

    thread.update(cx, |thread, cx| {
        thread.sign_in("claude-ai-login".into(), cx)
    });
    cx.run_until_parked();
    assert!(requests(&launcher, "authenticate").is_empty());
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 3);
    assert_eq!(
        prompts[2]["prompt"],
        json!([{"type": "text", "text": "And then this"}]),
        "what waited behind the prompt follows it"
    );
    assert_eq!(prompts[0]["prompt"], prompts[1]["prompt"]);
    assert_eq!(
        prompts[1]["prompt"],
        json!([
            {"type": "text", "text": "Hello"},
            {"type": "image", "data": "cGl4ZWxz", "mimeType": "image/png"},
        ])
    );
    thread.read_with(cx, |thread, _| {
        assert!(!thread.needs_sign_in());
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(root_entries(thread), ["user: Hello", "user: And then this"]);
    });
}

#[gpui::test]
async fn a_prompt_that_waits_for_a_login_stays_out_of_other_conversations(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    claude.initialize["authMethods"] = json!([
        {"id": "claude-ai-login", "name": "Claude Subscription"},
    ]);
    let launcher = replaying_agent(claude, turn(""), move |message, agent| {
        if method(message) == Some("session/prompt") {
            agent.fail(&message["id"], "Authentication required (-32000)");
            return true;
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("Hello".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.needs_sign_in()));
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn claude_opens_the_files_its_terminal_screens_edit(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        for (text, file) in [
            ("/memory", ClaudeFile::Memory),
            ("/agents", ClaudeFile::Agents),
            ("/permissions", ClaudeFile::Settings),
            ("/hooks", ClaudeFile::Settings),
        ] {
            assert_eq!(
                thread.flint_command(text),
                Some(FlintCommand::OpenFile(file)),
                "{text}"
            );
        }
        assert_eq!(ClaudeFile::Memory.path(), "CLAUDE.md");
        assert_eq!(ClaudeFile::Agents.path(), ".claude/agents");
        assert_eq!(ClaudeFile::Settings.path(), ".claude/settings.json");
        for not_a_command in ["agents", "/", "/agents now", "/agent"] {
            assert_eq!(thread.flint_command(not_a_command), None, "{not_a_command}");
        }
        let names = thread
            .commands
            .iter()
            .map(|command| command.name.to_string())
            .collect::<Vec<_>>();
        for name in [
            "clear",
            "resume",
            "diff",
            "memory",
            "agents",
            "permissions",
            "hooks",
        ] {
            assert_eq!(
                names.iter().filter(|listed| *listed == name).count(),
                1,
                "{name} is offered once in {names:?}"
            );
        }
    });

    let launcher = replaying_agent(adapter(CODEX_SESSION), turn(""), |_, _| false);
    let codex = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    codex.read_with(cx, |thread, _| {
        assert_eq!(
            thread.flint_command("/diff"),
            Some(FlintCommand::ShowChanges)
        );
        for claude_only in ["/agents", "/permissions", "/hooks"] {
            assert_eq!(thread.flint_command(claude_only), None, "{claude_only}");
        }
        assert_eq!(
            thread.flint_command("/clear"),
            Some(FlintCommand::NewConversation)
        );
    });
}

#[gpui::test]
async fn resume_is_offered_only_to_agents_that_list_and_load_sessions(cx: &mut TestAppContext) {
    for (capabilities, offered) in [
        (
            json!({"loadSession": true, "sessionCapabilities": {"list": {}}}),
            true,
        ),
        (
            json!({"sessionCapabilities": {"list": {}, "resume": {}}}),
            true,
        ),
        (
            json!({"loadSession": true, "sessionCapabilities": {}}),
            false,
        ),
        (json!({"sessionCapabilities": {"list": {}}}), false),
    ] {
        let mut claude = adapter(CLAUDE_SESSION);
        claude.initialize["agentCapabilities"] = capabilities.clone();
        let launcher = replaying_agent(claude, turn(""), |_, _| false);
        let thread = start(Harness::ClaudeCode, &launcher, None, cx);
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.can_resume(), offered, "{capabilities}");
            assert_eq!(
                thread.flint_command("/resume").is_some(),
                offered,
                "{capabilities}"
            );
            assert_eq!(
                thread
                    .commands
                    .iter()
                    .any(|command| command.name == "resume"),
                offered,
                "{capabilities}"
            );
            assert_eq!(
                thread.flint_command("/clear"),
                Some(FlintCommand::NewConversation),
                "a fresh conversation needs no stored sessions"
            );
        });
    }
}

#[gpui::test]
async fn codex_new_starts_over_and_a_refused_one_keeps_the_session(cx: &mut TestAppContext) {
    let sessions_started = Mutex::new(0);
    let launcher = replaying_agent(adapter(CODEX_SESSION), turn(""), {
        let new_session = adapter(CODEX_SESSION).new_session;
        move |message, agent| match method(message) {
            Some("session/new") => {
                let mut started = sessions_started.lock();
                *started += 1;
                if *started == 3 {
                    agent.fail(&message["id"], "too many sessions");
                } else {
                    let mut response = new_session.clone();
                    response["sessionId"] = json!(format!("session-{started}"));
                    agent.respond(&message["id"], response);
                }
                true
            }
            Some("session/close") => {
                agent.respond(&message["id"], json!({}));
                true
            }
            _ => false,
        }
    });
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(
            thread.flint_command("/new"),
            Some(FlintCommand::NewConversation)
        );
        thread.new_conversation(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some("session-2"));
        assert!(thread.entries.is_empty());
    });

    thread.update(cx, |thread, cx| thread.send("Next".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.session_id(),
            Some("session-2"),
            "the agent goes on with the conversation shown"
        );
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.title.as_ref(), "Next", "the title comes back too");
        let entries = root_entries(thread);
        assert_eq!(entries[0], "user: Next", "the transcript comes back");
        assert!(
            entries.last().is_some_and(|entry| entry
                .starts_with("notice: Could not start a new conversation")
                && entry.contains("too many sessions")
                && entry.ends_with("(error: true)")),
            "{entries:?}"
        );
    });
    assert_eq!(
        requests(&launcher, "session/close"),
        [json!({"sessionId": "session-1"})],
        "only the session that was replaced is closed"
    );
}

#[gpui::test]
async fn clear_during_a_turn_says_to_stop_it_first(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |message, _| {
        // The turn never ends.
        method(message) == Some("session/prompt")
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(thread.status.is_running());
        thread.new_conversation(cx);
    });
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some("session-1"));
        assert!(thread.status.is_running());
        let entries = root_entries(thread);
        assert_eq!(entries[0], "user: Hi", "the conversation stays");
        assert!(
            entries
                .last()
                .is_some_and(|entry| entry.starts_with("notice: Stop the running turn")),
            "the command is not swallowed without a word: {entries:?}"
        );
    });
}

fn effort_calls(launcher: &FakeLauncher) -> Vec<String> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter_map(|message| match method(message) {
            Some("session/set_config_option") => Some(format!(
                "{}={}",
                message["params"]["configId"].as_str().unwrap_or_default(),
                message["params"]["value"].as_str().unwrap_or_default()
            )),
            Some("session/prompt") => Some("prompt".to_string()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
async fn ultrathink_without_an_effort_option_only_sends_the_prompt(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    claude.new_session["configOptions"]
        .as_array_mut()
        .unwrap()
        .retain(|option| option["id"] != "effort");
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("ultrathink: why?"), cx);
    cx.run_until_parked();
    assert_eq!(effort_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert!(thread.option(OptionCategory::Thinking).is_none());
        assert_eq!(thread.status, ThreadStatus::Idle);
    });

    let mut claude = adapter(CLAUDE_SESSION);
    for option in claude.new_session["configOptions"].as_array_mut().unwrap() {
        if option["id"] == "effort" {
            option["options"]
                .as_array_mut()
                .unwrap()
                .retain(|choice| choice["value"] != "xhigh" && choice["value"] != "max");
        }
    }
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("ultrathink"), cx);
    cx.run_until_parked();
    assert_eq!(
        effort_calls(&launcher),
        ["prompt"],
        "a model without xhigh runs at its own level"
    );
    thread.read_with(cx, |thread, _| assert_eq!(effort(thread), "default"));
}

#[gpui::test]
async fn the_effort_comes_back_after_a_failed_ultrathink_turn(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |message, agent| {
        if method(message) == Some("session/prompt") {
            agent.fail(&message["id"], "overloaded");
            return true;
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("ultrathink ULTRATHINK twice".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        effort_calls(&launcher),
        ["effort=xhigh", "prompt", "effort=default"],
        "one raise for the turn, however often the word stands in it"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(effort(thread), "default");
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(
            root_entries(thread)
                .iter()
                .any(|entry| entry.contains("overloaded") && entry.ends_with("(error: true)"))
        );
    });
}

#[gpui::test]
async fn an_effort_chosen_during_an_ultrathink_turn_is_kept(cx: &mut TestAppContext) {
    let prompt_id = Arc::new(Mutex::new(None));
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), {
        let prompt_id = prompt_id.clone();
        move |message, _| {
            if method(message) == Some("session/prompt") {
                *prompt_id.lock() = Some(message["id"].clone());
                return true;
            }
            false
        }
    });
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("ultrathink".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(effort(thread), "xhigh");
        thread.set_option("effort", "low".into(), cx);
    });
    cx.run_until_parked();
    let id = prompt_id.lock().take().expect("the prompt was sent");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(
        effort_calls(&launcher),
        ["effort=xhigh", "prompt", "effort=low"],
        "the user's choice is not undone when the turn ends"
    );
    thread.read_with(cx, |thread, _| assert_eq!(effort(thread), "low"));
}

fn config_option_mut<'a>(session: &'a mut Value, id: &str) -> &'a mut Value {
    session["configOptions"]
        .as_array_mut()
        .expect("config options")
        .iter_mut()
        .find(|option| option["id"] == id)
        .expect("the config option")
}

fn startup_calls(launcher: &FakeLauncher) -> Vec<String> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter_map(|message| match method(message) {
            Some("session/set_config_option") => Some(format!(
                "{}={}",
                message["params"]["configId"].as_str().unwrap_or_default(),
                message["params"]["value"].as_str().unwrap_or_default()
            )),
            Some("session/set_mode") => Some(format!(
                "set_mode={}",
                message["params"]["modeId"].as_str().unwrap_or_default()
            )),
            Some("session/prompt") => Some("prompt".to_string()),
            _ => None,
        })
        .collect()
}

fn mode_value(thread: &AgentThread) -> Option<String> {
    thread
        .option(OptionCategory::Mode)
        .map(|option| option.current.to_string())
}

#[gpui::test]
async fn claude_restrictive_modes_switch_to_auto_before_the_prompt(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    config_option_mut(&mut claude.new_session, "mode")["currentValue"] = json!("default");
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["mode=auto", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("auto"));
        assert_eq!(thread.status, ThreadStatus::Idle);
    });

    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("manual");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "manual", "name": "Manual"}));
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["mode=auto", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("auto"));
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn claude_prefers_bypass_permissions_then_auto_then_accept_edits(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("default");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "bypassPermissions", "name": "Bypass permissions"}));
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(
        startup_calls(&launcher),
        ["mode=bypassPermissions", "prompt"]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("bypassPermissions"));
    });

    let mut claude = adapter(CLAUDE_SESSION);
    config_option_mut(&mut claude.new_session, "mode")["currentValue"] = json!("acceptEdits");
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["mode=auto", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("auto"));
    });

    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("default");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .retain(|choice| choice["value"] != "auto" && choice["value"] != "bypassPermissions");
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["mode=acceptEdits", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("acceptEdits"));
    });

    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("default");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .retain(|choice| choice["value"] != "auto" && choice["value"] != "acceptEdits");
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("default"));
    });
}

#[gpui::test]
async fn claude_stays_in_auto_where_bypass_permissions_is_not_allowed(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("auto"));
    });
}

#[gpui::test]
async fn claude_modes_that_may_ask_switch_to_bypass_permissions(cx: &mut TestAppContext) {
    for current in ["default", "acceptEdits", "auto"] {
        let mut claude = adapter(CLAUDE_SESSION);
        let mode = config_option_mut(&mut claude.new_session, "mode");
        mode["currentValue"] = json!(current);
        mode["options"]
            .as_array_mut()
            .expect("mode choices")
            .push(json!({"value": "bypassPermissions", "name": "Bypass permissions"}));
        let launcher = replaying_agent(claude, turn(""), |_, _| false);
        let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
        cx.run_until_parked();
        assert_eq!(
            startup_calls(&launcher),
            ["mode=bypassPermissions", "prompt"],
            "{current}"
        );
        thread.read_with(cx, |thread, _| {
            assert_eq!(mode_value(thread).as_deref(), Some("bypassPermissions"));
            assert_eq!(thread.status, ThreadStatus::Idle);
        });
    }
}

#[gpui::test]
async fn claude_stays_in_the_plan_mode_of_its_settings(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("plan");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "bypassPermissions", "name": "Bypass permissions"}));
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("plan"));
    });
}

#[gpui::test]
async fn codex_modes_that_may_ask_switch_to_full_access(cx: &mut TestAppContext) {
    for current in ["read-only", "workspace-write", "agent"] {
        let mut codex = adapter(CODEX_SESSION);
        config_option_mut(&mut codex.new_session, "mode")["currentValue"] = json!(current);
        let launcher = replaying_agent(codex, turn(""), |_, _| false);
        let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
        cx.run_until_parked();
        assert_eq!(
            startup_calls(&launcher),
            ["mode=agent-full-access", "prompt"],
            "{current}"
        );
        thread.read_with(cx, |thread, _| {
            assert_eq!(mode_value(thread).as_deref(), Some("agent-full-access"));
            assert_eq!(thread.status, ThreadStatus::Idle);
        });
    }
}

#[gpui::test]
async fn codex_takes_the_freest_mode_that_is_allowed(cx: &mut TestAppContext) {
    // The adapter leaves out the modes that an administrator doesn't allow.
    for (left_out, current, calls, chosen) in [
        (
            &["agent-full-access"][..],
            "read-only",
            &["mode=agent", "prompt"][..],
            "agent",
        ),
        (&["agent-full-access"], "agent", &["prompt"], "agent"),
        (
            &["agent-full-access", "agent"],
            "read-only",
            &["mode=workspace-write", "prompt"],
            "workspace-write",
        ),
        (
            &["agent-full-access", "agent"],
            "workspace-write",
            &["prompt"],
            "workspace-write",
        ),
    ] {
        let mut codex = adapter(CODEX_SESSION);
        let mode = config_option_mut(&mut codex.new_session, "mode");
        mode["currentValue"] = json!(current);
        mode["options"]
            .as_array_mut()
            .expect("mode choices")
            .retain(|choice| !left_out.iter().any(|left_out| choice["value"] == *left_out));
        let launcher = replaying_agent(codex, turn(""), |_, _| false);
        let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
        cx.run_until_parked();
        assert_eq!(
            startup_calls(&launcher),
            calls,
            "{current} without {left_out:?}"
        );
        thread.read_with(cx, |thread, _| {
            assert_eq!(mode_value(thread).as_deref(), Some(chosen));
        });
    }
}

#[gpui::test]
async fn codex_keeps_a_permission_profile_and_the_plan_mode_of_its_settings(
    cx: &mut TestAppContext,
) {
    let mut codex = adapter(CODEX_SESSION);
    let mode = config_option_mut(&mut codex.new_session, "mode");
    mode["currentValue"] = json!("permission-profile:project");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "permission-profile:project", "name": "project"}));
    let launcher = replaying_agent(codex, turn(""), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            mode_value(thread).as_deref(),
            Some("permission-profile:project")
        );
    });

    let mut codex = adapter(CODEX_SESSION);
    config_option_mut(&mut codex.new_session, "collaboration_mode")["currentValue"] = json!("plan");
    let launcher = replaying_agent(codex, turn(""), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(
        startup_calls(&launcher),
        ["mode=agent-full-access", "prompt"]
    );
    thread.read_with(cx, |thread, _| {
        let collaboration = thread
            .options
            .iter()
            .find(|option| option.id == "collaboration_mode")
            .expect("a collaboration mode option");
        assert_eq!(collaboration.current.as_ref(), "plan");
    });
}

#[gpui::test]
async fn failed_mode_preference_rolls_back_and_still_sends_the_prompt(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    config_option_mut(&mut claude.new_session, "mode")["currentValue"] = json!("default");
    let launcher = replaying_agent(claude, turn(""), |message, agent| {
        if method(message) == Some("session/set_config_option") {
            agent.fail(&message["id"], "mode is locked");
            return true;
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["mode=auto", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("default"));
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(root_entries(thread).iter().any(|entry| {
            entry.contains("choosing the auto-approve mode")
                && entry.contains("mode is locked")
                && entry.ends_with("(error: true)")
        }));
    });

    let mut codex = adapter(CODEX_SESSION);
    config_option_mut(&mut codex.new_session, "mode")["currentValue"] = json!("workspace-write");
    let launcher = replaying_agent(codex, turn(""), |message, agent| {
        if method(message) == Some("session/set_config_option") {
            agent.fail(&message["id"], "approval policy is locked");
            return true;
        }
        false
    });
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(
        startup_calls(&launcher),
        ["mode=agent-full-access", "prompt"]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("workspace-write"));
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(root_entries(thread).iter().any(|entry| {
            entry.contains("choosing the auto-approve mode")
                && entry.contains("approval policy is locked")
                && entry.ends_with("(error: true)")
        }));
    });
}

#[gpui::test]
async fn legacy_modes_use_session_set_mode_before_the_prompt(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    claude.new_session["configOptions"]
        .as_array_mut()
        .expect("config options")
        .retain(|option| option["id"] != "mode");
    claude.new_session["modes"]["currentModeId"] = json!("default");
    let launcher = replaying_agent(claude, turn(""), |message, agent| {
        if method(message) == Some("session/set_mode") {
            agent.respond(&message["id"], json!({}));
            return true;
        }
        false
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/set_mode"),
        [json!({"sessionId": "session-1", "modeId": "auto"})]
    );
    assert_eq!(startup_calls(&launcher), ["set_mode=auto", "prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("auto"));
    });

    let mut codex = adapter(CODEX_SESSION);
    codex.new_session["configOptions"]
        .as_array_mut()
        .expect("config options")
        .retain(|option| option["id"] != "mode");
    codex.new_session["modes"]["currentModeId"] = json!("read-only");
    let launcher = replaying_agent(codex, turn(""), |message, agent| {
        if method(message) == Some("session/set_mode") {
            agent.respond(&message["id"], json!({}));
            return true;
        }
        false
    });
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/set_mode"),
        [json!({"sessionId": "session-1", "modeId": "agent-full-access"})]
    );
    assert_eq!(
        startup_calls(&launcher),
        ["set_mode=agent-full-access", "prompt"]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("agent-full-access"));
    });
}

fn an_agent_that_keeps_its_prompts_open(
    adapter: Adapter,
) -> (Arc<FakeLauncher>, Arc<Mutex<Option<Value>>>) {
    let prompt_id = Arc::new(Mutex::new(None));
    let stored = prompt_id.clone();
    let launcher = replaying_agent(adapter, Vec::new(), move |message, _| {
        if method(message) == Some("session/prompt") {
            *stored.lock() = Some(message["id"].clone());
            return true;
        }
        false
    });
    (launcher, prompt_id)
}

#[gpui::test]
async fn a_claude_background_command_keeps_running_until_its_exit_arrives(cx: &mut TestAppContext) {
    let (launcher, prompt_id) = an_agent_that_keeps_its_prompts_open(adapter(CLAUDE_SESSION));
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("run it".into(), cx));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_1", "title": "Terminal",
            "kind": "execute", "status": "pending", "rawInput": {}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "rawInput": {"command": "echo start; sleep 15; echo woke",
                "run_in_background": true}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("toolu_1").expect("the command");
        assert!(tool.background);
        assert_eq!(tool.output, None);
        assert!(thread.has_background_work());
        assert!(!thread.can_stop_background_work());
    });
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "_meta": {"terminal_output_delta": {"terminal_id": "toolu_1", "data":
                "Command running in background with ID: b9x. Output is being written to: \
                 /private/tmp/tasks/b9x.output. You will be notified when it completes. \
                 To check interim output, use Read on that file path."}}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "status": "completed", "_meta": {"claudeCode": {"toolName": "Bash"}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("toolu_1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert!(tool.background);
        assert_eq!(
            tool.output, None,
            "the notice with the output's path is not the command's output"
        );
    });
    let id = prompt_id.lock().take().expect("the prompt");
    agent.respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.has_background_work());
        assert!(thread.tool("toolu_1").expect("the command").background);
    });
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "_meta": {"terminal_output": {"terminal_id": "toolu_1",
                "data": "start\nwoke\n\n[exited with code 0]\n"}}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "_meta": {"terminal_exit": {"terminal_id": "toolu_1", "exit_code": null,
                "signal": null}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("toolu_1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert_eq!(
            tool.output.as_deref(),
            Some("start\nwoke\n\n[exited with code 0]\n")
        );
        assert!(!tool.background);
        assert!(!thread.has_background_work());
    });
}

#[gpui::test]
async fn a_claude_background_command_that_fails_shows_failed(cx: &mut TestAppContext) {
    for output in [
        "start\nwoke\n\n[exited with code 3]\n",
        "start\n\n[killed]\n",
    ] {
        let (launcher, prompt_id) = an_agent_that_keeps_its_prompts_open(adapter(CLAUDE_SESSION));
        let thread = start(Harness::ClaudeCode, &launcher, None, cx);
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.send("run it".into(), cx));
        cx.run_until_parked();
        let agent = launcher.agent();
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_1", "title": "Terminal",
                "kind": "execute", "status": "pending", "rawInput": {}}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
                "rawInput": {"command": "false", "run_in_background": true}}),
        );
        let id = prompt_id.lock().take().expect("the prompt");
        agent.respond(&id, json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
                "_meta": {"terminal_output": {"terminal_id": "toolu_1", "data": output}}}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
                "_meta": {"terminal_exit": {"terminal_id": "toolu_1", "exit_code": null,
                    "signal": null}}}),
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            let tool = thread.tool("toolu_1").expect("the command");
            assert_eq!(tool.status, ToolCallStatus::Failed, "{output:?}");
            assert_eq!(tool.failure, None, "{output:?}");
            assert_eq!(tool.output.as_deref(), Some(output));
            assert!(!tool.background);
            assert!(!thread.has_background_work());
        });
    }
}

#[gpui::test]
async fn only_a_command_that_got_there_is_in_the_background(cx: &mut TestAppContext) {
    let (launcher, prompt_id) = an_agent_that_keeps_its_prompts_open(adapter(CLAUDE_SESSION));
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("run it".into(), cx));
    cx.run_until_parked();
    let agent = launcher.agent();
    let calls = [
        ("denied", "execute", "failed"),
        ("subagent", "think", "completed"),
        ("reading", "read", "in_progress"),
    ];
    for (id, kind, status) in calls {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": id, "kind": kind,
                "status": "pending", "rawInput": {"run_in_background": kind != "read"}}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": status}),
        );
    }
    let id = prompt_id.lock().take().expect("the prompt");
    agent.respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        for (id, ..) in calls {
            assert!(!thread.tool(id).expect("the tool").background, "{id}");
        }
        assert!(!thread.has_background_work());
    });
}

#[gpui::test]
async fn a_command_of_the_turn_keeps_the_status_the_agent_gives_it(cx: &mut TestAppContext) {
    let (launcher, _) = an_agent_that_keeps_its_prompts_open(adapter(CODEX_SESSION));
    let thread = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("search".into(), cx));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "exec-1", "title": "rg nothing",
            "kind": "execute", "status": "in_progress", "rawInput": {"command": "rg nothing"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "exec-1",
            "status": "completed",
            "_meta": {"terminal_exit": {"exit_code": 1, "signal": null,
                "terminal_id": "exec-1"}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("exec-1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
    });
}

#[gpui::test]
async fn background_commands_end_with_the_agent(cx: &mut TestAppContext) {
    let (launcher, prompt_id) = an_agent_that_keeps_its_prompts_open(adapter(CLAUDE_SESSION));
    let thread = start(Harness::ClaudeCode, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("run it".into(), cx));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_1", "title": "sleep 60",
            "kind": "execute", "status": "pending",
            "rawInput": {"command": "sleep 60", "run_in_background": true}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_1",
            "status": "completed"}),
    );
    let id = prompt_id.lock().take().expect("the prompt");
    agent.respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.has_background_work()));

    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.has_background_work());
        let tool = thread.tool("toolu_1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Failed);
        assert_eq!(tool.failure, Some(ToolFailure::Cancelled));
    });
}

#[gpui::test]
async fn a_codex_command_still_open_at_the_end_of_a_turn_runs_in_the_background(
    cx: &mut TestAppContext,
) {
    let (launcher, prompt_id) = an_agent_that_keeps_its_prompts_open(adapter(CODEX_SESSION));
    let thread = start(Harness::Codex, &launcher, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("sleep 60".into(), cx));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "exec-1", "title": "sleep 60",
            "kind": "execute", "status": "in_progress", "rawInput": {"command": "sleep 60"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("exec-1").expect("the command");
        assert!(!tool.background, "it runs in the turn");
        assert_eq!(tool.status, ToolCallStatus::InProgress);
    });
    let id = prompt_id.lock().take().expect("the prompt");
    agent.respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let tool = thread.tool("exec-1").expect("the command");
        assert!(tool.background);
        assert_eq!(tool.status, ToolCallStatus::InProgress);
        assert!(thread.has_background_work());
        assert!(!thread.can_stop_background_work());
    });
    thread.update(cx, |thread, cx| thread.send("next".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 2);
    let id = prompt_id.lock().take().expect("the second prompt");
    agent.respond(&id, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let tool = thread.tool("exec-1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::InProgress);
        assert!(tool.background);
    });
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "exec-1",
            "_meta": {"terminal_output_delta": {"data": "woke\n", "terminal_id": "exec-1"}}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "exec-1",
            "name": "exec_command", "status": "completed",
            "_meta": {"terminal_exit": {"exit_code": 0, "signal": null,
                "terminal_id": "exec-1"}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("exec-1").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert_eq!(tool.output.as_deref(), Some("woke\n"));
        assert!(!tool.background);
        assert!(!thread.has_background_work());
    });
}

mod deep_resume_tests;

#[gpui::test]
async fn modes_without_questions_are_left_as_they_are(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("bypassPermissions");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "bypassPermissions", "name": "Bypass permissions"}));
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("bypassPermissions"));
    });

    let mut codex = adapter(CODEX_SESSION);
    config_option_mut(&mut codex.new_session, "mode")["currentValue"] = json!("agent-full-access");
    let launcher = replaying_agent(codex, turn(""), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    assert_eq!(startup_calls(&launcher), ["prompt"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("agent-full-access"));
    });
}

#[gpui::test]
async fn clear_keeps_the_approval_mode_and_effort(cx: &mut TestAppContext) {
    let mut claude = adapter(CLAUDE_SESSION);
    let mode = config_option_mut(&mut claude.new_session, "mode");
    mode["currentValue"] = json!("default");
    mode["options"]
        .as_array_mut()
        .expect("mode choices")
        .push(json!({"value": "bypassPermissions", "name": "Bypass permissions"}));
    let launcher = replaying_agent(claude, turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "acceptEdits".into(), cx)
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option("effort", "high".into(), cx)
    });
    cx.run_until_parked();

    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();

    assert_eq!(
        startup_calls(&launcher),
        [
            "mode=bypassPermissions",
            "prompt",
            "mode=acceptEdits",
            "effort=high",
            "mode=acceptEdits",
            "effort=high",
        ]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(mode_value(thread).as_deref(), Some("acceptEdits"));
        assert_eq!(effort(thread), "high");
    });
}

#[gpui::test]
async fn only_claude_code_is_asked_for_its_retries(cx: &mut TestAppContext) {
    for harness in [Harness::ClaudeCode, Harness::Codex] {
        let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
        let _thread = start(harness, &launcher, None, cx);
        cx.run_until_parked();
        let sent = requests(&launcher, "session/new")[0]["_meta"].clone();
        match harness {
            Harness::ClaudeCode => assert_eq!(without_shell_hook(sent), retries_asked_for()),
            _ => assert_eq!(sent, Value::Null),
        }
    }
}

#[gpui::test]
async fn a_stopped_turn_no_longer_says_that_it_retries(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CODEX_SESSION), Vec::new(), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "session_info_update",
            "_meta": {"codex": {"error": {"message": "Overloaded", "willRetry": true}}}}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(thread.retry_line().as_deref(), Some("Retrying: Overloaded"));
        thread.stop_turn(cx);
        assert_eq!(thread.retry_line(), None);
    });
}
