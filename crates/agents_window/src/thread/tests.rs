#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 5789 lines")
)]
use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use child_sessions::ChildState;
use gpui::TestAppContext;
use parking_lot::Mutex;
use serde_json::json;

fn config_options(model: &str) -> Value {
    json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": model,
            "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "claude-sonnet-4.5", "name": "Claude Sonnet 4.5"},
            ],
        },
        {
            "id": "autopilot",
            "name": "Autopilot",
            "type": "select",
            "currentValue": "on",
            "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}],
        },
    ])
}

/// Answers the session setup the way Kiro and omp do, and hands prompts to
/// `on_prompt`.
fn agent(
    on_prompt: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({
                        "sessionId": "session-1",
                        "configOptions": config_options("auto"),
                        "modes": {
                            "currentModeId": "default",
                            "availableModes": [
                                {"id": "default", "name": "Default"},
                                {"id": "plan", "name": "Plan"},
                            ],
                        },
                    }),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "compact", "description": "Summarize the conversation"},
                        {"name": "model", "description": "Pick a model", "input": {"hint": "model id"}},
                    ]}),
                );
            }
            Some("session/set_config_option") => {
                let value = message["params"]["value"].as_str().unwrap_or("auto");
                if value == "broken" {
                    agent.fail(id, "unknown model");
                } else {
                    agent.respond(id, json!({"configOptions": config_options(value)}));
                }
            }
            Some("session/set_mode") => agent.respond(id, json!({})),
            Some("session/prompt") => on_prompt(message, agent),
            _ => {}
        }
    }))
}

fn start(
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    model: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    start_harness(Harness::KiroCli, launcher, prompt, model, cx)
}

fn start_harness(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    model: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: model.map(SharedString::from),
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

fn summary(thread: &AgentThread) -> Vec<String> {
    thread
        .entries
        .iter()
        .map(|entry| match entry {
            ThreadEntry::User { text } => format!("user: {text}"),
            ThreadEntry::Assistant { text, .. } => format!("agent: {text}"),
            ThreadEntry::Thought { text, duration, .. } => {
                format!("thought: {text} (done: {})", duration.is_some())
            }
            ThreadEntry::Tool(tool) => format!(
                "tool: {} {:?} {:?} diffs={}",
                tool.title,
                tool.kind,
                tool.status,
                tool.diffs.len()
            ),
            ThreadEntry::Notice { text, kind } => {
                format!("notice: {text} (error: {})", kind.is_error())
            }
            ThreadEntry::TurnEnd(stats) => format!(
                "turn: in={:?} out={:?} cost={:?}",
                stats.input_tokens, stats.output_tokens, stats.cost
            ),
            ThreadEntry::Subagent(id) => format!("subagent: {id}"),
        })
        .collect()
}

fn streaming_turn(message: &Value, agent: &FakeAgentHandle) {
    let text = message["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Reading "}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "the code"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-1", "title": "Edit currency.ts",
            "kind": "edit", "status": "in_progress",
            "locations": [{"path": "/code/app/currency.ts"}]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-1", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/currency.ts",
                "oldText": "a\nb\n", "newText": "a\nc\nd\n"}]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read", "priority": "high", "status": "completed"},
            {"content": "Edit", "priority": "high", "status": "in_progress"},
        ]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done: "}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "usage_update", "used": 40000, "size": 200000}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_info_update", "title": "Invoice currency"}),
    );
    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
}

#[gpui::test]
async fn an_agent_process_is_started_in_the_background(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let _thread = start(&launcher, None, None, cx);
    assert!(
        launcher.launched.lock().is_empty(),
        "starting a thread does not make the process on the foreground"
    );
    cx.run_until_parked();
    assert_eq!(launcher.launched.lock().len(), 1);
}

#[gpui::test]
async fn a_turn_streams_into_the_thread(cx: &mut TestAppContext) {
    let launcher = agent(streaming_turn);
    let thread = start(&launcher, Some("use each customer's currency"), None, cx);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.title, "Invoice currency");
        assert_eq!(
            summary(thread),
            [
                "user: use each customer's currency",
                "thought: Reading the code (done: true)",
                "tool: Edit currency.ts Edit Completed diffs=1",
                "agent: Done: use each customer's currency",
            ]
        );
        assert_eq!(
            thread.plan,
            [
                PlanItem {
                    content: "Read".into(),
                    status: schema::PlanEntryStatus::Completed,
                },
                PlanItem {
                    content: "Edit".into(),
                    status: schema::PlanEntryStatus::InProgress,
                },
            ]
        );
        assert_eq!(thread.context.as_ref().map(ContextUsage::percent), Some(20));
        let changed = thread.changed_files();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].line_counts(), (2, 1));
        // Kiro's terminal commands follow the ones the agent lists.
        assert_eq!(
            thread
                .commands
                .iter()
                .take(2)
                .map(|command| command.name.to_string())
                .collect::<Vec<_>>(),
            ["compact", "model"]
        );
        assert_eq!(thread.commands[1].hint.as_deref(), Some("model id"));
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.current_name(), "Auto");
        let mode = thread.option(OptionCategory::Mode).expect("a mode option");
        assert_eq!(mode.source, OptionSource::LegacyMode);
        assert_eq!(mode.choices.len(), 2);
    });
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new", "session/prompt"]
    );
    let (command, directory) = launcher.launched.lock()[0].clone();
    assert_eq!(command.program, PathBuf::from("kiro-cli"));
    assert_eq!(directory, PathBuf::from("/code/app"));
}

#[gpui::test]
async fn the_chosen_model_is_set_before_the_first_prompt(cx: &mut TestAppContext) {
    let launcher =
        agent(|message, agent| agent.respond(&message["id"], json!({"stopReason": "end_turn"})));
    let thread = start(&launcher, Some("hi"), Some("claude-sonnet-4.5"), cx);
    cx.run_until_parked();

    assert_eq!(
        launcher.agent().received_methods(),
        [
            "initialize",
            "session/new",
            "session/set_config_option",
            "session/prompt"
        ]
    );
    thread.read_with(cx, |thread, _| {
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.current, "claude-sonnet-4.5");
        assert_eq!(model.current_name(), "Claude Sonnet 4.5");
    });
}

#[gpui::test]
async fn approvals_pause_the_turn_until_answered(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.ask(
            "permission-1",
            "session/request_permission",
            json!({
                "sessionId": "session-1",
                "toolCall": {"toolCallId": "run-1", "title": "pnpm test", "kind": "execute", "status": "pending"},
                "options": [
                    {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                    {"optionId": "deny", "name": "Reject", "kind": "reject_once"},
                ],
            }),
        );
        // The turn ends once the client answers, which the script sees as a
        // message without a method.
        let _ = message;
    });
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.approves_all_tools = false;
        thread.send("run the tests".into(), cx);
    });
    cx.run_until_parked();

    let request_id = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        assert_eq!(thread.permissions.len(), 1);
        assert_eq!(thread.permissions[0].title, "pnpm test");
        assert_eq!(
            summary(thread),
            [
                "user: run the tests",
                "tool: pnpm test Execute Pending diffs=0"
            ]
        );
        thread.permissions[0].request_id.clone()
    });
    thread.update(cx, |thread, cx| {
        thread.answer_permission(&request_id, Some("allow".into()), cx)
    });
    cx.run_until_parked();

    let answer = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| message["id"] == "permission-1")
        .cloned()
        .expect("the approval was answered");
    assert_eq!(
        answer["result"]["outcome"],
        json!({"outcome": "selected", "optionId": "allow"})
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.permissions.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });

    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/cancel")
    );
}

#[gpui::test]
async fn cancelling_while_starting_closes_the_thread_without_sending(cx: &mut TestAppContext) {
    let pending_session = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let pending_session = pending_session.clone();
        move |message, agent| match method(message) {
            Some("initialize") => agent.respond(&message["id"], json!({"protocolVersion": 1})),
            Some("session/new") => *pending_session.lock() = Some(message["id"].clone()),
            _ => {}
        }
    }));
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting);
        assert!(thread.session_id().is_none());
    });

    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(thread.session_id().is_none());
        assert!(thread.opening_prompt.is_none());
    });

    if let Some(session_new) = pending_session.lock().take() {
        launcher
            .agent()
            .respond(&session_new, json!({"sessionId": "session-1"}));
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(thread.session_id().is_none());
    });
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the queued prompt is not sent"
    );
}

#[gpui::test]
async fn messages_sent_during_a_turn_wait_for_it(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent({
        let pending_turn = pending_turn.clone();
        move |message, _| {
            *pending_turn.lock() = Some(message["id"].clone());
        }
    });
    // Kiro hands such messages to the running turn instead.
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    thread.update(cx, |thread, cx| thread.send("third".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .iter()
            .filter(|method| *method == "session/prompt")
            .count(),
        1
    );

    let first_turn = pending_turn.lock().take().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();

    let prompts = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .map(|message| message["params"]["prompt"][0]["text"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        prompts,
        [json!("first"), json!("second")],
        "each message gets a turn of its own"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first", "user: second"]);
        assert_eq!(queued_texts(thread), ["third"]);
    });

    let second_turn = pending_turn.lock().take().expect("the second turn runs");
    launcher
        .agent()
        .respond(&second_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 3);
    thread.read_with(cx, |thread, _| {
        assert!(thread.queue().is_empty());
        assert_eq!(
            summary(thread),
            ["user: first", "user: second", "user: third"]
        );
    });
}

#[gpui::test]
async fn messages_sent_while_a_session_starts_keep_their_order(cx: &mut TestAppContext) {
    let pending_session = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let pending_session = pending_session.clone();
        move |message, agent| match method(message) {
            Some("initialize") => agent.respond(
                &message["id"],
                json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
            ),
            Some("session/new") => *pending_session.lock() = Some(message["id"].clone()),
            Some("_session/steering") => {
                agent.respond(&message["id"], json!({"outcome": "injected"}))
            }
            _ => {}
        }
    }));
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("one".into(), cx);
        thread.send("two".into(), cx);
    });
    cx.run_until_parked();
    let session_new = pending_session.lock().clone().expect("a session starts");
    launcher
        .agent()
        .respond(&session_new, json!({"sessionId": "session-1"}));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    thread.update(cx, |thread, cx| {
        thread.send("three".into(), cx);
        thread.send("four".into(), cx);
    });
    cx.run_until_parked();
    assert!(
        requests(&launcher, "_session/steering").is_empty(),
        "messages behind the waiting one do not join the turn"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: one"]);
    });

    for expected in 0..4 {
        let prompts = requests(&launcher, "session/prompt");
        assert_eq!(prompts.len(), expected + 1);
        launcher
            .agent()
            .respond(&prompts[expected]["id"], json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            summary(thread),
            ["user: one", "user: two", "user: three", "user: four"]
        );
    });
}

#[gpui::test]
async fn options_change_through_the_agent_and_roll_back_on_failure(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-sonnet-4.5".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.clone()),
            Some("claude-sonnet-4.5".into())
        );
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "broken".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.clone()),
            Some("claude-sonnet-4.5".into())
        );
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice {
                kind: crate::thread::NoticeKind::Error,
                ..
            })
        ));
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "plan".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/set_mode")
    );
}

#[gpui::test]
async fn an_agent_that_exits_closes_the_thread(cx: &mut TestAppContext) {
    let launcher = agent(|_, agent| agent.exit());
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(!thread.status.is_running());
    });
}

pub(super) fn queued_texts(thread: &AgentThread) -> Vec<String> {
    thread
        .queue()
        .iter()
        .map(|queued| queued.message.text.to_string())
        .collect()
}

/// Starts a turn that leaves a thought open, a subagent running, and a
/// permission and a form waiting on the user.
fn agent_waiting_on_everything() -> Arc<FakeLauncher> {
    agent(|_, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "pondering"}}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                "capabilities": {"cancel": {}}, "state": {"state": "running"}}),
        );
        agent.ask(
            "permission-1",
            "session/request_permission",
            json!({
                "sessionId": "session-1",
                "toolCall": {"toolCallId": "run-1", "title": "pnpm test", "kind": "execute", "status": "pending"},
                "options": [{"optionId": "allow", "name": "Allow once", "kind": "allow_once"}],
            }),
        );
        agent.ask(
            "form-1",
            "elicitation/create",
            json!({"mode": "form", "sessionId": "session-1", "message": "Pick one",
                "requestedSchema": {"type": "object", "properties": {"value": {"type": "string",
                    "enum": ["a", "b"]}}, "required": ["value"]}}),
        );
    })
}

#[gpui::test]
async fn an_agent_that_exits_drops_what_waits_on_it(cx: &mut TestAppContext) {
    let launcher = agent_waiting_on_everything();
    let thread = start_harness(Harness::Codex, &launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("and then this".into(), cx));
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        assert_eq!(thread.permissions.len(), 1);
        assert_eq!(thread.elicitations.len(), 1);
        assert_eq!(queued_texts(thread), ["and then this"]);
        assert!(!thread.queue().is_paused());
        let child = thread
            .children
            .get("child-1")
            .map(|child| (child.state, child.can_cancel));
        assert_eq!(child, Some((ChildState::Running, true)));
        assert!(
            thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Thought { .. }))
        );
    });

    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(thread.status, ThreadStatus::Closed(_)),
            "{:?}",
            thread.status
        );
        assert!(thread.permissions.is_empty());
        assert!(thread.elicitations.is_empty());
        assert_eq!(queued_texts(thread), ["and then this"], "it was not sent");
        assert!(thread.queue().is_paused());
        let child = thread
            .children
            .get("child-1")
            .map(|child| (child.state, child.can_cancel));
        assert_eq!(child, Some((ChildState::Unknown, false)));
        assert!(!thread.children.any_running());
        assert!(
            thread
                .entries
                .iter()
                .all(|entry| !matches!(entry, ThreadEntry::Thought { duration: None, .. })),
            "the open thought is closed"
        );
    });
}

#[gpui::test]
async fn subagent_durations_follow_the_executor_clock(cx: &mut TestAppContext) {
    let launcher = agent(|_, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                "state": {"state": "running"}}),
        );
    });
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(42));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.children.get("child-1").map(|child| child.duration),
            Some(Some(Duration::from_secs(42)))
        );
    });
}

#[gpui::test]
async fn an_agent_that_fails_to_start_reports_why(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        if method(message) == Some("initialize") {
            agent.fail(&message["id"], "Not logged in. Run kiro-cli login.");
        }
    }));
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| match &thread.status {
        ThreadStatus::Failed(reason) => assert!(reason.contains("kiro-cli login"), "{reason}"),
        other => panic!("expected a failure, got {other:?}"),
    });
}

/// Answers the way omp does: a `provider/id` model option, usage updates
/// with the session's cost, turn usage in the prompt response, and its
/// `_omp/usage` extension with subscription reports.
fn omp_agent(
    on_prompt: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new" | "session/load") => agent.respond(id, omp_session()),
            Some("_omp/usage") => agent.respond(
                id,
                json!({"reports": [{
                    "provider": "openai-codex",
                    "limits": [{
                        "id": "codex:5h",
                        "scope": {"provider": "openai-codex", "windowId": "5h"},
                        "amount": {"usedFraction": 0.09, "unit": "percent"},
                    }],
                }]}),
            ),
            Some("session/prompt") => on_prompt(message, agent),
            _ => {}
        }
    }))
}

fn omp_session() -> Value {
    json!({
        "sessionId": "session-1",
        "configOptions": [{
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "openai-codex/gpt-6.3-astra",
            "options": [
                {"value": "openai-codex/gpt-6.3-astra", "name": "GPT-6.3 Astra"},
                {"value": "anthropic/claude-opus-4-5", "name": "Claude Opus 4.5"},
            ],
        }],
    })
}

#[gpui::test]
async fn edits_sent_as_excerpts_add_up_instead_of_being_compared(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let path = "/code/app/long.txt";
    for (tool, old_text, new_text) in [
        ("edit-1", "line 5\n", "five\n"),
        ("edit-2", "line 50\n", "fifty\n"),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "completed", path, Some(old_text), new_text),
        );
        cx.run_until_parked();
    }
    for (tool, status, path) in [
        ("edit-3", "pending", path),
        ("plan", "completed", "/home/me/.claude/plans/fix.md"),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(tool, status, path, Some("old\n"), "new\nnew\n"),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.changed_file_count(),
            1,
            "Claude's own plan is no change of the project"
        );
        let changed = &thread.changed_diffs()[0];
        assert_eq!(changed.state, DiffState::Ready);
        assert_eq!(
            (changed.added, changed.removed),
            (2, 2),
            "an edit that waits for an answer has changed nothing yet"
        );
        let texts = changed
            .lines
            .iter()
            .filter_map(|line| match line {
                DiffLine::Added(text) => Some(format!("+{text}")),
                DiffLine::Removed(text) => Some(format!("-{text}")),
                DiffLine::Hunk(_) | DiffLine::Context(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(texts, ["-line 5", "+five", "-line 50", "+fifty"]);
    });
}

#[test]
fn excerpts_combined_one_by_one_come_to_the_same_as_all_at_once() {
    let edits = [
        (Some("one\n"), "1\n"),
        (Some("two\n"), "2\n2b\n"),
        (Some("2b\n"), "two b\n"),
        (Some("not there\n"), "x\n"),
        (Some("0\n1\n"), "zero\n1\n"),
        (Some("two b\n"), ""),
        (None, "new\n"),
        (Some("new\nmore\n"), "newer\n"),
        (Some("x\n"), "y\ny\n"),
        (Some("y\n"), "z\n"),
    ]
    .map(|(old_text, new_text)| {
        ComputedDiff::new(FileDiff {
            path: "/code/app/main.rs".into(),
            old_text: old_text.map(str::to_owned),
            new_text: new_text.to_owned(),
        })
    });
    let edits = edits.iter().collect::<Vec<_>>();
    for known in 1..=edits.len() {
        let source = ChangedFileSource {
            edits: edits[..known]
                .iter()
                .map(|edit| edit.file.clone())
                .collect(),
            writes: known,
            waits_for_edits: false,
            excerpts: combined_excerpts(&edits[..known], None)
                .into_iter()
                .map(|(edit, file)| SourceExcerpt {
                    edit,
                    combined: file.map(|file| ComputedDiff::new(Arc::unwrap_or_clone(file))),
                    shown: None,
                })
                .collect(),
        };
        for all in known..=edits.len() {
            let whole = combined_excerpts(&edits[..all], None);
            assert!(whole.iter().any(|(_, file)| file.is_some()) || all < 3);
            assert_eq!(
                combined_excerpts(&edits[..all], Some(&source)),
                whole,
                "{all} edits, going on after {known}"
            );
        }
    }
}

#[test]
fn a_fence_around_a_whole_output_is_left_out() {
    assert_eq!(without_code_fence("```\none\ntwo\n```"), "one\ntwo");
    assert_eq!(without_code_fence("```rust\nfn a() {}\n```\n"), "fn a() {}");
    assert_eq!(without_code_fence("```\n```"), "");
    for text in [
        "plain",
        "```",
        "a\n```\nb\n```",
        "```\na\n```\nb\n```\nc\n```",
    ] {
        assert_eq!(without_code_fence(text), text);
    }
}

#[gpui::test]
async fn files_omp_writes_count_as_changed(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        for (id, path, resolved) in [
            ("one", "notes.md", "/code/app/notes.md"),
            ("two", "local://plan.md", "/home/.omp/plan.md"),
        ] {
            agent.update(
                "session-1",
                json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "write",
                    "title": "Write", "kind": "edit", "status": "pending",
                    "rawInput": {"path": path, "content": "one\ntwo\n"}}),
            );
            agent.update(
                "session-1",
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id,
                    "status": "completed",
                    "rawOutput": {"content": [{"type": "text", "text": "Successfully wrote"}],
                        "details": {"resolvedPath": resolved, "flintBefore": null}}}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_harness(Harness::Omp, &launcher, Some("write notes"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let changed = thread
            .changed_files()
            .iter()
            .map(|file| (file.path.clone(), file.new_text.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            changed,
            [(
                PathBuf::from("/code/app/notes.md"),
                "one\ntwo\n".to_string()
            )],
            "omp's own notes are no files of the project"
        );
    });
}

#[gpui::test]
async fn omp_reports_cost_turn_usage_and_subscription(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "usage_update", "used": 21000, "size": 272000,
                "cost": {"amount": 0.21, "currency": "USD"}}),
        );
        agent.respond(
            &message["id"],
            json!({"stopReason": "end_turn", "usage": {
                "inputTokens": 18000, "outputTokens": 70, "cachedReadTokens": 18000,
                "totalTokens": 18070,
            }}),
        );
    });
    let thread = start_harness(Harness::Omp, &launcher, Some("explore"), None, cx);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.model_route(),
            Some(("openai-codex", "gpt-6.3-astra"))
        );
        assert_eq!(
            thread.cost,
            Some(SessionCost {
                amount: 0.21,
                currency: "USD".into(),
            })
        );
        assert_eq!(
            thread.context,
            Some(ContextUsage {
                used: 21000,
                size: 272000,
            })
        );
        let turn = thread.last_turn.clone().expect("the turn's numbers");
        assert_eq!(turn.input_tokens, Some(18000));
        assert_eq!(turn.output_tokens, Some(70));
        assert_eq!(turn.cached_read_tokens, Some(18000));
        assert_eq!(turn.cost, Some(0.21));
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::TurnEnd(_))
        ));
        let quota = crate::usage::omp_quota(
            thread.quota_reports.as_ref().expect("omp's reports"),
            "openai-codex",
            "gpt-6.3-astra",
            chrono::Utc::now(),
        )
        .expect("a quota for the model's provider");
        assert_eq!(quota.windows.len(), 1);
    });
    let methods = launcher.agent().received_methods();
    assert!(
        methods.iter().any(|method| method == "_omp/usage"),
        "{methods:?}"
    );

    let restored_launcher = omp_agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "usage_update", "used": 21000, "size": 272000,
                "cost": {"amount": 0.21, "currency": "USD"}}),
        );
        agent.respond(
            &message["id"],
            json!({"stopReason": "end_turn", "usage": {
                "inputTokens": 18000, "outputTokens": 70, "cachedReadTokens": 18000,
                "totalTokens": 18070,
            }}),
        );
    });
    let restored = cx.new(|cx| {
        AgentThread::restore(
            StartOptions {
                harness: Harness::Omp,
                command: AgentCommand {
                    program: PathBuf::from("omp"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            PastSession {
                id: "session-1".into(),
                cwd: PathBuf::from("/code/app"),
                title: Some("explore".into()),
                updated_at: None,
            },
            restored_launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    restored.update(cx, |thread, cx| thread.send("explore again".into(), cx));
    cx.run_until_parked();
    restored.read_with(cx, |thread, _| {
        assert_eq!(
            thread.cost,
            Some(SessionCost {
                amount: 0.21,
                currency: "USD".into(),
            })
        );
        let turn = thread.last_turn.clone().expect("the turn's numbers");
        assert_eq!(turn.input_tokens, Some(18000));
        assert_eq!(turn.cost, None);
    });
}

#[gpui::test]
async fn an_omp_loop_pauses_after_a_failed_turn(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.fail(&message["id"], "overloaded");
        }
    });
    let thread = start_harness(Harness::Omp, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/loop 2 go".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.scheduling.loop_paused);
        assert_eq!(
            thread.omp.scheduling.loop_status().as_deref(),
            Some("Loop paused · 2 of 2 iterations remaining")
        );
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn only_omp_is_asked_for_its_usage_extension(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
    });
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.quota_reports.is_none());
        assert!(thread.last_turn.is_none(), "no usage, no turn line");
    });
    assert!(
        !launcher
            .agent()
            .received_methods()
            .iter()
            .any(|method| method == "_omp/usage")
    );
}

#[gpui::test]
async fn omp_task_tools_show_their_subagents(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": "task-1", "title": "Explore",
                "kind": "other", "status": "in_progress"}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "task-1",
                "rawOutput": {"content": [], "details": {"results": [], "totalDurationMs": 0,
                    "progress": [
                        {"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                            "task": "Map the repo", "description": "Map the repository layout",
                            "currentTool": "read", "currentToolIntent": "Reading package.json",
                            "recentTools": [{"tool": "glob", "args": "**/*.json", "intent": "Finding manifests", "endMs": 1}],
                            "recentOutput": [], "toolCount": 3, "requests": 2, "tokens": 18000,
                            "contextTokens": 9000, "contextWindow": 200000, "cost": 0.03,
                            "durationMs": 4000, "resolvedModel": "anthropic/claude-haiku-4-5"},
                        {"index": 1, "id": "1-Review", "agent": "reviewer", "status": "pending",
                            "task": "Review the diff", "recentTools": [], "recentOutput": [],
                            "toolCount": 0, "requests": 0, "tokens": 0, "cost": 0, "durationMs": 0},
                    ]}}}),
        );
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_harness(Harness::Omp, &launcher, Some("explore"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let subagents = thread.tool("task-1").expect("the task tool").subagents();
        assert_eq!(subagents.len(), 2);
        assert_eq!(subagents[0].agent, "scout");
        assert_eq!(subagents[0].task, "Map the repository layout");
        assert_eq!(subagents[0].status, SubagentStatus::Running);
        assert_eq!(
            subagents[0].activity.as_deref(),
            Some("Reading package.json")
        );
        assert_eq!(subagents[0].recent_tools, ["Finding manifests"]);
        assert_eq!(subagents[0].tool_count, 3);
        assert_eq!(subagents[0].tokens, 18000);
        assert_eq!(
            subagents[0].context.as_ref().map(ContextUsage::percent),
            Some(4)
        );
        assert_eq!(subagents[1].status, SubagentStatus::Pending);
    });
}

#[test]
fn finished_subagents_take_their_results() {
    let tool = ToolEntry {
        id: "task-1".into(),
        title: "Explore".into(),
        kind: ToolKind::Other,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_input: None,
        tool_name: None,
        raw_output: Some(json!({"details": {
            "progress": [{"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                "task": "Map", "toolCount": 3, "tokens": 100}],
            "results": [
                {"index": 0, "id": "0-Scout", "agent": "scout", "task": "Map", "exitCode": 0,
                    "output": "## Layout\n- apps/", "tokens": 2000, "durationMs": 9000},
                {"index": 1, "id": "1-Fix", "agent": "fixer", "task": "Fix", "exitCode": 1,
                    "output": "", "error": "tests failed", "tokens": 10, "durationMs": 100},
                {"index": 2, "id": "2-Stop", "agent": "fixer", "task": "Stop", "exitCode": 0,
                    "output": "", "aborted": true, "tokens": 0, "durationMs": 10},
            ],
        }})),
        ..crate::tests::simple_tool()
    };
    let subagents = tool.subagents();
    assert_eq!(
        subagents
            .iter()
            .map(|subagent| (subagent.agent.to_string(), subagent.status))
            .collect::<Vec<_>>(),
        [
            ("scout".to_string(), SubagentStatus::Completed),
            ("fixer".to_string(), SubagentStatus::Failed),
            ("fixer".to_string(), SubagentStatus::Aborted),
        ]
    );
    assert_eq!(subagents[0].output.as_deref(), Some("## Layout\n- apps/"));
    assert_eq!(subagents[0].tokens, 2000);
    assert_eq!(subagents[0].tool_count, 3);
    assert_eq!(subagents[1].output.as_deref(), Some("tests failed"));
    assert!(
        ToolEntry {
            raw_output: Some(json!({"content": "plain"})),
            ..tool
        }
        .subagents()
        .is_empty()
    );
}

#[gpui::test]
async fn sessions_are_named_by_the_agent_or_the_first_message(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if message["params"]["prompt"][0]["text"] == "second" {
            agent.update(
                "session-1",
                json!({"sessionUpdate": "session_info_update", "title": "Explore the repo"}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, UNTITLED));

    thread.update(cx, |thread, cx| {
        thread.send("\n how do I run it?\nlocally".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, "how do I run it?"));

    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, "Explore the repo"));
}

#[gpui::test]
async fn an_empty_todo_list_clears_the_plan(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read", "priority": "high", "status": "completed"},
            ]}),
        );
        agent.update("session-1", json!({"sessionUpdate": "plan", "entries": []}));
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, Some("go"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.plan.is_empty()));
}

/// An agent whose `initialize` and `session/new` answers are given, and that
/// hands every other request to `on_request`.
pub(super) fn scripted_agent(
    initialize: Value,
    session: Value,
    on_request: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, initialize.clone()),
            Some("session/new") => agent.respond(id, session.clone()),
            _ => on_request(message, agent),
        }
    }))
}

fn requests(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .cloned()
        .collect()
}

fn command_names(thread: &AgentThread) -> Vec<String> {
    thread
        .commands
        .iter()
        .map(|command| command.name.to_string())
        .collect()
}

#[gpui::test]
async fn flint_offers_to_show_notices(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let _thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let initialize = requests(&launcher, "initialize");
    let capabilities = &initialize[0]["params"]["clientCapabilities"];
    assert_eq!(capabilities["session"]["notices"], json!({}));
    assert_eq!(capabilities["fs"]["readTextFile"], json!(false));
    assert!(
        capabilities
            .get("terminal")
            .is_none_or(|terminal| terminal == false)
    );
}

#[gpui::test]
async fn tool_output_streams_from_terminal_meta_once(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1"}),
        |message, agent| {
            if method(message) == Some("session/prompt") {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "cmd", "title": "Run",
                        "kind": "execute", "status": "in_progress"}),
                );
                for delta in ["one\n", "two\n"] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "cmd",
                            "_meta": {"terminal_output_delta": {"data": delta, "terminal_id": "cmd"}}}),
                    );
                }
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "cmd",
                        "status": "completed",
                        "content": [{"type": "content",
                            "content": {"type": "text", "text": "one\ntwo\n"}}],
                        "_meta": {"terminal_exit": {"exit_code": 0, "signal": null, "terminal_id": "cmd"}}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "snap", "title": "Snap",
                        "kind": "execute", "status": "in_progress"}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "snap",
                        "_meta": {"terminal_output": {"data": "hello\n", "terminal_id": "snap"}}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "snap",
                        "_meta": {"terminal_output_delta": {"data": "world\n", "terminal_id": "snap"}}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "snap",
                        "status": "completed",
                        "content": [{"type": "terminal", "terminalId": "snap"}]}),
                );
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
        },
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("run"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.tool("cmd").and_then(|tool| tool.output.as_deref()),
            Some("one\ntwo\n")
        );
        assert_eq!(
            thread.tool("snap").and_then(|tool| tool.output.as_deref()),
            Some("hello\nworld\n")
        );
    });
}

#[gpui::test]
async fn omp_models_are_grouped_by_provider(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_harness(Harness::Omp, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.source, OptionSource::ConfigOption);
        assert_eq!(
            model
                .choices
                .iter()
                .map(|choice| choice.group.as_deref())
                .collect::<Vec<_>>(),
            [Some("OpenAI (ChatGPT)"), Some("Anthropic")]
        );
    });
}

#[test]
fn only_routed_models_take_their_provider_as_group() {
    let choice = |value: &str, group: Option<&str>| OptionChoice {
        value: value.to_string().into(),
        name: value.to_string().into(),
        description: None,
        group: group.map(|group| group.to_string().into()),
    };
    let mixed = with_provider_groups(vec![
        choice("default", None),
        choice("vendor/advanced", None),
    ]);
    assert!(mixed.iter().all(|choice| choice.group.is_none()));
    let grouped_by_agent =
        with_provider_groups(vec![choice("a/b", Some("Fast")), choice("c/d", None)]);
    assert_eq!(grouped_by_agent[0].group.as_deref(), Some("Fast"));
    assert_eq!(grouped_by_agent[1].group, None);
    let broken = with_provider_groups(vec![choice("/id", None), choice("provider/", None)]);
    assert!(broken.iter().all(|choice| choice.group.is_none()));
}

#[gpui::test]
async fn grouped_choices_keep_the_agents_groups(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({
            "sessionId": "session-1",
            "configOptions": [{
                "id": "mode",
                "name": "Approval",
                "category": "mode",
                "type": "select",
                "currentValue": "auto",
                "options": [
                    {"group": "sandbox", "name": "Sandbox Modes", "options": [
                        {"value": "read-only", "name": "Read Only"},
                        {"value": "auto", "name": "Auto"},
                    ]},
                    {"group": "profiles", "name": "Permission Profiles", "options": [
                        {"value": "full", "name": "Full Access"},
                    ]},
                ],
            }],
        }),
        |_, _| {},
    );
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let mode = thread.option(OptionCategory::Mode).expect("a mode option");
        assert_eq!(mode.current_name(), "Auto");
        assert_eq!(
            mode.choices
                .iter()
                .map(|choice| (
                    choice.name.to_string(),
                    choice.group.as_deref().map(String::from)
                ))
                .collect::<Vec<_>>(),
            [
                ("Read Only".to_string(), Some("Sandbox Modes".to_string())),
                ("Auto".to_string(), Some("Sandbox Modes".to_string())),
                (
                    "Full Access".to_string(),
                    Some("Permission Profiles".to_string())
                ),
            ]
        );
    });
}

/// Answers the way Kiro does: models in the legacy `models` list, agents as
/// modes, and commands through its `_kiro.dev` extension.
fn kiro_agent(
    on_request: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true,
            "promptCapabilities": {"image": true, "audio": false, "embeddedContext": false}}}),
        json!({
            "sessionId": "session-1",
            "modes": {"currentModeId": "kiro_default", "availableModes": [
                {"id": "kiro_default", "name": "kiro_default"},
                {"id": "reviewer", "name": "reviewer", "description": "Reviews diffs"},
            ]},
            "models": {"currentModelId": "auto", "availableModels": [
                {"modelId": "auto", "name": "Auto", "description": "Picks for you"},
                {"modelId": "claude-sonnet-5", "name": "Claude Sonnet 5"},
                {"modelId": "claude-opus-5", "name": ""},
                {"name": "No id"},
            ]},
        }),
        on_request,
    )
}

#[gpui::test]
async fn kiro_models_come_from_its_legacy_list(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/set_model") => {
                if message["params"]["modelId"] == "claude-opus-5" {
                    agent.fail(id, "This model is not available on your plan");
                } else {
                    agent.respond(id, json!({}));
                }
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    });
    let thread = start(&launcher, Some("hi"), Some("Claude Sonnet 5"), cx);
    cx.run_until_parked();

    assert_eq!(
        launcher.agent().received_methods(),
        [
            "initialize",
            "session/new",
            "session/set_model",
            "session/prompt"
        ]
    );
    assert_eq!(
        requests(&launcher, "session/set_model")[0]["params"],
        json!({"sessionId": "session-1", "modelId": "claude-sonnet-5"})
    );
    thread.read_with(cx, |thread, _| {
        let model = thread.option(OptionCategory::Model).expect("Kiro's models");
        assert_eq!(model.source, OptionSource::LegacyModel);
        assert_eq!(model.current_name(), "Claude Sonnet 5");
        assert_eq!(
            model
                .choices
                .iter()
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>(),
            ["Auto", "Claude Sonnet 5", "claude-opus-5"],
            "a model without a name shows its id, and one without an id is left out"
        );
        assert_eq!(
            model.choices[0].description.as_deref(),
            Some("Picks for you")
        );
        let mode = thread.option(OptionCategory::Mode).expect("Kiro's agents");
        assert_eq!(mode.source, OptionSource::LegacyMode);
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-opus-5".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let model = thread.option(OptionCategory::Model).expect("Kiro's models");
        assert_eq!(
            model.current, "claude-sonnet-5",
            "the failed change is undone"
        );
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice { text, kind }) if kind.is_error() && text.contains("not available")
        ));
    });
}

#[test]
fn a_session_without_usable_legacy_models_has_none() {
    assert!(legacy_models(&json!({"sessionId": "s"})).is_none());
    assert!(
        legacy_models(&json!({"models": {"currentModelId": "a", "availableModels": []}})).is_none()
    );
    assert!(legacy_models(&json!({"models": {"availableModels": [{"modelId": "a"}]}})).is_none());
    assert!(
        legacy_models(&json!({"models": {"currentModelId": "a", "availableModels": "a"}}))
            .is_none()
    );
}

/// Config options where each model brings its own thinking levels, as
/// Claude Code's and Codex's do.
fn options_with_thinking(model: &str) -> Value {
    let levels = if model == "opus" {
        json!([{"value": "low", "name": "Low"}, {"value": "max", "name": "Max"}])
    } else {
        json!([{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}])
    };
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": model, "options": [
                {"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": levels},
    ])
}

#[gpui::test]
async fn the_start_model_brings_its_own_thinking_levels(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => agent.respond(
                    id,
                    json!({"configOptions": options_with_thinking(
                        message["params"]["value"].as_str().unwrap_or_default()
                    )}),
                ),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let thinking = thread.option(OptionCategory::Thinking).expect("effort");
        assert_eq!(
            thinking
                .choices
                .iter()
                .map(|choice| choice.value.to_string())
                .collect::<Vec<_>>(),
            ["low", "max"]
        );
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("opus".into())
        );
    });
}

#[gpui::test]
async fn a_start_model_the_agent_turns_down_is_undone(cx: &mut TestAppContext) {
    let launcher =
        agent(|message, agent| agent.respond(&message["id"], json!({"stopReason": "end_turn"})));
    let thread = start(&launcher, Some("hi"), Some("broken"), cx);
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/set_config_option").is_empty(),
        "a model the agent does not list is not asked for"
    );

    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => agent.fail(id, "opus is overloaded"),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let rejected = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    rejected.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("sonnet".into())
        );
        assert!(
            summary(thread)
                .iter()
                .any(|line| line.contains("choosing the model")
                    && line.contains("opus is overloaded")
                    && line.ends_with("(error: true)"))
        );
    });
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the prompt still runs"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("auto".into())
        );
    });
}

/// An agent that advertises steering and keeps its first turn open until
/// the test ends it.
fn steering_agent(
    outcome: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
    pending_turn: Arc<Mutex<Option<Value>>>,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}},
            "_meta": {"steering": {"supported": true}}}),
        json!({"sessionId": "session-1"}),
        move |message, agent| match method(message) {
            Some("session/prompt") => {
                let mut pending_turn = pending_turn.lock();
                if pending_turn.is_none() {
                    *pending_turn = Some(message["id"].clone());
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            }
            Some("_session/steering") => outcome(message, agent),
            _ => {}
        },
    )
}

#[gpui::test]
async fn messages_during_a_turn_join_it_when_the_agent_steers(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.respond(&message["id"], json!({"outcome": "injected"})),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("also check the tests".into(), cx)
    });
    cx.run_until_parked();

    let steers = requests(&launcher, "_session/steering");
    assert_eq!(steers.len(), 1);
    assert_eq!(
        steers[0]["params"],
        json!({
            "sessionId": "session-1",
            "prompt": [{"type": "text", "text": "also check the tests"}],
            "_meta": {"steering": {"idleBehavior": "promptRequired"}},
        })
    );
    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the steered message needs no turn of its own"
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.supports_steering);
        assert_eq!(
            summary(thread),
            ["user: first", "user: also check the tests"]
        );
    });
}

#[gpui::test]
async fn a_slow_steered_message_is_not_sent_again(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let pending_steer = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        {
            let pending_steer = pending_steer.clone();
            move |message, _| *pending_steer.lock() = Some(message["id"].clone())
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    cx.executor().advance_clock(Duration::from_secs(61));
    cx.run_until_parked();
    let steer = pending_steer.lock().clone().expect("the steer waits");
    launcher
        .agent()
        .respond(&steer, json!({"outcome": "injected"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first", "user: second"]);
        assert!(thread.queue().is_empty());
    });

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first", "user: second"]);
    });
}

#[gpui::test]
async fn a_steer_the_agent_turns_down_gets_its_own_turn(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| {
            agent.respond(
                &message["id"],
                json!({"outcome": "promptRequired", "reason": "noRunningTurn"}),
            )
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Codex, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "second");
    thread.read_with(cx, |thread, _| assert!(thread.supports_steering));
}

#[gpui::test]
async fn a_failing_steer_falls_back_to_waiting(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.fail(&message["id"], "Method not found"),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Omp, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.supports_steering, "it is not tried again");
    });
    thread.update(cx, |thread, cx| thread.send("third".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    let texts = prompts
        .iter()
        .map(|prompt| &prompt["params"]["prompt"][0]["text"])
        .collect::<Vec<_>>();
    assert_eq!(texts, ["first", "second", "third"]);
}

fn send_with_image(thread: &Entity<AgentThread>, text: &str, data: &str, cx: &mut TestAppContext) {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("base64");
    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes));
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image]);
        thread.send(text.to_string(), cx);
    });
    cx.run_until_parked();
}

fn text_block(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn image_block(data: &str) -> Value {
    json!({"type": "image", "data": data, "mimeType": "image/png"})
}

fn end_turn(
    launcher: &Arc<FakeLauncher>,
    pending_turn: &Mutex<Option<Value>>,
    cx: &mut TestAppContext,
) {
    let turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

fn prompt_blocks_sent(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    requests(launcher, name)
        .iter()
        .map(|request| request["params"]["prompt"].clone())
        .collect()
}

#[gpui::test]
async fn a_steered_image_is_sent_once_with_its_own_text(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.respond(&message["id"], json!({"outcome": "injected"})),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();

    send_with_image(&thread, "look at this", "c2hvdA==", cx);
    end_turn(&launcher, &pending_turn, cx);
    thread.update(cx, |thread, cx| thread.send("unrelated".into(), cx));
    cx.run_until_parked();

    assert_eq!(
        prompt_blocks_sent(&launcher, "_session/steering"),
        [json!([text_block("look at this"), image_block("c2hvdA==")])]
    );
    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [
            json!([text_block("first")]),
            json!([text_block("unrelated")])
        ]
    );
}

#[gpui::test]
async fn a_refused_steer_keeps_its_image_for_its_own_turn(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| {
            agent.respond(
                &message["id"],
                json!({"outcome": "promptRequired", "reason": "noRunningTurn"}),
            )
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Codex, &launcher, Some("first"), None, cx);
    cx.run_until_parked();

    send_with_image(&thread, "look at this", "c2hvdA==", cx);
    end_turn(&launcher, &pending_turn, cx);
    thread.update(cx, |thread, cx| thread.send("unrelated".into(), cx));
    cx.run_until_parked();

    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [
            json!([text_block("first")]),
            json!([text_block("look at this"), image_block("c2hvdA==")]),
            json!([text_block("unrelated")])
        ]
    );
}

#[gpui::test]
async fn queued_messages_keep_their_own_images(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.fail(&message["id"], "Method not found"),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Omp, &launcher, Some("first"), None, cx);
    cx.run_until_parked();

    send_with_image(&thread, "the header", "b25l", cx);
    send_with_image(&thread, "the footer", "dHdv", cx);
    end_turn(&launcher, &pending_turn, cx);

    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [
            json!([text_block("first")]),
            json!([text_block("the header"), image_block("b25l")]),
            json!([text_block("the footer"), image_block("dHdv")]),
        ]
    );
}

#[gpui::test]
async fn stopping_keeps_a_queued_message_and_its_image_unsent(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.fail(&message["id"], "Method not found"),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();

    send_with_image(&thread, "never mind", "c2hvdA==", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    end_turn(&launcher, &pending_turn, cx);

    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [json!([text_block("first")])]
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.queue().is_paused());
        assert_eq!(
            thread
                .queue()
                .iter()
                .map(|queued| queued.message.images.len())
                .collect::<Vec<_>>(),
            [1]
        );
    });
}

#[gpui::test]
async fn kiro_queues_an_image_follow_up_instead_of_steering_it(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent({
        let pending_turn = pending_turn.clone();
        move |message, agent| {
            let mut pending_turn = pending_turn.lock();
            if pending_turn.is_none() {
                *pending_turn = Some(message["id"].clone());
            } else {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
        }
    });
    let thread = start(&launcher, Some("first"), None, cx);
    cx.run_until_parked();

    send_with_image(&thread, "look at this", "c2hvdA==", cx);
    assert!(requests(&launcher, "_session/steer").is_empty());
    end_turn(&launcher, &pending_turn, cx);

    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [
            json!([text_block("first")]),
            json!([text_block("look at this"), image_block("c2hvdA==")])
        ]
    );
}

#[gpui::test]
async fn a_message_sent_while_a_new_conversation_starts_reaches_it_with_its_image(
    cx: &mut TestAppContext,
) {
    let pending_session = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let pending_session = pending_session.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {
                        "promptCapabilities": {"image": true}}}),
                ),
                Some("session/new") => {
                    let mut pending_session = pending_session.lock();
                    if pending_session.is_none() {
                        *pending_session = Some(Value::Null);
                        agent.respond(id, json!({"sessionId": "session-1"}));
                    } else {
                        *pending_session = Some(id.clone());
                    }
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        }
    }));
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();

    send_with_image(&thread, "look at this", "c2hvdA==", cx);
    let session_new = pending_session
        .lock()
        .clone()
        .expect("a session is starting");
    launcher
        .agent()
        .respond(&session_new, json!({"sessionId": "session-2"}));
    cx.run_until_parked();

    assert_eq!(
        prompt_blocks_sent(&launcher, "session/prompt"),
        [json!([text_block("look at this"), image_block("c2hvdA==")])]
    );
}

#[gpui::test]
async fn steering_needs_a_clear_yes_from_the_agent(cx: &mut TestAppContext) {
    for meta in [
        json!({"steering": {"supported": "true"}}),
        json!({"steering": true}),
        json!({"steering": null}),
        json!({"other": {"supported": true}}),
    ] {
        let launcher = scripted_agent(
            json!({"protocolVersion": 1, "_meta": meta}),
            json!({"sessionId": "session-1"}),
            |_, _| {},
        );
        let thread = start(&launcher, Some("first"), None, cx);
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.send("second".into(), cx));
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| assert!(!thread.supports_steering, "{meta}"));
        assert!(
            requests(&launcher, "_session/steering").is_empty(),
            "{meta}: the message waits for the turn"
        );
        assert_eq!(requests(&launcher, "session/prompt").len(), 1, "{meta}");
    }
}

fn diff_update(
    tool: &str,
    status: &str,
    path: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": tool, "status": status,
        "content": [{"type": "diff", "path": path, "oldText": old_text, "newText": new_text}]})
}

fn tool_diff(thread: &AgentThread, tool: &str) -> ComputedDiff {
    thread
        .tool(tool)
        .and_then(|tool| tool.diffs.first().cloned())
        .expect("the tool's diff")
}

#[gpui::test]
async fn a_line_edited_twice_is_counted_once(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let edits = [
        ("edit-1", "a\nline 5\nb\n", "a\nFIVE\nb\n"),
        ("edit-2", "x\nline 50\ny\n", "x\nFIFTY\ny\n"),
        ("edit-3", "a\nFIVE\nb\n", "a\nV\nb\n"),
    ];
    for (tool, old_text, new_text) in edits {
        launcher.agent().update(
            "session-1",
            diff_update(
                tool,
                "completed",
                "/code/app/a.ts",
                Some(old_text),
                new_text,
            ),
        );
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        let [diff] = thread.changed_diffs() else {
            panic!("one file changed");
        };
        assert_eq!((diff.added, diff.removed), (2, 2));
        assert_eq!(diff.state, DiffState::Ready);
        let added = diff
            .lines
            .iter()
            .filter_map(|line| match line {
                DiffLine::Added(text) => Some(text.as_str()),
                DiffLine::Hunk(_) | DiffLine::Context(_) | DiffLine::Removed(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(added, ["V", "FIFTY"]);
    });
}

#[gpui::test]
async fn a_larger_edit_takes_in_the_one_it_changes(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let edits = [
        ("edit-1", "first\n", "first\nsecond\n"),
        ("edit-2", "x\n", "x\ny\n"),
        (
            "edit-3",
            "head\nfirst\nsecond\ntail\n",
            "head\nfirst\nthird\ntail\n",
        ),
    ];
    for (tool, old_text, new_text) in edits {
        launcher.agent().update(
            "session-1",
            diff_update(
                tool,
                "completed",
                "/code/app/a.ts",
                Some(old_text),
                new_text,
            ),
        );
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        let [diff] = thread.changed_diffs() else {
            panic!("one file changed");
        };
        assert_eq!((diff.added, diff.removed), (2, 0));
    });
}

/// The lines of the only changed file, as a diff prints them, without the hunk headers.
fn changed_lines(thread: &AgentThread) -> Vec<String> {
    let [diff] = thread.changed_diffs() else {
        panic!("one file changed");
    };
    assert_eq!(diff.state, DiffState::Ready);
    diff.lines
        .iter()
        .filter_map(|line| match line {
            DiffLine::Hunk(_) => None,
            DiffLine::Context(text) => Some(format!(" {text}")),
            DiffLine::Added(text) => Some(format!("+{text}")),
            DiffLine::Removed(text) => Some(format!("-{text}")),
        })
        .collect()
}

#[gpui::test]
async fn edits_that_overlap_become_one_hunk(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let excerpt = |lines: Range<usize>, changed: &[(usize, &str)]| {
        lines
            .map(|number| {
                changed
                    .iter()
                    .find(|(changed, _)| *changed == number)
                    .map_or_else(|| format!("line {number}"), |(_, text)| text.to_string())
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    // Claude Code sends three lines around each change and no line break at the end.
    let edits = [
        (excerpt(7..14, &[]), excerpt(7..14, &[(10, "TEN")])),
        (excerpt(21..28, &[]), excerpt(21..28, &[(24, "LAST")])),
        (
            excerpt(9..16, &[(10, "TEN")]),
            excerpt(9..16, &[(10, "X"), (12, "Y")]),
        ),
        (
            excerpt(19..26, &[(24, "LAST")]),
            excerpt(19..26, &[(22, "Z"), (24, "LAST")]),
        ),
    ];
    for (index, (old_text, new_text)) in edits.iter().enumerate() {
        launcher.agent().update(
            "session-1",
            diff_update(
                &format!("edit-{index}"),
                "completed",
                "/code/app/a.ts",
                Some(old_text),
                new_text,
            ),
        );
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        let diff = &thread.changed_diffs()[0];
        assert_eq!((diff.added, diff.removed), (4, 4));
        assert_eq!(
            changed_lines(thread),
            [
                " line 7", " line 8", " line 9", "-line 10", "+X", " line 11", "-line 12", "+Y",
                " line 13", " line 14", " line 15", " line 19", " line 20", " line 21", "-line 22",
                "+Z", " line 23", "-line 24", "+LAST", " line 25", " line 26", " line 27",
            ]
        );
    });
}

/// `changes` of a file of 60 lines, each as where it starts and how many lines it removes and adds.
fn check_excerpts(
    changes: Vec<(usize, usize, usize)>,
) -> Result<(), proptest::test_runner::TestCaseError> {
    let first = (0..60)
        .map(|number| format!("line {number}"))
        .collect::<Vec<_>>();
    let mut lines = first.clone();
    let mut edits = Vec::new();
    for (index, (start, removed, added)) in changes.into_iter().enumerate() {
        let start = start.min(lines.len());
        let end = (start + removed).min(lines.len());
        let shown = |lines: &[String], end: usize| {
            lines[start.saturating_sub(3)..(end + 3).min(lines.len())].join("\n")
        };
        let old_text = shown(&lines, end);
        lines.splice(
            start..end,
            (0..added).map(|line| format!("edit {index} line {line}")),
        );
        let new_text = shown(&lines, start + added);
        if old_text != new_text {
            edits.push(ComputedDiff::new(file_diff(Some(&old_text), &new_text)));
        }
    }
    let combined = combined_excerpts(&edits.iter().collect::<Vec<_>>(), None);
    let counts = combined
        .iter()
        .map(|(edit, file)| match file {
            Some(file) => file.line_counts(),
            None => edits[*edit].file.line_counts(),
        })
        .fold((0, 0), |total, counts| {
            (total.0 + counts.0, total.1 + counts.1)
        });
    let whole = file_diff(Some(&first.join("\n")), &lines.join("\n"));
    proptest::prop_assert_eq!(counts, whole.line_counts());
    let shown = combined.iter().flat_map(|(edit, file)| match file {
        Some(file) => file.new_text.lines(),
        None => edits[*edit].file.new_text.lines(),
    });
    for line in shown {
        proptest::prop_assert!(
            lines.iter().any(|present| present == line),
            "{} is gone",
            line
        );
    }
    Ok(())
}

proptest::proptest! {
    #[test]
    fn excerpts_add_up_to_the_difference_of_the_whole_file(
        changes in proptest::collection::vec((0usize..60, 0usize..4, 0usize..4), 1..12),
    ) {
        check_excerpts(changes)?;
    }
}

#[test]
fn an_excerpt_does_not_keep_context_that_a_later_edit_removed() {
    for changes in [
        vec![(53, 1, 2), (58, 3, 0), (0, 1, 0), (53, 2, 0)],
        vec![(5, 0, 1), (0, 2, 0), (0, 1, 0)],
        vec![(5, 0, 1), (0, 2, 0), (2, 3, 0)],
        vec![(53, 1, 0), (56, 3, 0), (54, 0, 1), (52, 2, 0)],
    ] {
        check_excerpts(changes).expect("the excerpts add up");
    }
}

#[test]
fn only_an_edit_whose_text_is_the_commit_is_committed() {
    let path = PathBuf::from("/code/app/a.rs");
    let file = |old_text: Option<&str>, new_text: &str| UncommittedFile {
        path: path.clone(),
        edits: vec![Arc::new(FileDiff {
            path: path.clone(),
            old_text: old_text.map(str::to_string),
            new_text: new_text.to_string(),
        })],
        written: Vec::new(),
        taken_back_after: None,
    };
    assert!(
        file(None, "one\n").committed_in("one\ntwo\n").is_none(),
        "a shorter whole file is not the commit"
    );
    assert!(file(None, "one\n").committed_in("one\n").is_some());
    assert!(
        file(None, "\tone\n").committed_in("  one\n").is_some(),
        "the form Claude Code shows counts as well"
    );
    assert!(
        file(Some(""), "one\n").committed_in("one\n").is_none(),
        "an empty old text says nothing about what is committed"
    );
}

#[gpui::test]
async fn a_file_written_again_shows_only_its_last_text(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    // A conversation that was loaded again has no old text of a written file.
    for (tool, old_text, new_text, expected) in [
        ("write-1", None, "a\nb\n", ["+a", "+b"].as_slice()),
        ("write-2", None, "a\nc\n", ["+a", "+c"].as_slice()),
        ("edit", Some("c\n"), "d\ne\n", ["+a", "+d", "+e"].as_slice()),
        ("write-3", None, "f\n", ["+f"].as_slice()),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "completed", "/code/app/a.ts", old_text, new_text),
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(changed_lines(thread), expected, "after {tool}");
        });
    }
}

#[gpui::test]
async fn a_file_that_is_as_it_was_leaves_the_changes(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    let update = |tool: &str, path: &str, old_text: Option<&str>, new_text: &str| {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "completed", path, old_text, new_text),
        );
    };
    let paths = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            thread
                .changed_files()
                .into_iter()
                .map(|file| file.path.display().to_string())
                .collect::<Vec<_>>()
        })
    };
    let (whole, excerpts, empty) = ("/code/app/whole", "/code/app/excerpts", "/code/app/empty");

    update("whole-1", whole, Some("a\nb\n"), "a\nc\n");
    update("excerpt-1", excerpts, Some("b\n"), "c\n");
    update("excerpt-2", excerpts, Some("one\ntwo\n"), "one\n2\n");
    update("empty", empty, None, "");
    assert_eq!(paths(cx), [whole, excerpts, empty]);

    update("whole-2", whole, Some("a\nc\n"), "a\nb\n");
    update("excerpt-3", excerpts, Some("c\n"), "b\n");
    assert_eq!(paths(cx), [excerpts, empty]);
    thread.read_with(cx, |thread, _| {
        let diff = &thread.changed_diffs()[0];
        assert_eq!((diff.added, diff.removed), (1, 1));
    });

    update("excerpt-4", excerpts, Some("2\n"), "two\n");
    assert_eq!(paths(cx), [empty], "an empty file is new all the same");

    update("whole-3", whole, Some("a\nb\n"), "a\nd\n");
    assert_eq!(paths(cx), [whole, empty]);
}

#[gpui::test]
async fn a_relative_path_is_in_the_folder_of_the_session(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    for (tool, path, old_text, new_text) in [
        ("edit-1", "src/a.ts", "one\n", "two\n"),
        ("edit-2", "/code/app/src/a.ts", "two\n", "three\n"),
        ("edit-3", "../lib/b.ts", "one\n", "two\n"),
        ("edit-4", "file:///code/app/c.ts", "one\n", "two\n"),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "completed", path, Some(old_text), new_text),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let files = thread
            .changed_files()
            .into_iter()
            .map(|file| (file.path.display().to_string(), file.new_text))
            .collect::<Vec<_>>();
        assert_eq!(
            files,
            [
                ("/code/app/src/a.ts".to_string(), "three\n".to_string()),
                ("/code/lib/b.ts".to_string(), "two\n".to_string()),
                ("/code/app/c.ts".to_string(), "two\n".to_string()),
            ]
        );
    });
}

fn hunk_headers(thread: &AgentThread, tool: &str) -> Vec<String> {
    tool_diff(thread, tool)
        .lines
        .iter()
        .filter_map(|line| match line {
            DiffLine::Hunk(header) => Some(header.clone()),
            DiffLine::Context(_) | DiffLine::Added(_) | DiffLine::Removed(_) => None,
        })
        .collect()
}

#[gpui::test]
async fn an_excerpt_is_numbered_by_its_place_in_the_file(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    let text = (1..=40)
        .map(|number| match number {
            35 => "LINE 35\n".to_string(),
            38 | 39 => "same\n".to_string(),
            _ => format!("line {number}\n"),
        })
        .collect::<String>();
    let fs = fs::FakeFs::new(cx.executor());
    fs.insert_tree("/code/app", json!({"long.txt": text})).await;
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let edits = [
        (
            "written",
            Some("line 34\nline 35\nline 36\n"),
            "line 34\nLINE 35\nline 36\n",
        ),
        ("waiting", Some("line 10\nline 11\n"), "line 10\nELEVEN\n"),
        ("gone", Some("lost\n"), "found\n"),
        ("twice", Some("was\n"), "same\n"),
        ("created", None, "new\n"),
    ];
    for (tool, old_text, new_text) in edits {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "pending", "/code/app/long.txt", old_text, new_text),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(hunk_headers(thread, "written"), ["@@ -34,3 +34,3 @@"]);
        assert_eq!(hunk_headers(thread, "waiting"), ["@@ -10,2 +10,2 @@"]);
        assert_eq!(hunk_headers(thread, "gone"), ["@@"]);
        assert_eq!(hunk_headers(thread, "twice"), ["@@"]);
        assert_eq!(hunk_headers(thread, "created"), ["@@ -0,0 +1,1 @@"]);
    });
}

/// Claude Code shows a tab before a line as two spaces, and CRLF as LF.
#[gpui::test]
async fn a_claude_excerpt_is_found_in_a_file_with_tabs(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let text = (1..=40)
        .map(|number| match number {
            10 | 20 => "\treturn\n".to_string(),
            35 => "\t\tLINE 35\n".to_string(),
            _ => format!("\tline {number}\n"),
        })
        .collect::<String>();
    let fs = fs::FakeFs::new(cx.executor());
    fs.insert_tree(
        "/code/app",
        json!({"tabs.go": text, "crlf.txt": "one\r\nTWO\r\nthree\r\n"}),
    )
    .await;
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let hunk = |path: &str, old_text: &str, new_text: &str| json!({"type": "diff", "path": path, "oldText": old_text, "newText": new_text});
    let update = |tool: &str, content: Value, lines: &[usize]| {
        let locations = lines
            .iter()
            .map(|line| json!({"path": "/code/app/tabs.go", "line": line}))
            .collect::<Vec<_>>();
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": tool,
                "status": "completed", "content": content, "locations": locations}),
        );
    };
    let tabs = "/code/app/tabs.go";
    update(
        "found",
        json!([hunk(
            tabs,
            "  line 34\n  line 35\n  line 36",
            "  line 34\n    LINE 35\n  line 36"
        )]),
        &[],
    );
    update(
        "crlf",
        json!([hunk(
            "/code/app/crlf.txt",
            "one\ntwo\nthree",
            "one\nTWO\nthree"
        )]),
        &[],
    );
    update(
        "twice",
        json!([
            hunk(tabs, "  goto", "  return"),
            hunk(tabs, "  goto", "  return")
        ]),
        &[10, 20],
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(hunk_headers(thread, "found"), ["@@ -34,3 +34,3 @@"]);
        assert_eq!(hunk_headers(thread, "crlf"), ["@@ -1,3 +1,3 @@"]);
        let headers = thread
            .tool("twice")
            .expect("the tool")
            .diffs
            .iter()
            .map(|diff| diff.lines[0].clone())
            .collect::<Vec<_>>();
        assert_eq!(
            headers,
            ["@@ -10,1 +10,1 @@", "@@ -20,1 +20,1 @@"]
                .map(|header| DiffLine::Hunk(header.to_string())),
            "the agent says where a text is that is there twice"
        );
    });
}

#[gpui::test]
async fn an_edit_of_a_new_file_with_tabs_is_part_of_it(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    for (tool, old_text, new_text) in [
        ("write", None, "func a() {\r\n\tone()\r\n\ttwo()\r\n}\r\n"),
        (
            "edit",
            Some("func a() {\n  one()\n  two()\n}"),
            "func a() {\n  one()\n  2()\n  three()\n}",
        ),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(tool, "completed", "/code/app/a.go", old_text, new_text),
        );
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            changed_lines(thread),
            ["+func a() {", "+  one()", "+  2()", "+  three()", "+}"]
        );
    });
}

#[gpui::test]
async fn the_hunks_of_a_file_stand_in_the_order_of_their_places(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let text = (1..=60)
        .map(|number| match number {
            5 | 27 | 50 => format!("LINE {number}\n"),
            _ => format!("line {number}\n"),
        })
        .collect::<String>();
    let fs = fs::FakeFs::new(cx.executor());
    fs.insert_tree("/code/app", json!({"long.txt": text})).await;
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    for (tool, old_text, new_text) in [
        ("gone", "lost\n", "found\n"),
        ("fifth", "line 5\n", "LINE 5\n"),
        ("fiftieth", "line 50\n", "LINE 50\n"),
        ("middle", "line 27\n", "LINE 27\n"),
    ] {
        launcher.agent().update(
            "session-1",
            diff_update(
                tool,
                "completed",
                "/code/app/long.txt",
                Some(old_text),
                new_text,
            ),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let headers = thread.changed_diffs()[0]
            .lines
            .iter()
            .filter_map(|line| match line {
                DiffLine::Hunk(header) => Some(header.as_str()),
                DiffLine::Context(_) | DiffLine::Added(_) | DiffLine::Removed(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            headers,
            [
                "@@ -5,1 +5,1 @@",
                "@@ -27,1 +27,1 @@",
                "@@ -50,1 +50,1 @@",
                "@@",
            ]
        );
    });
}

#[gpui::test]
async fn diffs_are_worked_out_once_when_the_agent_sends_them(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        diff_update(
            "edit-1",
            "in_progress",
            "/code/app/a.ts",
            Some("a\nb\n"),
            "a\nc\n",
        ),
    );
    cx.run_until_parked();
    let first = thread.read_with(cx, |thread, _| {
        let diff = tool_diff(thread, "edit-1");
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert_eq!(diff.lines.len(), 4, "a hunk header and three lines");
        assert_eq!(thread.changed_file_count(), 1);
        assert!(
            Arc::ptr_eq(&thread.changed_diffs()[0].lines, &diff.lines),
            "a file one tool changed shares that tool's lines"
        );
        diff
    });

    // Agents send the whole content again with each update, and stream text
    // in between; none of it diffs the file again.
    agent.update(
        "session-1",
        diff_update(
            "edit-1",
            "completed",
            "/code/app/a.ts",
            Some("a\nb\n"),
            "a\nc\n",
        ),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let diff = tool_diff(thread, "edit-1");
        assert_eq!(
            thread.tool("edit-1").map(|tool| tool.status),
            Some(ToolCallStatus::Completed)
        );
        assert!(Arc::ptr_eq(&diff.lines, &first.lines));
        assert!(Arc::ptr_eq(&thread.changed_diffs()[0].lines, &first.lines));
    });

    // A second edit of the file is diffed from the first text to the latest.
    agent.update(
        "session-1",
        diff_update(
            "edit-2",
            "completed",
            "/code/app/a.ts",
            Some("a\nc\n"),
            "a\nc\nd\ne\n",
        ),
    );
    cx.run_until_parked();
    let merged = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.changed_file_count(), 1);
        let merged = thread.changed_diffs()[0].clone();
        assert_eq!(merged.file.old_text.as_deref(), Some("a\nb\n"));
        assert_eq!(merged.file.new_text, "a\nc\nd\ne\n");
        assert_eq!((merged.added, merged.removed), (3, 1));
        assert_eq!(thread.changed_files()[0], *merged.file);
        merged
    });
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-2", "title": "Edited a.ts"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            Arc::ptr_eq(&thread.changed_diffs()[0].lines, &merged.lines),
            "an update that leaves the texts alone keeps the merged diff"
        );
    });

    // New text means a new diff, and a failed edit no longer counts.
    agent.update(
        "session-1",
        diff_update(
            "edit-2",
            "failed",
            "/code/app/a.ts",
            Some("a\nc\n"),
            "a\nx\n",
        ),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            (
                tool_diff(thread, "edit-2").added,
                tool_diff(thread, "edit-2").removed
            ),
            (1, 1)
        );
        assert!(Arc::ptr_eq(&thread.changed_diffs()[0].lines, &first.lines));
    });
}

#[gpui::test]
async fn omp_progress_shows_in_the_transcript(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let agent = launcher.agent();
    let notify = |method: &str, params: Value| {
        agent.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    };
    notify(
        "_omp/compaction/start",
        json!({"sessionId": "session-1", "reason": "threshold"}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "aborted": false, "skipped": false}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "skipped": true}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "errorMessage": "model refused"}),
    );
    notify(
        "_omp/retry/start",
        json!({"sessionId": "session-1", "attempt": 2, "maxAttempts": 5, "delayMs": 1500,
            "errorMessage": "overloaded"}),
    );
    notify(
        "_omp/retry/end",
        json!({"sessionId": "session-1", "success": true}),
    );
    notify(
        "_omp/retry/end",
        json!({"sessionId": "session-1", "success": false, "finalError": "still overloaded"}),
    );
    // Malformed, unknown, or about another session: nothing happens.
    notify(
        "_omp/compaction/start",
        json!({"sessionId": "another-session"}),
    );
    notify("_vendor/unknown", json!({"sessionId": "session-1"}));
    notify("_omp/retry/start", Value::Null);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            summary(thread),
            [
                "notice: Compacting the conversation… (error: false)",
                "notice: Compacted the conversation. (error: false)",
                "notice: Compacting failed: model refused (error: true)",
                "notice: Retrying (2/5) in 2s after: overloaded (error: false)",
                "notice: Retrying failed: still overloaded (error: true)",
            ]
        );
        assert_eq!(thread.context_percent, None);
    });
}

#[gpui::test]
async fn omp_retries_show_in_the_line_that_says_it_works(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start_harness(Harness::Omp, &launcher, Some("fix it"), None, cx);
    cx.run_until_parked();
    let agent = launcher.agent();
    let notify = |method: &str, params: Value| {
        agent.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    };
    for attempt in 1..=2 {
        notify(
            "_omp/retry/start",
            json!({"sessionId": "session-1", "attempt": attempt, "maxAttempts": 5,
                "errorMessage": "overloaded"}),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.retry_line().as_deref(),
            Some("Retrying (2/5) after: overloaded")
        );
        assert!(
            !summary(thread).iter().any(|line| line.contains("Retrying")),
            "{:?}",
            summary(thread)
        );
    });

    notify(
        "_omp/retry/end",
        json!({"sessionId": "session-1", "success": true}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.retry_line(), None));
}

#[gpui::test]
async fn commands_without_names_are_left_out(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "review", "description": "Review changes", "input": {"hint": "  "}},
            {"name": "$frontend-design", "description": "Skill", "input": null},
            {"name": " / ", "description": "Nothing"},
        ]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            command_names(thread),
            ["review", "$frontend-design", "clear", "new", "diff"]
        );
        assert_eq!(thread.commands[0].hint, None, "a blank hint is no hint");
        assert_eq!(thread.commands[0].invocation(), "/review");
        assert_eq!(thread.commands[1].invocation(), "$frontend-design");
    });
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "available_commands_update", "availableCommands": []}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            command_names(thread),
            ["clear", "new", "diff"],
            "Flint's own stay"
        )
    });
}

#[gpui::test]
async fn mentioned_files_reach_each_agent_its_own_way(cx: &mut TestAppContext) {
    let app_state = cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state.clone(), cx);
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"src": {"main.rs": "fn main() {}"}}))
        .await;
    let prompt_of = |harness: Harness, embedded_context: bool, cx: &mut TestAppContext| {
        let launcher = scripted_agent(
            json!({"protocolVersion": 1, "agentCapabilities": {
                "promptCapabilities": {"embeddedContext": embedded_context}}}),
            json!({"sessionId": "session-1"}),
            |message, agent| {
                if method(message) == Some("session/prompt") {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            },
        );
        let thread = start_harness(
            harness,
            &launcher,
            Some("explain @src/main.rs and @nope.rs"),
            None,
            cx,
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.status, ThreadStatus::Idle)
        });
        requests(&launcher, "session/prompt")[0]["params"]["prompt"].clone()
    };

    let text = json!({"type": "text", "text": "explain @src/main.rs and @nope.rs"});
    assert_eq!(prompt_of(Harness::Omp, true, cx), json!([text]));
    assert_eq!(
        prompt_of(Harness::ClaudeCode, true, cx),
        json!([text, {"type": "resource", "resource": {
            "uri": "file:///code/app/src/main.rs", "text": "fn main() {}"}}])
    );
    assert_eq!(
        prompt_of(Harness::KiroCli, false, cx),
        json!([text, {"type": "resource_link", "name": "main.rs",
            "uri": "file:///code/app/src/main.rs", "title": "src/main.rs", "size": 12}])
    );
}

#[test]
fn subagents_say_which_model_they_ran_on() {
    let tool = ToolEntry {
        id: "task-1".into(),
        title: "Explore".into(),
        kind: ToolKind::Other,
        status: ToolCallStatus::InProgress,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_input: None,
        tool_name: None,
        raw_output: Some(json!({"details": {
            "progress": [
                {"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                    "resolvedModel": "anthropic/claude-haiku-4-5:low",
                    "resolvedModelIdentity": "anthropic/claude-haiku-4-5",
                    "resolvedThinkingLevel": "low", "modelRole": "smol"},
                {"index": 1, "id": "1-Fix", "agent": "fixer", "status": "running",
                    "resolvedModel": "openai/gpt-6", "resolvedModelIsFallback": true},
                {"index": 2, "id": "2-Plain", "agent": "plain", "status": "pending"},
            ],
            "results": [
                {"index": 1, "id": "1-Fix", "agent": "fixer", "exitCode": 0, "output": "done",
                    "resolvedModelIdentity": "openai/gpt-6.1", "resolvedThinkingLevel": "high",
                    "resolvedModelIsFallback": false},
            ],
        }})),
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    };
    let subagents = tool.subagents();
    assert_eq!(
        subagents[0].model.as_deref(),
        Some("anthropic/claude-haiku-4-5")
    );
    assert_eq!(subagents[0].thinking.as_deref(), Some("low"));
    assert_eq!(subagents[0].role.as_deref(), Some("smol"));
    assert!(!subagents[0].model_is_fallback);
    assert_eq!(subagents[1].model.as_deref(), Some("openai/gpt-6.1"));
    assert_eq!(subagents[1].thinking.as_deref(), Some("high"));
    assert!(
        !subagents[1].model_is_fallback,
        "the result has the last word"
    );
    assert_eq!(subagents[2].model, None);
    assert_eq!(subagents[2].role, None);
}

fn set_config_values(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"]["value"].clone())
        .collect()
}

#[gpui::test]
async fn a_start_model_is_matched_by_id_or_name_and_otherwise_left_alone(cx: &mut TestAppContext) {
    let answer = |message: &Value, agent: &FakeAgentHandle| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
    };
    let current_model = |thread: &Entity<AgentThread>, cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.to_string())
        })
    };

    let launcher = agent(answer);
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        Some("hi"),
        Some("Claude Sonnet 4.5"),
        cx,
    );
    cx.run_until_parked();
    assert_eq!(set_config_values(&launcher), [json!("claude-sonnet-4.5")]);
    assert_eq!(
        current_model(&thread, cx).as_deref(),
        Some("claude-sonnet-4.5")
    );

    let launcher = agent(answer);
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        Some("hi"),
        Some("retired-model"),
        cx,
    );
    cx.run_until_parked();
    assert!(
        set_config_values(&launcher).is_empty(),
        "a model the agent no longer offers is not asked for"
    );
    assert_eq!(current_model(&thread, cx).as_deref(), Some("auto"));
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/prompt"),
        "the prompt still goes out"
    );

    let launcher = agent(answer);
    let thread = start_harness(Harness::Codex, &launcher, Some("hi"), Some("auto"), cx);
    cx.run_until_parked();
    assert!(set_config_values(&launcher).is_empty(), "already the model");
    assert_eq!(current_model(&thread, cx).as_deref(), Some("auto"));
}

#[gpui::test]
async fn options_change_only_on_a_live_session_and_for_new_values(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option("model", "auto".into(), cx);
        thread.set_option("no-such-option", "claude-sonnet-4.5".into(), cx);
    });
    cx.run_until_parked();
    assert!(set_config_values(&launcher).is_empty());

    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.fail(id, "the folder is gone"),
            _ => {}
        }
    }));
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        None,
        Some("claude-sonnet-4.5"),
        cx,
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(matches!(thread.status, ThreadStatus::Failed(_)));
        assert!(thread.option(OptionCategory::Model).is_none());
        thread.set_option("model", "claude-sonnet-4.5".into(), cx);
        thread.send("hello".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new"],
        "without a session nothing reaches the agent"
    );
}

fn probe_command() -> AgentCommand {
    AgentCommand {
        program: PathBuf::from("kiro-cli"),
        arguments: vec!["acp".to_string()],
        environment: Vec::new(),
    }
}

#[gpui::test]
async fn probing_reads_the_models_without_opening_a_session(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        None,
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed")
    .models;
    assert_eq!(option.source, OptionSource::ConfigOption);
    assert_eq!(option.current, "auto");
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| choice.name.to_string())
            .collect::<Vec<_>>(),
        ["Auto", "Claude Sonnet 4.5"]
    );
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new"],
        "probing does not start a turn"
    );
}

#[gpui::test]
async fn probing_cleans_up_its_session_when_the_agent_can(cx: &mut TestAppContext) {
    for (capabilities, cleanup) in [
        (json!({"delete": {}}), "session/delete"),
        (json!({"close": {}}), "session/close"),
    ] {
        let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {
                        "loadSession": true,
                        "sessionCapabilities": capabilities.clone()}}),
                ),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": [{
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "auto",
                        "options": [{"value": "auto", "name": "Auto"}],
                    }]}),
                ),
                Some("session/delete" | "session/close") => agent.respond(id, json!({})),
                _ => {}
            }
        }));
        probe_model_option(
            Harness::Codex,
            probe_command(),
            PathBuf::from("/code/app"),
            None,
            "0.0.0".into(),
            launcher.clone(),
            &cx.executor(),
        )
        .await
        .expect("the probe answers")
        .expect("the models are listed");
        assert_eq!(
            launcher.agent().received_methods(),
            ["initialize", "session/new", cleanup]
        );
    }
}

#[gpui::test]
async fn probing_reads_kiro_legacy_models(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        None,
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed")
    .models;
    assert_eq!(option.source, OptionSource::LegacyModel);
    assert_eq!(option.current, "auto");
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| choice.name.to_string())
            .collect::<Vec<_>>(),
        ["Auto", "Claude Sonnet 5", "claude-opus-5"]
    );
}

#[gpui::test]
async fn probing_decorates_kiro_models_with_their_rates(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({
                    "sessionId": "session-1",
                    "configOptions": [{
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "auto",
                        "options": [
                            {
                                "value": "auto",
                                "name": "Auto",
                                "description": "Picks one",
                                "_meta": {"kiro": {"rateMultiplier": 2, "rateUnit": "credits"}},
                            },
                            {
                                "value": "sonnet",
                                "name": "Sonnet",
                                "_meta": {"kiro": {"rateMultiplier": 0.5}},
                            },
                        ],
                    }],
                }),
            ),
            _ => {}
        }
    }));
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        None,
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed")
    .models;
    assert_eq!(
        option.choices[0].description.as_deref(),
        Some("Picks one · 2× credits")
    );
    assert_eq!(
        option.choices[1].description.as_deref(),
        Some("0.5× credits")
    );
}

#[gpui::test]
async fn a_failed_probe_reports_the_error(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.fail(id, "no models here"),
            _ => {}
        }
    }));
    let result = probe_model_option(
        Harness::Codex,
        probe_command(),
        PathBuf::from("/code/app"),
        None,
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await;
    assert!(result.is_err());
}

fn file_diff(old_text: Option<&str>, new_text: &str) -> FileDiff {
    FileDiff {
        path: PathBuf::from("/code/a.rs"),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: new_text.to_string(),
    }
}

#[test]
fn a_new_file_is_all_additions() {
    let diff = file_diff(None, "one\ntwo\n");
    assert_eq!(
        diff.lines(),
        [
            DiffLine::Hunk("@@ -0,0 +1,2 @@".into()),
            DiffLine::Added("one".into()),
            DiffLine::Added("two".into()),
        ]
    );
    assert_eq!(diff.line_counts(), (2, 0));
}

#[test]
fn an_emptied_file_is_all_removals() {
    let diff = file_diff(Some("one\ntwo\n"), "");
    assert_eq!(diff.line_counts(), (0, 2));
    assert!(matches!(diff.lines().first(), Some(DiffLine::Hunk(_))));
}

#[test]
fn unchanged_text_has_no_diff() {
    assert!(file_diff(Some("same\n"), "same\n").lines().is_empty());
    assert!(file_diff(None, "").lines().is_empty());
    assert!(file_diff(Some(""), "").lines().is_empty());
}

#[test]
fn a_changed_line_shows_its_context() {
    let diff = file_diff(Some("a\nb\nc\n"), "a\nB\nc\n");
    assert_eq!(
        diff.lines(),
        [
            DiffLine::Hunk("@@ -1,3 +1,3 @@".into()),
            DiffLine::Context("a".into()),
            DiffLine::Removed("b".into()),
            DiffLine::Added("B".into()),
            DiffLine::Context("c".into()),
        ]
    );
}

#[test]
fn distant_changes_get_hunks_of_their_own() {
    let old_text = (1..=40).map(|line| format!("{line}\n")).collect::<String>();
    let new_text = (1..=40)
        .map(|line| match line {
            2 => "two\n".to_string(),
            39 => "thirty-nine\n".to_string(),
            line => format!("{line}\n"),
        })
        .collect::<String>();
    let lines = file_diff(Some(&old_text), &new_text).lines();
    let hunks = lines
        .iter()
        .filter(|line| matches!(line, DiffLine::Hunk(_)))
        .count();
    assert_eq!(hunks, 2);
    assert_eq!(count_lines(&lines), (2, 2));
}

#[test]
fn diff_lines_drop_their_line_endings() {
    let lines = file_diff(Some("a\r\n"), "b\r\n").lines();
    assert!(lines.contains(&DiffLine::Removed("a".into())), "{lines:?}");
    assert!(lines.contains(&DiffLine::Added("b".into())), "{lines:?}");
}

#[test]
fn a_last_line_without_a_newline_is_kept() {
    let lines = file_diff(Some("a"), "a\nb").lines();
    assert!(lines.contains(&DiffLine::Added("b".into())), "{lines:?}");
}

#[test]
fn diffs_keep_unicode() {
    let lines = file_diff(Some("привет\n"), "привет 🌍\n").lines();
    assert!(
        lines.contains(&DiffLine::Added("привет 🌍".into())),
        "{lines:?}"
    );
}

#[test]
fn newlines_are_trimmed_once() {
    let cases = [
        ("a\n", "a"),
        ("a\r\n", "a"),
        ("a\n\n", "a\n"),
        ("a\r", "a\r"),
        ("a", "a"),
        ("", ""),
        ("\n", ""),
        ("\r\n", ""),
    ];
    for (text, trimmed) in cases {
        assert_eq!(trim_newline(text), trimmed, "{text:?}");
    }
}

#[test]
fn line_counts_add_and_remove_only() {
    assert_eq!(count_lines(&[]), (0, 0));
    assert_eq!(
        count_lines(&[
            DiffLine::Hunk("@@".into()),
            DiffLine::Context("c".into()),
            DiffLine::Added("a".into()),
            DiffLine::Added("a".into()),
            DiffLine::Removed("r".into()),
        ]),
        (2, 1)
    );
}

#[test]
fn a_computed_diff_counts_its_lines_once() {
    let computed = ComputedDiff::new(file_diff(Some("a\n"), "b\nc\n"));
    assert_eq!((computed.added, computed.removed), (2, 1));
    assert_eq!(computed.path(), Path::new("/code/a.rs"));
    assert_eq!(
        &*computed.lines,
        file_diff(Some("a\n"), "b\nc\n").lines().as_slice()
    );
}

#[test]
fn a_computed_diff_knows_its_texts() {
    let computed = ComputedDiff::new(file_diff(Some("a\n"), "b\n"));
    assert!(computed.has_texts(Some("a\n"), "b\n"));
    assert!(!computed.has_texts(None, "b\n"));
    assert!(!computed.has_texts(Some("a\n"), "c\n"));
    let created = ComputedDiff::new(file_diff(None, "b\n"));
    assert!(created.has_texts(None, "b\n"));
    assert!(!created.has_texts(Some(""), "b\n"));
}

#[test]
fn context_usage_is_a_whole_percent() {
    let percent = |used: u64, size: u64| ContextUsage { used, size }.percent();
    assert_eq!(percent(0, 100), 0);
    assert_eq!(percent(1, 3), 33);
    assert_eq!(percent(2, 3), 66);
    assert_eq!(percent(50, 100), 50);
    assert_eq!(percent(100, 100), 100);
}

#[test]
fn context_usage_stays_within_bounds() {
    let percent = |used: u64, size: u64| ContextUsage { used, size }.percent();
    assert_eq!(percent(10, 0), 0, "an unknown window size");
    assert_eq!(percent(250, 100), 100, "over the window");
    assert_eq!(
        percent(u64::MAX, u64::MAX),
        1,
        "saturates instead of overflowing"
    );
    assert_eq!(percent(u64::MAX, 1), 100);
}

#[test]
fn tokens_per_second_need_output_and_time() {
    let stats = |output_tokens: Option<u64>, milliseconds: u64| TurnStats {
        duration: Duration::from_millis(milliseconds),
        output_tokens,
        ..TurnStats::default()
    };
    assert_eq!(stats(Some(100), 2_000).tokens_per_second(), Some(50.));
    assert_eq!(stats(Some(1), 500).tokens_per_second(), Some(2.));
    assert_eq!(stats(Some(0), 2_000).tokens_per_second(), None);
    assert_eq!(stats(None, 2_000).tokens_per_second(), None);
    assert_eq!(stats(Some(100), 0).tokens_per_second(), None);
}

#[test]
fn tokens_per_second_divide_by_the_generating_time() {
    let stats = |generating: Duration| TurnStats {
        duration: Duration::from_secs(60),
        output_tokens: Some(100),
        generating: Some(generating),
        ..TurnStats::default()
    };
    assert_eq!(stats(Duration::from_secs(2)).tokens_per_second(), Some(50.));
    assert_eq!(stats(Duration::from_millis(100)).tokens_per_second(), None);
    assert_eq!(stats(Duration::ZERO).tokens_per_second(), None);
}

#[test]
fn running_statuses_are_the_ones_that_still_change() {
    assert!(ThreadStatus::Starting.is_running());
    assert!(
        ThreadStatus::Working {
            since: Instant::now()
        }
        .is_running()
    );
    assert!(ThreadStatus::NeedsApproval.is_running());
    assert!(!ThreadStatus::Idle.is_running());
    assert!(!ThreadStatus::Failed("x".into()).is_running());
    assert!(!ThreadStatus::Closed("x".into()).is_running());
}

fn choice_named(value: &str, name: &str) -> OptionChoice {
    OptionChoice {
        value: value.to_string().into(),
        name: name.to_string().into(),
        description: None,
        group: None,
    }
}

fn option_with(current: &str, choices: Vec<OptionChoice>) -> ThreadOption {
    ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: current.to_string().into(),
        choices,
        source: OptionSource::ConfigOption,
    }
}

#[test]
fn an_options_current_name_comes_from_its_choice() {
    let option = option_with(
        "b",
        vec![choice_named("a", "Alpha"), choice_named("b", "Beta")],
    );
    assert_eq!(option.current_name().as_ref(), "Beta");
}

#[test]
fn an_unknown_current_value_is_shown_as_is() {
    assert_eq!(
        option_with("zeta", vec![choice_named("a", "Alpha")])
            .current_name()
            .as_ref(),
        "zeta"
    );
    assert_eq!(option_with("", Vec::new()).current_name().as_ref(), "");
}

#[test]
fn commands_are_typed_with_a_slash_and_skills_with_a_dollar() {
    let command = |name: &str| SlashCommand {
        name: name.to_string().into(),
        description: "".into(),
        hint: None,
    };
    assert_eq!(command("compact").invocation(), "/compact");
    assert_eq!(command("$review").invocation(), "$review");
    assert_eq!(command("").invocation(), "/");
    assert_eq!(command("ревью").invocation(), "/ревью");
}

#[test]
fn agent_commands_lose_their_slash_and_blank_hints() {
    let command =
        SlashCommand::from_agent("  /compact ", "Compact".into(), Some("  ".into())).unwrap();
    assert_eq!(command.name.as_ref(), "compact");
    assert_eq!(command.hint, None);
    let hinted = SlashCommand::from_agent("model", String::new(), Some(" <name> ".into())).unwrap();
    assert_eq!(hinted.hint.as_deref(), Some("<name>"));
    assert_eq!(hinted.description.as_ref(), "");
}

#[test]
fn agent_commands_without_a_name_are_dropped() {
    for name in ["", "   ", "/", "//", " / "] {
        assert_eq!(
            SlashCommand::from_agent(name, "d".into(), None),
            None,
            "{name:?}"
        );
    }
}

fn task_tool(details: Value) -> ToolEntry {
    ToolEntry {
        id: "task".into(),
        title: "Task".into(),
        kind: ToolKind::Other,
        status: ToolCallStatus::InProgress,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: Some(json!({"details": details})),
        raw_input: None,
        tool_name: Some("task".into()),
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    }
}

#[test]
fn a_tool_without_details_runs_no_subagents() {
    let mut tool = task_tool(json!({}));
    tool.raw_output = None;
    assert!(tool.subagents().is_empty());
    assert!(task_tool(json!({})).subagents().is_empty());
    assert!(
        task_tool(json!({"progress": "x", "results": {}}))
            .subagents()
            .is_empty()
    );
}

#[test]
fn a_running_subagent_says_what_it_does() {
    let subagents = task_tool(json!({"progress": [{
        "id": "0-Scout", "agent": "scout", "status": "running", "description": " Map the code ",
        "task": "ignored", "currentToolIntent": "Reading files", "lastIntent": "older",
        "recentTools": [{"intent": "Read a.rs"}, {"tool": "grep"}, {"other": 1}],
        "toolCount": 4, "tokens": 1200, "contextTokens": 50, "contextWindow": 200,
        "cost": 0.02, "durationMs": 1500
    }]}))
    .subagents();
    let subagent = &subagents[0];
    assert_eq!(subagent.id.as_ref(), "0-Scout");
    assert_eq!(subagent.task.as_ref(), "Map the code");
    assert_eq!(subagent.status, SubagentStatus::Running);
    assert_eq!(subagent.activity.as_deref(), Some("Reading files"));
    assert_eq!(
        subagent.recent_tools,
        vec![SharedString::from("Read a.rs"), "grep".into()]
    );
    assert_eq!((subagent.tool_count, subagent.tokens), (4, 1200));
    assert_eq!(
        subagent.context,
        Some(ContextUsage {
            used: 50,
            size: 200
        })
    );
    assert_eq!(subagent.cost, Some(0.02));
    assert_eq!(subagent.duration, Some(Duration::from_millis(1500)));
}

#[test]
fn subagent_statuses_default_to_pending() {
    let statuses = task_tool(json!({"progress": [
        {"status": "pending"}, {"status": "running"}, {"status": "completed"},
        {"status": "failed"}, {"status": "aborted"}, {"status": "weird"}, {}
    ]}))
    .subagents()
    .iter()
    .map(|subagent| subagent.status)
    .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        [
            SubagentStatus::Pending,
            SubagentStatus::Running,
            SubagentStatus::Completed,
            SubagentStatus::Failed,
            SubagentStatus::Aborted,
            SubagentStatus::Pending,
            SubagentStatus::Pending,
        ]
    );
}

#[test]
fn a_subagent_without_an_id_is_named_by_its_index() {
    let subagents =
        task_tool(json!({"progress": [{"index": 3}, {}, {"id": "  ", "index": 1}]})).subagents();
    assert_eq!(
        subagents
            .iter()
            .map(|subagent| subagent.id.to_string())
            .collect::<Vec<_>>(),
        ["3", "0", "1"]
    );
    assert!(
        subagents
            .iter()
            .all(|subagent| subagent.agent.as_ref() == "agent")
    );
}

#[test]
fn a_subagents_activity_falls_back_to_its_last_intent_then_tool() {
    let activity = |progress: Value| {
        task_tool(json!({"progress": [progress]})).subagents()[0]
            .activity
            .clone()
    };
    assert_eq!(
        activity(json!({"lastIntent": "Thinking", "currentTool": "bash"})).as_deref(),
        Some("Thinking")
    );
    assert_eq!(
        activity(json!({"currentTool": "bash"})).as_deref(),
        Some("bash")
    );
    assert_eq!(
        activity(json!({"currentToolIntent": "  ", "currentTool": "bash"})).as_deref(),
        Some("bash")
    );
    assert_eq!(activity(json!({})), None);
}

#[test]
fn a_subagents_context_needs_a_window() {
    let context = |progress: Value| {
        task_tool(json!({"progress": [progress]})).subagents()[0]
            .context
            .clone()
    };
    assert_eq!(context(json!({"contextTokens": 5})), None);
    assert_eq!(context(json!({"contextWindow": 5})), None);
    assert_eq!(
        context(json!({"contextTokens": 5, "contextWindow": 0})),
        None
    );
}

#[test]
fn a_subagent_names_the_model_it_resolved() {
    let subagent = &task_tool(json!({"progress": [{
        "resolvedModel": "a/b", "resolvedModelIdentity": "a/b-2025", "resolvedThinkingLevel": "high",
        "modelRole": "smol", "resolvedModelIsFallback": true
    }]}))
    .subagents()[0];
    assert_eq!(subagent.model.as_deref(), Some("a/b-2025"));
    assert_eq!(subagent.thinking.as_deref(), Some("high"));
    assert_eq!(subagent.role.as_deref(), Some("smol"));
    assert!(subagent.model_is_fallback);
    let plain = &task_tool(
        json!({"progress": [{"resolvedModel": "a/b", "resolvedModelIsFallback": "yes"}]}),
    )
    .subagents()[0];
    assert_eq!(plain.model.as_deref(), Some("a/b"));
    assert!(!plain.model_is_fallback);
}

#[test]
fn a_result_without_progress_adds_its_subagent() {
    let subagents = task_tool(json!({"results": [{
        "id": "9", "agent": "fixer", "task": "Fix it", "lastIntent": "Fixing", "output": " done ",
        "tokens": 7, "durationMs": 70, "usage": {"cost": {"total": 0.5}},
        "contextTokens": 1, "contextWindow": 10
    }]}))
    .subagents();
    let subagent = &subagents[0];
    assert_eq!(subagent.agent.as_ref(), "fixer");
    assert_eq!(subagent.task.as_ref(), "Fix it");
    assert_eq!(subagent.activity.as_deref(), Some("Fixing"));
    assert_eq!(subagent.status, SubagentStatus::Completed);
    assert_eq!(subagent.output.as_deref(), Some("done"));
    assert_eq!((subagent.tokens, subagent.cost), (7, Some(0.5)));
    assert_eq!(subagent.duration, Some(Duration::from_millis(70)));
    assert_eq!(subagent.context, Some(ContextUsage { used: 1, size: 10 }));
}

#[test]
fn a_result_decides_how_the_subagent_ended() {
    let status = |result: Value| task_tool(json!({"results": [result]})).subagents()[0].status;
    assert_eq!(status(json!({})), SubagentStatus::Completed);
    assert_eq!(
        status(json!({"exitCode": 0, "error": null})),
        SubagentStatus::Completed
    );
    assert_eq!(status(json!({"exitCode": 2})), SubagentStatus::Failed);
    assert_eq!(status(json!({"error": "boom"})), SubagentStatus::Failed);
    assert_eq!(
        status(json!({"error": "boom", "aborted": true})),
        SubagentStatus::Aborted
    );
    assert_eq!(
        status(json!({"aborted": "true"})),
        SubagentStatus::Completed
    );
}

#[test]
fn a_result_keeps_what_progress_knew_unless_it_says_more() {
    let subagent = &task_tool(json!({
        "progress": [{"id": "x", "tokens": 5, "resolvedModel": "a/b", "modelRole": "smol", "resolvedModelIsFallback": true}],
        "results": [{"id": "x", "resolvedModelIsFallback": false}]
    }))
    .subagents()[0];
    assert_eq!(subagent.tokens, 5);
    assert_eq!(subagent.model.as_deref(), Some("a/b"));
    assert_eq!(subagent.role.as_deref(), Some("smol"));
    assert!(!subagent.model_is_fallback);
}

#[test]
fn an_empty_result_output_falls_back_to_its_error() {
    let output = |result: Value| {
        task_tool(json!({"results": [result]})).subagents()[0]
            .output
            .clone()
    };
    assert_eq!(
        output(json!({"output": "  ", "error": "why"})).as_deref(),
        Some("why")
    );
    assert_eq!(output(json!({"output": "", "error": ""})), None);
}

fn select_option(value: Value) -> SessionConfigOption {
    serde_json::from_value(value).unwrap()
}

#[test]
fn select_options_become_thread_options() {
    let options = thread_options(
        &[select_option(json!({
            "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "plan",
            "options": [{"value": "plan", "name": "Plan", "description": "Think first"}, {"value": "act", "name": "Act"}]
        }))],
        None,
    );
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].id.as_ref(), "mode");
    assert_eq!(options[0].category, OptionCategory::Mode);
    assert_eq!(options[0].current.as_ref(), "plan");
    assert_eq!(options[0].source, OptionSource::ConfigOption);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Think first")
    );
    assert_eq!(options[0].current_name().as_ref(), "Plan");
}

#[test]
fn option_categories_follow_the_agent() {
    let category = |category: Value| {
        thread_options(
            &[select_option(json!({
                "id": "x", "name": "X", "category": category, "type": "select", "currentValue": "a",
                "options": [{"value": "a", "name": "A"}]
            }))],
            None,
        )[0]
        .category
    };
    assert_eq!(category(json!("model")), OptionCategory::Model);
    assert_eq!(category(json!("mode")), OptionCategory::Mode);
    assert_eq!(category(json!("thought_level")), OptionCategory::Thinking);
    assert_eq!(category(json!(null)), OptionCategory::Other);
}

#[test]
fn grouped_options_keep_their_group_names() {
    let options = thread_options(
        &[select_option(json!({
            "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "a",
            "options": [
                {"group": "fast", "name": "Fast", "options": [{"value": "a", "name": "A"}]},
                {"group": "smart", "name": "Smart", "options": [{"value": "b", "name": "B"}, {"value": "c", "name": "C"}]}
            ]
        }))],
        None,
    );
    assert_eq!(
        options[0]
            .choices
            .iter()
            .map(|choice| (choice.value.as_ref(), choice.group.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("a", Some("Fast")),
            ("b", Some("Smart")),
            ("c", Some("Smart"))
        ]
    );
}

#[test]
fn routed_models_are_grouped_by_provider_but_other_options_are_not() {
    let option = |category: &str| {
        select_option(json!({
            "id": category, "name": category, "category": category, "type": "select", "currentValue": "a/x",
            "options": [{"value": "a/x", "name": "X"}, {"value": "b/y", "name": "Y"}]
        }))
    };
    let options = thread_options(&[option("model"), option("mode")], None);
    assert_eq!(
        options[0]
            .choices
            .iter()
            .map(|choice| choice.group.as_deref())
            .collect::<Vec<_>>(),
        [Some("a"), Some("b")]
    );
    assert!(
        options[1]
            .choices
            .iter()
            .all(|choice| choice.group.is_none())
    );
}

fn modes(current: &str, available: Value) -> schema::SessionModeState {
    serde_json::from_value(json!({"currentModeId": current, "availableModes": available})).unwrap()
}

#[test]
fn legacy_modes_stand_in_for_a_mode_option() {
    let modes = modes(
        "ask",
        json!([{"id": "ask", "name": "Ask", "description": "Asks first"}, {"id": "code", "name": "Code"}]),
    );
    let options = thread_options(&[], Some(&modes));
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].source, OptionSource::LegacyMode);
    assert_eq!(options[0].id.as_ref(), "mode");
    assert_eq!(options[0].current_name().as_ref(), "Ask");
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Asks first")
    );
}

#[test]
fn legacy_modes_give_way_to_a_mode_option_or_nothing() {
    let modes_option = select_option(json!({
        "id": "m", "name": "M", "category": "mode", "type": "select", "currentValue": "a",
        "options": [{"value": "a", "name": "A"}]
    }));
    let options = thread_options(
        &[modes_option],
        Some(&modes("ask", json!([{"id": "ask", "name": "Ask"}]))),
    );
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].source, OptionSource::ConfigOption);
    assert!(thread_options(&[], Some(&modes("ask", json!([])))).is_empty());
    assert!(thread_options(&[], None).is_empty());
}

#[test]
fn an_empty_model_list_takes_no_groups() {
    assert!(with_provider_groups(Vec::new()).is_empty());
}

#[test]
fn a_model_with_nested_slashes_is_grouped_by_its_first_part() {
    let grouped = with_provider_groups(vec![choice_named("openrouter/anthropic/claude", "Claude")]);
    assert_eq!(grouped[0].group.as_deref(), Some("openrouter"));
}

#[test]
fn legacy_models_read_names_and_descriptions() {
    let option = legacy_models(
        &json!({"models": {"currentModelId": "b", "availableModels": [
            {"modelId": " a ", "name": "  ", "description": " Fast "},
            {"modelId": "b", "name": "Bee"},
            {"name": "no id"},
            {"modelId": "  "}
        ]}}),
    )
    .unwrap();
    assert_eq!(option.source, OptionSource::LegacyModel);
    assert_eq!(option.category, OptionCategory::Model);
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| (
                choice.value.as_ref(),
                choice.name.as_ref(),
                choice.description.as_deref()
            ))
            .collect::<Vec<_>>(),
        [("a", "a", Some("Fast")), ("b", "Bee", None)]
    );
    assert_eq!(option.current_name().as_ref(), "Bee");
}

#[test]
fn routed_legacy_models_are_grouped() {
    let option = legacy_models(&json!({"models": {"currentModelId": "x/a", "availableModels": [{"modelId": "x/a"}, {"modelId": "y/b"}]}})).unwrap();
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| choice.group.as_deref())
            .collect::<Vec<_>>(),
        [Some("x"), Some("y")]
    );
}

#[test]
fn tool_names_come_from_acp_or_claude_codes_meta() {
    let meta = serde_json::from_value::<schema::Meta>(json!({"claudeCode": {"toolName": "Grep"}}))
        .unwrap();
    assert_eq!(
        tool_name_of(Some("bash"), Some(&meta)).as_deref(),
        Some("bash")
    );
    assert_eq!(tool_name_of(None, Some(&meta)).as_deref(), Some("Grep"));
    assert_eq!(tool_name_of(None, None), None);
    assert_eq!(tool_name_of(Some("  "), None), None);
    let wrong =
        serde_json::from_value::<schema::Meta>(json!({"claudeCode": {"toolName": 5}})).unwrap();
    assert_eq!(tool_name_of(None, Some(&wrong)), None);
    let other =
        serde_json::from_value::<schema::Meta>(json!({"codex": {"toolName": "x"}})).unwrap();
    assert_eq!(tool_name_of(None, Some(&other)), None);
}

fn tool_content(value: Value) -> Vec<ToolCallContent> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn tool_output_joins_its_text_and_links() {
    let content = tool_content(json!([
        {"type": "content", "content": {"type": "text", "text": "line one"}},
        {"type": "diff", "path": "/a", "newText": "x"},
        {"type": "content", "content": {"type": "resource_link", "name": "doc", "uri": "file:///doc"}},
        {"type": "content", "content": {"type": "image", "data": "AA==", "mimeType": "image/png"}}
    ]));
    assert_eq!(
        output_of(&content).as_deref(),
        Some("line one\n[doc](file:///doc)")
    );
}

#[test]
fn blank_tool_output_is_none() {
    assert_eq!(output_of(&[]), None);
    let blank =
        tool_content(json!([{"type": "content", "content": {"type": "text", "text": "  \n "}}]));
    assert_eq!(output_of(&blank), None);
}

#[test]
fn tool_diffs_are_worked_out_from_diff_content() {
    let content = tool_content(json!([
        {"type": "diff", "path": "/a.rs", "oldText": "a\n", "newText": "b\n"},
        {"type": "content", "content": {"type": "text", "text": "ok"}},
        {"type": "diff", "path": "/b.rs", "newText": "new\n"}
    ]));
    let diffs = diffs_of(&content, &[]);
    assert_eq!(
        diffs
            .iter()
            .map(|diff| ComputedDiff::computed(diff.file.clone()))
            .map(|diff| (diff.path().to_path_buf(), diff.added, diff.removed))
            .collect::<Vec<_>>(),
        [
            (PathBuf::from("/a.rs"), 1, 1),
            (PathBuf::from("/b.rs"), 1, 0)
        ]
    );
}

#[test]
fn unchanged_tool_diffs_reuse_the_lines_worked_out_before() {
    let content = tool_content(
        json!([{"type": "diff", "path": "/a.rs", "oldText": "a\n", "newText": "b\n"}]),
    );
    let first = diffs_of(&content, &[]);
    let again = diffs_of(&content, &first);
    assert!(Arc::ptr_eq(&first[0].lines, &again[0].lines));
    let changed = tool_content(
        json!([{"type": "diff", "path": "/a.rs", "oldText": "a\n", "newText": "c\n"}]),
    );
    let redone = diffs_of(&changed, &first);
    assert!(!Arc::ptr_eq(&first[0].file, &redone[0].file));
    assert_eq!(redone[0].state, DiffState::Pending);
    let moved = tool_content(
        json!([{"type": "diff", "path": "/other.rs", "oldText": "a\n", "newText": "b\n"}]),
    );
    assert!(!Arc::ptr_eq(
        &first[0].lines,
        &diffs_of(&moved, &first)[0].lines
    ));
}

fn tool_update(value: Value) -> schema::ToolCallUpdate {
    serde_json::from_value(value).unwrap()
}

#[gpui::test]
async fn streamed_output_reads_as_a_terminal_leaves_it(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1"}),
        |message, agent| {
            if method(message) == Some("session/prompt") {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "cmd", "title": "Run",
                        "kind": "execute", "status": "in_progress"}),
                );
                for delta in ["\u{1b}[3", "1mred\u{1b}[0m\n10%\r20%\n"] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "cmd",
                            "_meta": {"terminal_output_delta": {"data": delta, "terminal_id": "cmd"}}}),
                    );
                }
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
        },
    );
    let thread = start_harness(Harness::Codex, &launcher, Some("run"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.tool("cmd").and_then(|tool| tool.output.as_deref()),
            Some("red\n20%\n")
        );
    });
}

#[test]
fn tool_output_reads_the_same_however_it_is_split() {
    let cases = [
        (
            "progress bar",
            "[1/3]\r[2/3]\r[3/3] done\nnext",
            "[3/3] done\nnext",
        ),
        (
            "bar that ends each frame with a return",
            "10%\r20%\r",
            "20%",
        ),
        (
            "erased line",
            "installing\r\u{1b}[Kadded 3 packages\nold\u{1b}[2K\u{1b}[1Gnew",
            "added 3 packages\nnew",
        ),
        ("stray return", "file.cpp\r|\nnext", "|ile.cpp\nnext"),
        ("trailing backspace", "[....]\u{8}\nnext", "[....]\nnext"),
        (
            "bar that moves within its line",
            "[   ] 1/2\u{1b}[8D=\u{1b}[4C2\u{1b}[2G==",
            "[== ] 2/2",
        ),
        (
            "right-aligned status",
            "test\u{1b}[8Gok\u{1b}[2Cend",
            "test   ok  end",
        ),
        ("spinner cleared at the end", "⠋ working\r\u{1b}[K", ""),
        (
            "spinner that backs up",
            "10%\u{8}\u{8}\u{8}20%\u{8}\u{8}\u{8}30%",
            "30%",
        ),
        ("wide letters redrawn", "żółw\rkot\n", "kotw\n"),
        ("CRLF", "one\r\ntwo\r\n", "one\ntwo\n"),
        (
            "title, link and mode sequences",
            "a\u{1b}]0;title\u{7}b\u{1b}]8;;http://x\u{1b}\\c\u{1b}[?25l\u{1b}(Bd",
            "abcd",
        ),
        ("title with a return inside", "a\u{1b}]0;x\ry\u{7}b", "ab"),
        ("unterminated title", "ok\u{1b}]0;title\nafter", "ok\nafter"),
        ("interrupted escape", "a\u{1b}[1;\u{1b}[32mb\u{1b}[0m", "ab"),
        (
            "redraw inside a cut-off escape",
            "50%\u{1b}[1\r\u{1b}]0;zsh\u{7}\u{1b}[K100%\n",
            "100%\n",
        ),
        (
            "cursor movement between rows",
            "a: 10%\n\u{1b}[1A\u{1b}[2Ka: 90%\n",
            "a: 10%\na: 90%\n",
        ),
        (
            "letters in the 8-bit control range",
            "0 Bo\u{9e}ena\n1 \u{1b}[1mAnna\u{1b}[0m c\u{9c}ur\n",
            "0 Bo\u{9e}ena\n1 Anna c\u{9c}ur\n",
        ),
        ("tabs and plain text", "a\tb\n  c\n", "a\tb\n  c\n"),
    ];
    let shown = |tool: &ToolEntry| tool.output.as_deref().unwrap_or_default().to_string();
    let streamed = |deltas: &[&str]| {
        let mut tool = new_tool(&tool_update(json!({"toolCallId": "cmd"})));
        for delta in deltas {
            tool.append_streamed_output(delta);
        }
        shown(&tool)
    };
    for (name, printed, expected) in cases {
        let mut whole = new_tool(&tool_update(json!({"toolCallId": "cmd"})));
        whole.replace_streamed_output(printed);
        assert_eq!(shown(&whole), expected, "{name}, sent as a whole");
        let characters = printed
            .split_inclusive(|_: char| true)
            .collect::<Vec<&str>>();
        assert_eq!(streamed(&characters), expected, "{name}, one by one");
        for (cut, _) in printed.char_indices() {
            let (first, rest) = printed.split_at(cut);
            assert_eq!(streamed(&[first, rest]), expected, "{name}, cut at {cut}");
        }
    }
}

#[test]
fn streamed_output_is_assembled_only_when_it_is_read() {
    let mut tool = new_tool(&tool_update(json!({"toolCallId": "cmd"})));
    for _ in 0..1_000 {
        tool.append_streamed_output("a line of output\n");
    }
    let assemblies = |tool: &ToolEntry| {
        tool.output
            .as_ref()
            .expect("the output has lines")
            .assemblies()
    };
    assert_eq!(
        assemblies(&tool),
        0,
        "pieces are appended without assembling the output"
    );
    assert_eq!(
        tool.output.as_deref().unwrap_or_default().lines().count(),
        1_000
    );
    assert_eq!(assemblies(&tool), 1);
    tool.append_streamed_output("one more\n");
    assert_eq!(
        tool.output.as_deref().unwrap_or_default().lines().last(),
        Some("one more")
    );
    assert_eq!(assemblies(&tool), 2);
}

#[test]
fn output_that_goes_on_after_a_whole_one_keeps_its_place() {
    let mut tool = new_tool(&tool_update(json!({"toolCallId": "cmd"})));
    tool.replace_streamed_output("one\n50%\u{1b}[3");
    assert_eq!(tool.output.as_deref(), Some("one\n50%"));
    tool.append_streamed_output("2m\r100%\u{1b}[0m\n");
    assert_eq!(tool.output.as_deref(), Some("one\n100%\n"));
}

#[test]
fn a_tools_picture_is_kept_once() {
    let picture = "iVBORw0KGgoA".repeat(20);
    let block = json!({"type": "content",
        "content": {"type": "image", "data": &picture, "mimeType": "image/png"}});
    let raw_text = |tool: &ToolEntry| {
        tool.raw_output
            .as_ref()
            .expect("the rest of the raw output stays")
            .to_string()
    };
    let call = tool_from_call(
        tool_call(json!({
            "toolCallId": "shot", "title": "Take a screenshot", "status": "completed",
            "content": [&block],
            "rawOutput": [{"type": "image",
                "source": {"type": "base64", "media_type": "image/png", "data": &picture}}],
        })),
        None,
    );
    assert!(!raw_text(&call).contains(&picture));
    assert!(raw_text(&call).contains("image/png"));

    let mut generated = new_tool(&tool_update(json!({"toolCallId": "image"})));
    update_tool(
        &mut generated,
        &tool_update(
            json!({"toolCallId": "image", "status": "completed", "content": [&block],
            "rawOutput": {"status": "completed", "result": &picture}}),
        ),
    );
    assert!(!raw_text(&generated).contains(&picture));
    assert!(raw_text(&generated).contains("completed"));
}

#[test]
fn a_tool_first_heard_of_in_an_update_starts_pending() {
    let tool = new_tool(&tool_update(json!({"toolCallId": "t1"})));
    assert_eq!(tool.id.as_ref(), "t1");
    assert_eq!(tool.title.as_ref(), "");
    assert_eq!(tool.kind, ToolKind::Other);
    assert_eq!(tool.status, ToolCallStatus::Pending);
    let titled = new_tool(&tool_update(
        json!({"toolCallId": "t2", "title": "Run", "kind": "execute", "status": "in_progress"}),
    ));
    assert_eq!(
        (titled.title.as_ref(), titled.kind, titled.status),
        ("Run", ToolKind::Execute, ToolCallStatus::InProgress)
    );
}

#[test]
fn tool_updates_change_only_what_they_carry() {
    let mut tool = new_tool(&tool_update(json!({
        "toolCallId": "t", "title": "Edit", "kind": "edit", "status": "in_progress",
        "locations": [{"path": "/a.rs"}]
    })));
    update_tool(
        &mut tool,
        &tool_update(json!({
            "toolCallId": "t", "title": "Edit", "kind": "edit", "status": "in_progress",
            "locations": [{"path": "/a.rs"}]
        })),
    );
    tool.output = Some("kept".into());
    update_tool(
        &mut tool,
        &tool_update(json!({"toolCallId": "t", "status": "completed"})),
    );
    assert_eq!(tool.status, ToolCallStatus::Completed);
    assert_eq!(tool.title.as_ref(), "Edit");
    assert_eq!(tool.kind, ToolKind::Edit);
    assert_eq!(tool.paths, [PathBuf::from("/a.rs")]);
    assert_eq!(tool.output.as_deref(), Some("kept"));
}

#[test]
fn tool_updates_replace_content_and_raw_data() {
    let mut tool = new_tool(&tool_update(json!({"toolCallId": "t"})));
    update_tool(
        &mut tool,
        &tool_update(json!({
            "toolCallId": "t",
            "content": [{"type": "content", "content": {"type": "text", "text": "out"}}],
            "rawInput": {"command": "ls"},
            "rawOutput": {"exit": 0},
            "locations": []
        })),
    );
    assert_eq!(tool.output.as_deref(), Some("out"));
    assert_eq!(tool.raw_input, Some(json!({"command": "ls"})));
    assert_eq!(tool.raw_output, Some(json!({"exit": 0})));
    assert!(tool.paths.is_empty());
    update_tool(
        &mut tool,
        &tool_update(json!({"toolCallId": "t", "content": []})),
    );
    assert_eq!(tool.output, None, "new content replaces the old");
}

#[test]
fn an_update_repeating_raw_data_does_not_copy_it_again() {
    let update = || {
        tool_update(json!({
            "toolCallId": "t",
            "rawInput": {"command": "run"},
            "rawOutput": {"details": {"text": "x".repeat(2_048)}},
        }))
    };
    let mut tool = new_tool(&update());
    update_tool(&mut tool, &update());
    let input = tool.raw_input.as_ref().unwrap()["command"]
        .as_str()
        .unwrap()
        .as_ptr();
    let output = tool.raw_output.as_ref().unwrap()["details"]["text"]
        .as_str()
        .unwrap()
        .as_ptr();
    update_tool(&mut tool, &update());
    assert_eq!(
        tool.raw_input.as_ref().unwrap()["command"]
            .as_str()
            .unwrap()
            .as_ptr(),
        input,
        "the raw input is kept when the update repeats it"
    );
    assert_eq!(
        tool.raw_output.as_ref().unwrap()["details"]["text"]
            .as_str()
            .unwrap()
            .as_ptr(),
        output,
        "the raw output is kept when the update repeats it"
    );
}

#[test]
fn a_tool_keeps_its_name_unless_an_update_names_it() {
    let mut tool = new_tool(&tool_update(json!({"toolCallId": "t"})));
    update_tool(
        &mut tool,
        &tool_update(json!({"toolCallId": "t", "_meta": {"claudeCode": {"toolName": "Bash"}}})),
    );
    assert_eq!(tool.tool_name.as_deref(), Some("Bash"));
    update_tool(
        &mut tool,
        &tool_update(json!({"toolCallId": "t", "status": "completed"})),
    );
    assert_eq!(tool.tool_name.as_deref(), Some("Bash"));
}

fn tool_call(value: Value) -> schema::ToolCall {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_whole_tool_call_replaces_what_was_known() {
    let call = tool_call(json!({
        "toolCallId": "t", "title": "Read a", "kind": "read", "status": "completed",
        "locations": [{"path": "/a"}, {"path": "/b"}],
        "content": [{"type": "content", "content": {"type": "text", "text": "body"}}],
        "rawInput": {"path": "/a"}
    }));
    let tool = tool_from_call(call, None);
    assert_eq!(tool.title.as_ref(), "Read a");
    assert_eq!(tool.kind, ToolKind::Read);
    assert_eq!(tool.paths, [PathBuf::from("/a"), PathBuf::from("/b")]);
    assert_eq!(tool.output.as_deref(), Some("body"));
    assert_eq!(tool.raw_input, Some(json!({"path": "/a"})));
    assert_eq!(tool.tool_name, None);
}

#[test]
fn a_whole_tool_call_keeps_the_name_and_diffs_known_before() {
    let previous = tool_from_call(
        tool_call(json!({
            "toolCallId": "t", "title": "Edit", "_meta": {"claudeCode": {"toolName": "Edit"}},
            "content": [{"type": "diff", "path": "/a.rs", "oldText": "a\n", "newText": "b\n"}]
        })),
        None,
    );
    let again = tool_from_call(
        tool_call(json!({
            "toolCallId": "t", "title": "Edit",
            "content": [{"type": "diff", "path": "/a.rs", "oldText": "a\n", "newText": "b\n"}]
        })),
        Some(&previous),
    );
    assert_eq!(again.tool_name.as_deref(), Some("Edit"));
    assert!(Arc::ptr_eq(&previous.diffs[0].lines, &again.diffs[0].lines));
}

#[test]
fn text_of_content_reads_text_and_links_only() {
    let block = |value: Value| serde_json::from_value::<ContentBlock>(value).unwrap();
    assert_eq!(
        text_of(&block(json!({"type": "text", "text": "hi"}))).as_deref(),
        Some("hi")
    );
    assert_eq!(
        text_of(&block(
            json!({"type": "resource_link", "name": "n", "uri": "u"})
        ))
        .as_deref(),
        Some("[n](u)")
    );
    assert_eq!(
        text_of(&block(
            json!({"type": "image", "data": "AA==", "mimeType": "image/png"})
        )),
        None
    );
}

#[gpui::test]
async fn a_silent_agent_fails_the_thread_after_a_minute(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|_, _| {}));
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(59));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting)
    });

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| match &thread.status {
        ThreadStatus::Failed(reason) => assert_eq!(
            reason.as_ref(),
            "The agent did not answer initialize within 60 seconds."
        ),
        other => panic!("expected a failure, got {other:?}"),
    });
}

fn weak_connection(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> std::rc::Weak<AcpConnection> {
    thread.read_with(cx, |thread, _| {
        Rc::downgrade(thread.connection.as_ref().expect("the agent started"))
    })
}

#[gpui::test]
async fn a_steer_left_unanswered_does_not_keep_the_agent_running(cx: &mut TestAppContext) {
    let launcher = steering_agent(|_, _| {}, Arc::new(Mutex::new(None)));
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    let connection = weak_connection(&thread, cx);
    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(connection.upgrade().is_none());
}

#[gpui::test]
async fn closing_a_session_left_unanswered_does_not_keep_the_agent_running(
    cx: &mut TestAppContext,
) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"close": {}}}}),
        json!({"sessionId": "session-1"}),
        |_, _| {},
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/close").len(), 1);

    let connection = weak_connection(&thread, cx);
    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(connection.upgrade().is_none());
}

#[gpui::test]
async fn listing_sessions_left_unanswered_does_not_keep_the_agent_running(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"list": {}}}}),
        json!({"sessionId": "session-1"}),
        |_, _| {},
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let listing = thread.update(cx, |thread, cx| thread.list_sessions(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/list").len(), 1);

    let connection = weak_connection(&thread, cx);
    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(connection.upgrade().is_none());
    let error = listing.await.unwrap_err();
    assert_eq!(format!("{error:#}"), "The agent stopped.");
}

fn thread_ext_rate(milliseconds: u64, chars: u64) -> Option<f64> {
    live_token_rate(Duration::from_millis(milliseconds), chars as f64 / 4.)
}

macro_rules! thread_ext_rate_case {
    ($name:ident, $ms:expr, $chars:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(thread_ext_rate($ms, $chars), $expected);
        }
    };
}

thread_ext_rate_case!(thread_ext_rate_too_early, 0, 100, None);
thread_ext_rate_case!(thread_ext_rate_just_under_min_elapsed, 249, 100, None);
thread_ext_rate_case!(thread_ext_rate_too_few_chars, 250, 3, None);
thread_ext_rate_case!(thread_ext_rate_zero_chars, 1000, 0, None);
thread_ext_rate_case!(thread_ext_rate_minimum, 250, 4, Some(4.0));
thread_ext_rate_case!(thread_ext_rate_one_second, 1000, 40, Some(10.0));
thread_ext_rate_case!(thread_ext_rate_half_second, 500, 40, Some(20.0));
thread_ext_rate_case!(thread_ext_rate_two_seconds, 2000, 8, Some(1.0));
thread_ext_rate_case!(thread_ext_rate_quarter_second, 250, 100, Some(100.0));

fn thread_ext_mode_option(current: &str, choices: &[(&str, &str)]) -> ThreadOption {
    ThreadOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: OptionCategory::Mode,
        current: current.to_string().into(),
        choices: choices
            .iter()
            .map(|(value, name)| choice_named(value, name))
            .collect(),
        source: OptionSource::ConfigOption,
    }
}

#[test]
fn thread_ext_preferred_mode_moves_restrictive_current_to_first_candidate() {
    let option =
        thread_ext_mode_option("ask", &[("ask", "Ask"), ("auto", "Auto"), ("code", "Code")]);
    assert_eq!(
        preferred_mode_choice(&option, &["auto", "code"], &["ask"]).as_deref(),
        Some("auto")
    );
}

#[test]
fn thread_ext_preferred_mode_skips_missing_candidates() {
    let option = thread_ext_mode_option("ask", &[("ask", "Ask"), ("code", "Code")]);
    assert_eq!(
        preferred_mode_choice(&option, &["missing", "code"], &["ask"]).as_deref(),
        Some("code")
    );
}

#[test]
fn thread_ext_preferred_mode_leaves_safe_current_alone() {
    let option = thread_ext_mode_option(
        "auto",
        &[("ask", "Ask"), ("auto", "Auto"), ("code", "Code")],
    );
    assert_eq!(
        preferred_mode_choice(&option, &["auto", "code"], &["ask"]),
        None
    );
}

#[test]
fn thread_ext_preferred_mode_compares_current_case_insensitively() {
    let option = thread_ext_mode_option("ASK", &[("ask", "Ask"), ("auto", "Auto")]);
    assert_eq!(
        preferred_mode_choice(&option, &["auto"], &["ask"]).as_deref(),
        Some("auto")
    );
}

#[test]
fn thread_ext_preferred_mode_checks_restrictive_choice_name() {
    let option = thread_ext_mode_option("Think", &[("plan", "Think"), ("auto", "Auto")]);
    assert_eq!(
        preferred_mode_choice(&option, &["auto"], &["plan"]).as_deref(),
        Some("auto")
    );
}

#[test]
fn thread_ext_preferred_mode_matches_candidate_name() {
    let option = thread_ext_mode_option("ask", &[("ask", "Ask"), ("auto", "Auto")]);
    assert_eq!(
        preferred_mode_choice(&option, &["AUTO"], &["ask"]).as_deref(),
        Some("auto")
    );
}

#[test]
fn thread_ext_preferred_mode_without_candidates_is_none() {
    let option = thread_ext_mode_option("ask", &[("ask", "Ask"), ("auto", "Auto")]);
    assert_eq!(preferred_mode_choice(&option, &[], &["ask"]), None);
}

#[test]
fn thread_ext_preferred_mode_without_choices_is_none() {
    let option = thread_ext_mode_option("ask", &[]);
    assert_eq!(preferred_mode_choice(&option, &["auto"], &["ask"]), None);
}

#[test]
fn thread_ext_preferred_mode_unknown_current_is_not_restrictive() {
    let option = thread_ext_mode_option("ask", &[("ask", "Ask"), ("auto", "Auto")]);
    let mut unknown = option;
    unknown.current = "other".into();
    assert_eq!(preferred_mode_choice(&unknown, &["auto"], &["ask"]), None);
}

fn thread_ext_path(path: &str) -> PathBuf {
    filesystem_path(PathBuf::from(path))
}

macro_rules! thread_ext_fs_path {
    ($name:ident, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(thread_ext_path($path), PathBuf::from($expected));
        }
    };
}

thread_ext_fs_path!(thread_ext_fs_plain_absolute, "/a/b.rs", "/a/b.rs");
thread_ext_fs_path!(thread_ext_fs_relative, "a/b.rs", "a/b.rs");
thread_ext_fs_path!(
    thread_ext_fs_file_url,
    "file:///code/app/a.rs",
    "/code/app/a.rs"
);
thread_ext_fs_path!(
    thread_ext_fs_file_url_spaces,
    "file:///code/app/a%20b.rs",
    "/code/app/a b.rs"
);
thread_ext_fs_path!(
    thread_ext_fs_file_url_unicode,
    "file:///code/%D0%BF.rs",
    "/code/п.rs"
);
thread_ext_fs_path!(
    thread_ext_fs_http_url,
    "https://example.com/a",
    "https://example.com/a"
);
thread_ext_fs_path!(thread_ext_fs_not_url, "not a url", "not a url");
thread_ext_fs_path!(thread_ext_fs_empty, "", "");
thread_ext_fs_path!(
    thread_ext_fs_remote_host,
    "file://host/code/a.rs",
    "file://host/code/a.rs"
);

#[test]
fn thread_ext_preferred_mode_returns_value_not_name_of_candidate() {
    let option = thread_ext_mode_option("ask", &[("ask", "Ask"), ("plan", "Think")]);
    assert_eq!(
        preferred_mode_choice(&option, &["THINK"], &["ask"]).as_deref(),
        Some("plan")
    );
}

#[test]
fn thread_ext_slash_command_invocations_preserve_odd_names() {
    let command = |name: &str| SlashCommand {
        name: name.to_string().into(),
        description: "".into(),
        hint: None,
    };
    assert_eq!(command("/x").invocation(), "//x");
    assert_eq!(command("$").invocation(), "$");
    assert_eq!(command("/").invocation(), "//");
    assert_eq!(command("a b").invocation(), "/a b");
}

#[test]
fn thread_ext_option_current_name_uses_first_matching_choice() {
    let option = option_with(
        "same",
        vec![
            choice_named("same", "First"),
            choice_named("same", "Second"),
        ],
    );
    assert_eq!(option.current_name().as_ref(), "First");
}

#[test]
fn thread_ext_option_current_name_can_be_empty_choice_name() {
    let option = option_with("v", vec![choice_named("v", "")]);
    assert_eq!(option.current_name().as_ref(), "");
}

#[test]
fn thread_ext_context_percent_tiny_fraction_rounds_down() {
    assert_eq!(
        ContextUsage {
            used: 1,
            size: u64::MAX
        }
        .percent(),
        0
    );
    assert_eq!(
        ContextUsage {
            used: 99,
            size: 100
        }
        .percent(),
        99
    );
    assert_eq!(
        ContextUsage {
            used: 101,
            size: 100
        }
        .percent(),
        100
    );
    assert_eq!(
        ContextUsage {
            used: 1000,
            size: 2000
        }
        .percent(),
        50
    );
}

#[test]
fn thread_ext_turn_stats_ignores_other_token_counts() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: Some(999),
        output_tokens: Some(5),
        cached_read_tokens: Some(999),
        cached_write_tokens: Some(999),
        total_tokens: Some(999),
        cost: Some(1.0),
        credits: None,
        generating: None,
        estimated_output_tokens: None,
    };
    assert_eq!(stats.tokens_per_second(), Some(2.5));
}

#[test]
fn thread_ext_turn_stats_subsecond_rate_keeps_fraction() {
    let stats = TurnStats {
        duration: Duration::from_millis(300),
        output_tokens: Some(1),
        ..TurnStats::default()
    };
    let rate = stats.tokens_per_second().unwrap();
    assert!((rate - (1.0 / 0.3)).abs() < 1e-9, "{rate}");
}

#[test]
fn thread_ext_subagents_progress_task_falls_back_to_task_field() {
    let subagent =
        &task_tool(json!({"progress": [{"id": "p", "task": "From task"}]})).subagents()[0];
    assert_eq!(subagent.task.as_ref(), "From task");
}

#[test]
fn thread_ext_subagents_result_assignment_replaces_progress_task() {
    let subagent = &task_tool(json!({
        "progress": [{"id": "p", "assignment": "Old task"}],
        "results": [{"id": "p", "assignment": "New task", "output": "done"}]
    }))
    .subagents()[0];
    assert_eq!(subagent.task.as_ref(), "New task");
    assert_eq!(subagent.output.as_deref(), Some("done"));
}

#[test]
fn thread_ext_subagents_result_description_fills_empty_task() {
    let subagent = &task_tool(json!({
        "progress": [{"id": "p"}],
        "results": [{"id": "p", "description": "Described"}]
    }))
    .subagents()[0];
    assert_eq!(subagent.task.as_ref(), "Described");
}

#[test]
fn thread_ext_subagents_result_matches_progress_by_index() {
    let subagents = task_tool(json!({
        "progress": [{"index": 2, "agent": "worker"}],
        "results": [{"index": 2, "output": "finished", "exitCode": 0}]
    }))
    .subagents();
    assert_eq!(subagents.len(), 1);
    assert_eq!(subagents[0].id.as_ref(), "2");
    assert_eq!(subagents[0].status, SubagentStatus::Completed);
    assert_eq!(subagents[0].output.as_deref(), Some("finished"));
}

#[test]
fn thread_ext_subagents_result_without_id_gets_index_zero() {
    let subagent = &task_tool(json!({"results": [{"description": "Only one"}]})).subagents()[0];
    assert_eq!(subagent.id.as_ref(), "0");
    assert_eq!(subagent.agent.as_ref(), "agent");
    assert_eq!(subagent.task.as_ref(), "Only one");
    assert_eq!(subagent.status, SubagentStatus::Completed);
}

#[test]
fn thread_ext_subagents_later_result_overrides_earlier_one() {
    let subagent = &task_tool(json!({"results": [
        {"id": "x", "output": "first", "exitCode": 0},
        {"id": "x", "error": "second", "exitCode": 1}
    ]}))
    .subagents()[0];
    assert_eq!(subagent.status, SubagentStatus::Failed);
    assert_eq!(subagent.output.as_deref(), Some("second"));
}

#[test]
fn thread_ext_subagents_result_overwrites_tokens_and_model() {
    let subagent = &task_tool(json!({
        "progress": [{"id": "x", "tokens": 10, "resolvedModel": "a/old", "durationMs": 5}],
        "results": [{"id": "x", "tokens": 20, "resolvedModel": "b/new", "durationMs": 9}]
    }))
    .subagents()[0];
    assert_eq!(subagent.tokens, 20);
    assert_eq!(subagent.model.as_deref(), Some("b/new"));
    assert_eq!(subagent.duration, Some(Duration::from_millis(9)));
}

#[test]
fn thread_ext_subagents_result_fills_thinking_role_context_and_cost() {
    let subagent = &task_tool(json!({
        "results": [{
            "id": "x",
            "resolvedThinkingLevel": " high ",
            "modelRole": " slow ",
            "contextTokens": 7,
            "contextWindow": 70,
            "usage": {"cost": {"total": 1.25}},
            "cost": 9.0
        }]
    }))
    .subagents()[0];
    assert_eq!(subagent.thinking.as_deref(), Some("high"));
    assert_eq!(subagent.role.as_deref(), Some("slow"));
    assert_eq!(subagent.context, Some(ContextUsage { used: 7, size: 70 }));
    assert_eq!(subagent.cost, Some(1.25));
}

#[test]
fn thread_ext_subagents_progress_cost_falls_back_to_usage_total() {
    let subagent = &task_tool(json!({"progress": [{
        "id": "x", "usage": {"cost": {"total": 0.75}}
    }]}))
    .subagents()[0];
    assert_eq!(subagent.cost, Some(0.75));
}

#[test]
fn thread_ext_subagents_progress_direct_cost_wins() {
    let subagent = &task_tool(json!({"progress": [{
        "id": "x", "cost": 0.25, "usage": {"cost": {"total": 9.0}}
    }]}))
    .subagents()[0];
    assert_eq!(subagent.cost, Some(0.25));
}

#[test]
fn thread_ext_subagents_recent_tools_format_name_and_args() {
    let subagent = &task_tool(json!({"progress": [{"id": "x", "recentTools": [
        {"tool": "grep", "args": "TODO"},
        {"tool": "  "},
        {"intent": "Read"},
        {"tool": "bash", "args": 4}
    ]}]}))
    .subagents()[0];
    assert_eq!(
        subagent.recent_tools,
        vec![
            SharedString::from("grep TODO"),
            SharedString::from("Read"),
            SharedString::from("bash"),
        ]
    );
}

#[test]
fn thread_ext_subagents_result_clears_fallback_flag_when_false() {
    let subagent = &task_tool(json!({
        "progress": [{"id": "x", "resolvedModelIsFallback": true}],
        "results": [{"id": "x", "resolvedModelIsFallback": false}]
    }))
    .subagents()[0];
    assert!(!subagent.model_is_fallback);
}

#[test]
fn thread_ext_subagents_non_array_progress_and_results_are_empty() {
    assert!(
        task_tool(json!({"progress": {"id": "x"}}))
            .subagents()
            .is_empty()
    );
    assert!(task_tool(json!({"results": "none"})).subagents().is_empty());
}

#[test]
fn thread_ext_subagents_result_with_zero_index_overrides_progress() {
    let subagents = task_tool(json!({
        "progress": [{"index": 0, "agent": "a"}],
        "results": [{"index": 0, "output": "done"}]
    }))
    .subagents();
    assert_eq!(subagents.len(), 1);
    assert_eq!(subagents[0].output.as_deref(), Some("done"));
}

#[test]
fn thread_ext_computed_diff_deferred_shows_the_lines_it_replaces() {
    let previous = ComputedDiff::new(file_diff(Some("a\n"), "b\nc\n"));
    let deferred =
        ComputedDiff::deferred(file_diff(Some("a\n"), "b\nd\n")).replacing(Some(&previous));
    assert_eq!(deferred.state, DiffState::Pending);
    assert_eq!(deferred.added, previous.added);
    assert_eq!(deferred.removed, previous.removed);
    assert_eq!(deferred.lines, previous.lines);
    assert_eq!(deferred.file.new_text, "b\nd\n");
    assert_eq!(deferred.path(), Path::new("/code/a.rs"));
}

#[test]
fn thread_ext_computed_diff_deferred_is_pending() {
    let file = FileDiff {
        path: PathBuf::from("/code/big.txt"),
        old_text: None,
        new_text: "a".into(),
    };
    let computed = ComputedDiff::deferred(file);
    assert_eq!(computed.state, DiffState::Pending);
    assert_eq!(computed.added, 0);
    assert_eq!(computed.removed, 0);
    assert_eq!(computed.lines.len(), 1);
    assert!(matches!(&computed.lines[0], DiffLine::Hunk(note) if note.as_str() == "Comparing…"));
    assert_eq!(computed.path(), Path::new("/code/big.txt"));
}

#[test]
fn thread_ext_computed_diff_deferred_counts_old_and_new_text() {
    let old = "a".repeat(MAX_DIFF_BYTES / 2);
    let new = "b".repeat(MAX_DIFF_BYTES / 2);
    let file = FileDiff {
        path: PathBuf::from("/code/big.txt"),
        old_text: Some(old.clone()),
        new_text: new.clone(),
    };
    let computed = ComputedDiff::deferred(file);
    assert_eq!(computed.state, DiffState::Pending);
    assert!(computed.has_texts(Some(old.as_str()), new.as_str()));
}

#[test]
fn thread_ext_computed_diff_deferred_exactly_max_is_pending() {
    let file = FileDiff {
        path: PathBuf::from("/code/max.txt"),
        old_text: None,
        new_text: "a".repeat(MAX_DIFF_BYTES),
    };
    let computed = ComputedDiff::deferred(file);
    assert_eq!(computed.state, DiffState::Pending);
    assert!(matches!(&computed.lines[0], DiffLine::Hunk(note) if note.as_str() == "Comparing…"));
}

#[test]
fn thread_ext_computed_diff_deferred_over_max_is_too_large() {
    let file = FileDiff {
        path: PathBuf::from("/code/huge.txt"),
        old_text: None,
        new_text: "a".repeat(MAX_DIFF_BYTES + 1),
    };
    let computed = ComputedDiff::deferred(file);
    assert_eq!(computed.state, DiffState::TooLarge);
    assert_eq!(computed.added, 0);
    assert_eq!(computed.removed, 0);
    assert_eq!(computed.lines.len(), 1);
    assert!(matches!(
        &computed.lines[0],
        DiffLine::Hunk(note) if note.as_str() == "Too large to compare line by line (3 MB)"
    ));
}

#[test]
fn thread_ext_computed_diff_empty_files_are_ready_with_no_lines() {
    let computed = ComputedDiff::deferred(FileDiff {
        path: PathBuf::from("/code/empty.txt"),
        old_text: Some(String::new()),
        new_text: String::new(),
    });
    assert_eq!(computed.state, DiffState::Ready);
    assert!(computed.lines.is_empty());
    assert_eq!((computed.added, computed.removed), (0, 0));
}

#[test]
fn thread_ext_provider_groups_leave_mixed_routes_alone() {
    let choices = vec![choice_named("a/x", "AX"), choice_named("plain", "Plain")];
    assert!(
        with_provider_groups(choices)
            .iter()
            .all(|choice| choice.group.is_none())
    );
}

#[test]
fn thread_ext_provider_groups_keep_existing_groups() {
    let mut grouped = choice_named("a/x", "AX");
    grouped.group = Some("Given".into());
    let choices = vec![grouped, choice_named("b/y", "BY")];
    let result = with_provider_groups(choices);
    assert_eq!(result[0].group.as_deref(), Some("Given"));
    assert_eq!(result[1].group, None);
}

#[test]
fn thread_ext_provider_groups_need_both_sides() {
    for value in ["/x", "x/", "/"] {
        let choices = vec![choice_named(value, "N")];
        assert_eq!(with_provider_groups(choices)[0].group, None, "{value}");
    }
}

#[test]
fn thread_ext_legacy_models_need_string_current_model_id() {
    assert!(
        legacy_models(&json!({"models": {
            "currentModelId": 7,
            "availableModels": [{"modelId": "a"}]
        }}))
        .is_none()
    );
    assert!(
        legacy_models(&json!({"models": {
            "currentModelId": "a",
            "availableModels": {"modelId": "a"}
        }}))
        .is_none()
    );
}

#[test]
fn thread_ext_legacy_models_skip_non_object_entries() {
    let option = legacy_models(&json!({"models": {
        "currentModelId": "a",
        "availableModels": [null, 4, "text", {"modelId": "a", "description": "  "}]
    }}))
    .unwrap();
    assert_eq!(option.choices.len(), 1);
    assert_eq!(option.choices[0].value.as_ref(), "a");
    assert_eq!(option.choices[0].description, None);
}

#[test]
fn thread_ext_legacy_models_unknown_current_shows_current_value() {
    let option = legacy_models(&json!({"models": {
        "currentModelId": "missing",
        "availableModels": [{"modelId": "a", "name": "A"}]
    }}))
    .unwrap();
    assert_eq!(option.current_name().as_ref(), "missing");
}

#[test]
fn thread_ext_legacy_models_trim_current_model_id() {
    let option = legacy_models(&json!({"models": {
        "currentModelId": " a ",
        "availableModels": [{"modelId": "a"}]
    }}))
    .unwrap();
    assert_eq!(option.current.as_ref(), " a ");
}

fn ask_to_run_tests(launcher: &FakeLauncher) {
    ask_agent_to_run_tests(&launcher.agent());
}

fn ask_agent_to_run_tests(agent: &FakeAgentHandle) {
    agent.ask(
        "permission-1",
        "session/request_permission",
        json!({
            "sessionId": "session-1",
            "toolCall": {"toolCallId": "run-1", "title": "pnpm test", "kind": "execute", "status": "pending"},
            "options": [{"optionId": "allow", "name": "Allow once", "kind": "allow_once"}],
        }),
    );
}

fn allow_the_request(thread: &Entity<AgentThread>, cx: &mut TestAppContext) {
    let request_id = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        thread.permissions[0].request_id.clone()
    });
    thread.update(cx, |thread, cx| {
        thread.answer_permission(&request_id, Some("allow".into()), cx)
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn answering_a_request_made_between_turns_leaves_the_agent_idle(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_harness(Harness::Codex, &launcher, Some("go"), None, cx);
    cx.run_until_parked();

    ask_to_run_tests(&launcher);
    cx.run_until_parked();
    allow_the_request(&thread, cx);

    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn answering_a_request_does_not_restart_the_turn_timer(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, Some("go"), None, cx);
    cx.run_until_parked();
    let ThreadStatus::Working { since: before } =
        thread.read_with(cx, |thread, _| thread.status.clone())
    else {
        panic!("the turn runs");
    };

    ask_to_run_tests(&launcher);
    cx.run_until_parked();
    allow_the_request(&thread, cx);

    thread.read_with(cx, |thread, _| {
        let ThreadStatus::Working { since } = &thread.status else {
            panic!("the turn runs again");
        };
        assert!(
            *since >= before,
            "the time waiting for the user is left out of the turn's time"
        );
        assert!(
            since.duration_since(before) < Duration::from_secs(1),
            "answering the request does not restart the turn timer"
        );
    });
}

#[gpui::test]
async fn user_waiting_is_left_out_of_turn_time_and_rate(cx: &mut TestAppContext) {
    let pending_prompt = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let pending_prompt = pending_prompt.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => *pending_prompt.lock() = Some(id.clone()),
                _ => {}
            }
        }
    }));
    let thread = start_harness(Harness::Codex, &launcher, Some("go"), None, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(4));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "x".repeat(400)}}),
    );
    ask_agent_to_run_tests(&launcher.agent());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(6));
    thread.update(cx, |thread, _| {
        let turn = thread.turn.as_mut().expect("the turn runs");
        turn.started = Instant::now() - Duration::from_secs(10);
        turn.waiting_since = Some(Instant::now() - Duration::from_secs(6));
    });
    allow_the_request(&thread, cx);

    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
        let rate = thread.live_tokens_per_second().expect("a live rate");
        assert!((20.0..30.0).contains(&rate), "{rate}");
    });

    let prompt = pending_prompt.lock().clone().expect("a prompt waits");
    launcher.agent().respond(
        &prompt,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 10, "outputTokens": 50, "totalTokens": 60}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let stats = thread.last_turn.clone().expect("the turn's numbers");
        assert!(
            stats.duration >= Duration::from_secs(3) && stats.duration < Duration::from_secs(5),
            "{:?}",
            stats.duration
        );
        let rate = stats.tokens_per_second().expect("a turn rate");
        assert!((10.0..15.0).contains(&rate), "{rate}");
    });
}

#[gpui::test]
async fn replayed_messages_with_their_own_ids_stay_apart(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();

    for (id, text) in [
        ("message-1", "first"),
        ("message-1", " half"),
        ("message-2", "second"),
    ] {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "user_message_chunk", "messageId": id,
                "content": {"type": "text", "text": text}}),
        );
    }
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first half", "user: second"]);
    });
}

#[gpui::test]
async fn a_turn_that_fails_after_a_reported_error_still_says_why(cx: &mut TestAppContext) {
    let turns = Arc::new(Mutex::new(0));
    let launcher = agent(move |message, agent| {
        let mut turns = turns.lock();
        *turns += 1;
        if *turns == 1 {
            agent.update(
                "session-1",
                json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                    "kind": "display_error", "message": "MCP server down"}}}),
            );
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        } else {
            agent.fail(&message["id"], "the model is overloaded");
        }
    });
    let thread = start(&launcher, Some("one"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("two".into(), cx));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert!(
            summary(thread)
                .iter()
                .any(|entry| entry.contains("the model is overloaded")),
            "{:?}",
            summary(thread)
        );
    });
}

#[gpui::test]
async fn a_failed_model_change_keeps_a_newer_choice(cx: &mut TestAppContext) {
    let first_change = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let first_change = first_change.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": config_options("auto")}),
                ),
                Some("session/set_config_option") => {
                    let value = message["params"]["value"].as_str().unwrap_or_default();
                    if value == "claude-sonnet-4.5" {
                        *first_change.lock() = Some(id.clone());
                    } else {
                        agent.respond(id, json!({"configOptions": config_options(value)}));
                    }
                }
                _ => {}
            }
        }
    }));
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-sonnet-4.5".into(), cx)
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-opus".into(), cx)
    });
    cx.run_until_parked();
    let pending = first_change.lock().take().expect("the first change waits");
    launcher.agent().fail(&pending, "not available");
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.as_ref()),
            Some("claude-opus")
        );
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice { text, kind }) if kind.is_error() && text.contains("not available")
        ));
    });
}

fn quota_agent(
    on_request: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}}}),
        json!({"sessionId": "session-1"}),
        on_request,
    )
}

fn footer_limits(thread: &AgentThread) -> Option<Vec<(String, f32)>> {
    let report = crate::usage::agent_usage(&thread.agent_quota.as_ref()?.pools);
    Some(
        report
            .windows
            .iter()
            .map(|window| (window.label.to_string(), window.used_percent))
            .collect(),
    )
}

#[gpui::test]
async fn an_agent_that_tells_its_limits_is_asked_for_them(cx: &mut TestAppContext) {
    let launcher = quota_agent(|message, agent| {
        if method(message) == Some("quota/status") {
            agent.respond(&message["id"], json!({"pools": []}));
        }
    });
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "quota/status").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.features.quota, Some(true));
        assert_eq!(footer_limits(thread), Some(Vec::new()));
    });

    launcher
        .agent()
        .send(json!({"jsonrpc": "2.0", "method": "quota/status_update",
        "params": {"pools": crate::usage::tests::claude_pools()}}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            footer_limits(thread),
            Some(vec![("5h".to_string(), 2.), ("Weekly".to_string(), 69.)])
        );
    });
}

#[gpui::test]
async fn limits_an_agent_cannot_tell_keep_the_last_numbers(cx: &mut TestAppContext) {
    let launcher = quota_agent(|message, agent| match method(message) {
        Some("quota/status") => agent.fail(&message["id"], "no account"),
        Some("session/prompt") => agent.respond(&message["id"], json!({"stopReason": "end_turn"})),
        _ => {}
    });
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(footer_limits(thread), Some(Vec::new()));
    });
    launcher
        .agent()
        .send(json!({"jsonrpc": "2.0", "method": "quota/status_update",
        "params": {"pools": crate::usage::tests::claude_pools()}}));
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "quota/status").len(), 2);
    thread.read_with(cx, |thread, _| {
        assert_eq!(footer_limits(thread).map(|limits| limits.len()), Some(2));
        assert!(
            !thread.agent_quota.as_ref().unwrap().is_stale,
            "one failure does not make the numbers old"
        );
    });

    cx.executor().advance_clock(QUOTA_REFRESH_INTERVAL);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.agent_quota.as_ref().unwrap().is_stale);
    });
    for _ in 0..2 {
        cx.executor().advance_clock(QUOTA_REFRESH_INTERVAL);
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        assert_eq!(footer_limits(thread).map(|limits| limits.len()), Some(2));
        assert!(thread.agent_quota.as_ref().unwrap().is_stale);
    });
}

#[gpui::test]
async fn the_plan_follows_the_sign_in_of_the_agent(cx: &mut TestAppContext) {
    let launcher = quota_agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let sign_in = |identity: Value, cx: &mut TestAppContext| {
        launcher
            .agent()
            .send(json!({"jsonrpc": "2.0", "method": "_auth/status_update",
            "params": {"authStatus": identity}}));
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| thread.agent_plan.clone())
    };
    let max = json!({"kind": "account", "label": "Claude Max", "account": {"plan": "max"}});
    assert_eq!(sign_in(max, cx).as_deref(), Some("Max"));
    let signed_out = json!({"kind": "none", "label": "Not logged in"});
    assert_eq!(sign_in(signed_out, cx), None);
}

#[gpui::test]
async fn limits_that_did_not_change_draw_nothing_again(cx: &mut TestAppContext) {
    let launcher = quota_agent(|message, agent| {
        if method(message) == Some("quota/status") {
            agent.respond(
                &message["id"],
                json!({"pools": crate::usage::tests::claude_pools()}),
            );
        }
    });
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    let notified = Rc::new(std::cell::Cell::new(0));
    let _observation = cx.update(|cx| {
        let notified = notified.clone();
        cx.observe(&thread, move |_, _| notified.set(notified.get() + 1))
    });
    let push = |pools: Value| {
        launcher
            .agent()
            .send(json!({"jsonrpc": "2.0", "method": "quota/status_update",
            "params": {"pools": pools}}))
    };
    push(crate::usage::tests::claude_pools());
    cx.run_until_parked();
    assert_eq!(notified.get(), 0);

    let mut pools = crate::usage::tests::claude_pools();
    pools[0]["meters"][0]["usedPercent"] = json!(3);
    push(pools);
    cx.run_until_parked();
    assert_eq!(notified.get(), 1);
}

#[gpui::test]
async fn an_older_agent_is_not_asked_for_its_limits(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    thread.read_with(cx, |thread, _| assert_eq!(thread.features.quota, None));
    cx.run_until_parked();
    assert!(requests(&launcher, "quota/status").is_empty());
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.features.quota, Some(false));
        assert_eq!(thread.agent_quota, None);
    });
}

#[gpui::test]
async fn a_turn_that_hits_the_limit_says_so_in_plain_words(cx: &mut TestAppContext) {
    let launcher = quota_agent(|message, agent| match method(message) {
        Some("quota/status") => agent.respond(
            &message["id"],
            json!({"pools": crate::usage::tests::claude_pools()}),
        ),
        Some("session/prompt") => agent.send(json!({
            "jsonrpc": "2.0", "id": message["id"], "error": {
                "code": -32003, "message": "Quota exceeded", "data": {
                    "poolId": "plan", "meterId": "five_hour",
                    "resetsAt": "2099-12-25T05:50:00.000Z", "errorKind": "rate_limit",
                    "rateLimit": {"status": "rejected", "rateLimitType": "five_hour"}}}})),
        _ => {}
    });
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let Some(ThreadEntry::Notice { text, kind }) = thread.entries.last() else {
            panic!("no notice: {:?}", summary(thread));
        };
        assert_eq!(*kind, crate::thread::NoticeKind::LimitReached);
        assert!(
            text.starts_with("Claude Code reached its usage limit (5h). It resets on "),
            "{text}"
        );
        assert!(
            !text.contains("32003") && !text.contains("rejected"),
            "{text}"
        );
    });
}

/// What omp 19.8.14 answers without an account.
#[gpui::test]
async fn omp_without_an_account_is_set_up_in_a_terminal(cx: &mut TestAppContext) {
    let set_up = Arc::new(Mutex::new(false));
    let launcher = Arc::new(FakeLauncher::new({
        let set_up = set_up.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true},
                        "authMethods": [
                            {"id": "agent", "name": "Use existing local credentials"},
                            {"type": "terminal", "id": "terminal", "name": "Set up omp in terminal",
                                "description": "Launch the omp TUI to add provider keys.",
                                "args": ["--acp-terminal-auth"]}]}),
                ),
                Some("session/new") if *set_up.lock() => agent.respond(id, omp_session()),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "session-0", "configOptions": [
                        {"id": "thinking", "name": "Thinking", "category": "thought_level",
                            "type": "select", "currentValue": "off",
                            "options": [{"value": "off", "name": "Off"}]}]}),
                ),
                Some("session/prompt") if *set_up.lock() => {
                    agent.respond(id, json!({"stopReason": "end_turn"}))
                }
                Some("session/prompt") => agent.send(json!({
                    "jsonrpc": "2.0", "id": id, "error": {
                        "code": -32603, "message": "Internal error", "data": {
                            "details": "No model selected.\n\nUse /login, set an API key \
                                environment variable, or create \
                                /home/dev/.omp/agent/agent.db\n\nThen use /model to select a \
                                model."}}})),
                _ => {}
            }
        }
    }));
    let thread = start_harness(Harness::Omp, &launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "initialize")[0]["params"]["clientCapabilities"]["auth"]["terminal"],
        json!(true)
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in(), "{:?}", thread.status);
        assert_eq!(
            thread
                .features
                .auth_methods
                .iter()
                .map(|sign_in| (sign_in.id.as_ref(), sign_in.terminal_command.as_deref()))
                .collect::<Vec<_>>(),
            [("terminal", Some("kiro-cli --acp-terminal-auth"))]
        );
    });

    *set_up.lock() = true;
    thread.update(cx, |thread, cx| thread.sign_in("terminal".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        launcher.agents.lock().len(),
        2,
        "omp finds the account when it starts"
    );
    assert!(requests(&launcher, "authenticate").is_empty());
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["params"]["sessionId"], json!("session-1"));
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(
            summary(thread)
                .iter()
                .filter(|entry| entry.as_str() == "user: hello")
                .count(),
            1
        );
    });
}

#[gpui::test]
async fn omp_keeps_the_conversation_when_its_account_is_gone(cx: &mut TestAppContext) {
    let has_account = Arc::new(Mutex::new(true));
    let launcher = Arc::new(FakeLauncher::new({
        let has_account = has_account.clone();
        move |message, agent| {
            let id = &message["id"];
            let say = |kind: &str, text: &str| {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}),
                )
            };
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true},
                        "authMethods": [{"type": "terminal", "id": "terminal",
                            "name": "Set up omp in terminal", "args": ["--acp-terminal-auth"]}]}),
                ),
                Some("session/new") => agent.respond(id, omp_session()),
                Some("session/load") => {
                    say("user_message_chunk", "first");
                    say("agent_message_chunk", "one");
                    agent.respond(id, omp_session());
                }
                Some("session/prompt") if *has_account.lock() => {
                    say("agent_message_chunk", "one");
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                Some("session/prompt") => agent.send(json!({
                    "jsonrpc": "2.0", "id": id, "error": {
                        "code": -32603, "message": "Internal error", "data": {
                            "details": "No API key found for anthropic.\n\nUse /login, set an \
                                API key environment variable, or create \
                                /home/dev/.omp/agent/agent.db"}}})),
                _ => {}
            }
        }
    }));
    let thread = start_harness(Harness::Omp, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    *has_account.lock() = false;
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in(), "{:?}", thread.status)
    });

    *has_account.lock() = true;
    thread.update(cx, |thread, cx| thread.sign_in("terminal".into(), cx));
    cx.run_until_parked();
    assert_eq!(launcher.agents.lock().len(), 2);
    assert!(requests(&launcher, "session/new").is_empty());
    let loads = requests(&launcher, "session/load");
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0]["params"]["sessionId"], json!("session-1"));
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.queue.is_empty());
        assert_eq!(
            summary(thread)
                .into_iter()
                .filter(|entry| entry.starts_with("user: ") || entry.starts_with("agent: "))
                .collect::<Vec<_>>(),
            ["user: first", "agent: one", "user: second", "agent: one"]
        );
    });
}
