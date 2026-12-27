//! How a thread moves between starting, working, waiting and stopping, for
//! every way an agent, a user or a crash can get in between.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2115 lines")
)]

use super::{child_sessions::ChildState, sessions::PastSession, *};
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use gpui::TestAppContext;
use parking_lot::Mutex;
use serde_json::json;

fn option(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
    json!({
        "id": id,
        "name": id,
        "category": category,
        "type": "select",
        "currentValue": current,
        "options": values
            .iter()
            .map(|value| json!({"value": value, "name": value}))
            .collect::<Vec<_>>(),
    })
}

fn default_options() -> Value {
    json!([
        option("model", "model", "auto", &["auto", "opus", "haiku"]),
        option(
            "mode",
            "mode",
            "default",
            &[
                "default",
                "plan",
                "acceptEdits",
                "bypassPermissions",
                "agent"
            ],
        ),
        option(
            "effort",
            "thought_level",
            "default",
            &["default", "high", "xhigh"]
        ),
    ])
}

/// An agent that numbers its sessions, keeps each session's options, and
/// leaves whatever `hook` takes to it. Prompts stay open.
pub(super) fn agent(
    hook: impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    let sessions = Mutex::new(0);
    let options = Mutex::new(default_options());
    Arc::new(FakeLauncher::new(move |message, agent| {
        if hook(message, agent) {
            return;
        }
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {
                        "loadSession": true,
                        "promptCapabilities": {"image": true},
                        "sessionCapabilities": {"list": {}, "close": {}},
                    },
                }),
            ),
            Some("session/new") => {
                let mut sessions = sessions.lock();
                *sessions += 1;
                *options.lock() = default_options();
                agent.respond(
                    id,
                    json!({
                        "sessionId": format!("session-{sessions}"),
                        "configOptions": default_options(),
                    }),
                );
            }
            Some("session/load") => {
                *options.lock() = default_options();
                agent.respond(id, json!({"configOptions": default_options()}));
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
            _ => {}
        }
    }))
}

fn options_for(harness: Harness, model: Option<&str>) -> StartOptions {
    StartOptions {
        harness,
        command: AgentCommand {
            program: PathBuf::from("agent"),
            arguments: Vec::new(),
            environment: Vec::new(),
        },
        directory: PathBuf::from("/code/app"),
        model: model.map(|model| SharedString::from(model.to_string())),
        effort: None,
        mode: None,
        client_version: "0.0.0".into(),
    }
}

pub(super) fn start_with(
    harness: Harness,
    model: Option<&str>,
    prompt: Option<&str>,
    launcher: &Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    let prompt = prompt.map(ToOwned::to_owned);
    cx.new(|cx| AgentThread::start(options_for(harness, model), prompt, launcher, None, cx))
}

pub(super) fn start(launcher: &Arc<FakeLauncher>, cx: &mut TestAppContext) -> Entity<AgentThread> {
    let thread = start_with(Harness::ClaudeCode, None, None, launcher, cx);
    cx.run_until_parked();
    thread
}

pub(super) fn send(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) {
    thread.update(cx, |thread, cx| thread.send(text.into(), cx));
    cx.run_until_parked();
}

pub(super) fn requests(launcher: &FakeLauncher, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .cloned()
        .collect()
}

/// The text of every prompt sent, with its session.
pub(super) fn prompts(launcher: &FakeLauncher) -> Vec<(String, String)> {
    requests(launcher, "session/prompt")
        .iter()
        .map(|request| {
            (
                request["params"]["sessionId"].as_str().unwrap().to_string(),
                request["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

fn answers(launcher: &FakeLauncher, id: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| message["id"] == json!(id) && method(message).is_none())
        .cloned()
        .collect()
}

fn answer_prompt(launcher: &FakeLauncher, index: usize, stop_reason: &str) {
    let id = requests(launcher, "session/prompt")[index]["id"].clone();
    launcher
        .agent()
        .respond(&id, json!({"stopReason": stop_reason}));
}

pub(super) fn messages(thread: &AgentThread) -> Vec<String> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(format!("> {text}")),
            ThreadEntry::Assistant { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn notices(thread: &AgentThread) -> Vec<String> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::Notice { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

fn ask_permission(launcher: &FakeLauncher, id: &str, session: &str) {
    launcher.agent().ask(
        id,
        "session/request_permission",
        json!({
            "sessionId": session,
            "toolCall": {"toolCallId": format!("tool-of-{id}"), "title": "Run it"},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}],
        }),
    );
}

fn record_statuses(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> Arc<Mutex<Vec<&'static str>>> {
    let statuses = Arc::new(Mutex::new(Vec::new()));
    cx.update(|cx| {
        cx.subscribe(thread, {
            let statuses = statuses.clone();
            move |thread, event, cx| {
                if matches!(event, ThreadEvent::StatusChanged) {
                    statuses.lock().push(match thread.read(cx).status {
                        ThreadStatus::Starting => "starting",
                        ThreadStatus::Idle => "idle",
                        ThreadStatus::Working { .. } => "working",
                        ThreadStatus::NeedsApproval => "needs approval",
                        ThreadStatus::Failed(_) => "failed",
                        ThreadStatus::Closed(_) => "closed",
                    });
                }
            }
        })
        .detach()
    });
    statuses
}

pub(super) fn past_session(id: &str) -> PastSession {
    PastSession {
        id: id.to_string().into(),
        cwd: PathBuf::from("/code/app"),
        title: Some("Earlier".into()),
        updated_at: None,
    }
}

#[gpui::test]
async fn a_permission_outside_a_turn_returns_to_idle_once_answered(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    ask_permission(&launcher, "background", "session-1");
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        thread.answer_permission(&json!("background"), Some("yes".into()), cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
    send(&thread, "next", cx);
    assert_eq!(prompts(&launcher), [("session-1".into(), "next".into())]);
}

#[gpui::test]
async fn a_form_outside_a_turn_returns_to_idle_once_answered(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    launcher.agent().ask(
        "form",
        "elicitation/create",
        json!({"mode": "form", "sessionId": "session-1", "message": "Which?",
            "requestedSchema": {"type": "object", "properties": {
                "name": {"type": "string", "title": "Name"}}}}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        thread.answer_elicitation(&json!("form"), elicitation::ElicitationResponse::Cancel, cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn an_open_question_waits_for_an_answer_not_an_approval(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    launcher.agent().ask(
        "form",
        "elicitation/create",
        json!({"mode": "form", "sessionId": "session-1", "message": "Which?",
            "requestedSchema": {"type": "object", "properties": {
                "name": {"type": "string", "title": "Name"}}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.awaits_answer()));

    ask_permission(&launcher, "also", "session-1");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(!thread.awaits_answer()));
}

#[gpui::test]
async fn a_message_sent_beside_a_background_permission_starts_a_turn(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    ask_permission(&launcher, "background", "session-1");
    cx.run_until_parked();
    send(&thread, "go on", cx);
    assert_eq!(prompts(&launcher), [("session-1".into(), "go on".into())]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        assert_eq!(thread.permissions.len(), 1);
    });
    std::thread::sleep(Duration::from_millis(5));
    let prompt = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher.agent().respond(
        &prompt,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 1, "outputTokens": 1, "totalTokens": 2}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let duration = thread.last_turn.as_ref().map(|turn| turn.duration);
        assert!(
            duration.is_some_and(|duration| duration >= Duration::from_millis(5)),
            "the older question does not hold the turn up: {duration:?}"
        );
    });
}

#[gpui::test]
async fn an_approval_adds_only_its_wait_to_the_turns_start(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    let working_since = |cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| match thread.status {
            ThreadStatus::Working { since } => since,
            _ => panic!("the turn runs: {:?}", thread.status),
        })
    };
    let started = working_since(cx);
    std::thread::sleep(Duration::from_millis(5));
    let asked = std::time::Instant::now();
    ask_permission(&launcher, "ask", "session-1");
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(5));
    thread.update(cx, |thread, cx| {
        thread.answer_permission(&json!("ask"), Some("yes".into()), cx)
    });
    let waited = working_since(cx).duration_since(started);
    assert!(waited >= Duration::from_millis(5), "{waited:?}");
    assert!(waited <= asked.elapsed(), "{waited:?}");
}

fn start_tools(launcher: &FakeLauncher) {
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "bash", "title": "cargo test",
            "kind": "execute", "status": "in_progress"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read",
            "kind": "read", "status": "completed"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"state": "running"}, "capabilities": {"cancel": {}}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "grep", "title": "grep",
            "kind": "search", "status": "pending"}),
    );
}

fn tool_statuses(thread: &AgentThread) -> Vec<ToolCallStatus> {
    let own = ["bash", "read"].map(|id| thread.tool(id).unwrap().status);
    own.into_iter()
        .chain(
            thread
                .children
                .iter()
                .flat_map(|child| child.tools())
                .map(|tool| tool.status),
        )
        .collect()
}

#[gpui::test]
async fn stopping_closes_the_tools_that_still_ran(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    start_tools(&launcher);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    let statuses = |subagent| [ToolCallStatus::Failed, ToolCallStatus::Completed, subagent];
    // Claude Code's subagent may run on in the background, so only its adapter
    // says that it stopped.
    thread.read_with(cx, |thread, _| {
        assert_eq!(tool_statuses(thread), statuses(ToolCallStatus::Pending))
    });
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"state": "idle", "stopReason": "cancelled"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(tool_statuses(thread), statuses(ToolCallStatus::Failed))
    });

    // The agent's last word on a tool still counts.
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "bash", "status": "completed"}),
    );
    answer_prompt(&launcher, 0, "cancelled");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(
            tool_statuses(thread),
            [
                ToolCallStatus::Completed,
                ToolCallStatus::Completed,
                ToolCallStatus::Failed
            ]
        );
        assert!(!thread.children.any_running());
    });
}

#[gpui::test]
async fn a_tool_from_an_earlier_turn_survives_a_later_stop(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "first", "title": "sleep 60",
            "kind": "execute", "status": "in_progress"}),
    );
    cx.run_until_parked();
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("first").expect("the first command");
        assert_eq!(tool.status, ToolCallStatus::InProgress);
        assert!(tool.background);
    });
    send(&thread, "second", cx);
    answer_prompt(&launcher, 1, "cancelled");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let tool = thread.tool("first").expect("the first command");
        assert_eq!(tool.status, ToolCallStatus::InProgress);
        assert!(tool.background);
        assert!(thread.has_background_work());
    });
}

const REFUSED_BY_CLAUDE: &str = "The user doesn't want to proceed with this tool use. The tool use \
    was rejected (eg. if it was a file edit, the new_string was NOT written to the file).";

#[gpui::test]
async fn a_command_that_the_user_stopped_stays_stopped(cx: &mut TestAppContext) {
    let output =
        |text: &str| json!({"terminal_output_delta": {"terminal_id": "bash", "data": text}});
    let update = |meta: Value| json!({"sessionUpdate": "tool_call_update", "toolCallId": "bash", "_meta": meta});
    let stopped_by_claude = format!(
        "{REFUSED_BY_CLAUDE} Correction to the text above: this call was stopped while running."
    );
    let mut failed_in_claude =
        update(json!({"claudeCode": {"toolName": "Bash", "nonExecutionKind": "user-rejected"}}));
    failed_in_claude["status"] = json!("failed");
    let mut failed_in_codex = update(output("partial\n"));
    failed_in_codex["status"] = json!("failed");
    let cases = [
        (
            vec![update(output("partial\n"))],
            vec![update(output(&stopped_by_claude)), failed_in_claude],
        ),
        (Vec::new(), vec![failed_in_codex]),
        // omp and Kiro
        (
            vec![update(output("partial\n"))],
            vec![
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "bash", "status": "failed"}),
            ],
        ),
    ];
    for (before, after) in cases {
        let launcher = agent(|_, _| false);
        let thread = start(&launcher, cx);
        send(&thread, "build", cx);
        start_tools(&launcher);
        for update in before {
            launcher.agent().update("session-1", update);
        }
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.cancel(cx));
        for update in after {
            launcher.agent().update("session-1", update);
        }
        answer_prompt(&launcher, 0, "cancelled");
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            let tool = thread.tool("bash").unwrap();
            assert_eq!(tool.status, ToolCallStatus::Failed);
            assert_eq!(tool.failure, Some(ToolFailure::Cancelled));
            assert_eq!(tool.output.as_deref(), Some("partial\n"));
        });
    }
}

#[gpui::test]
async fn a_loaded_step_that_the_user_refused_says_so(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit", "kind": "edit",
            "status": "failed", "content": [
                {"type": "content", "content": {"type": "text", "text": REFUSED_BY_CLAUDE}}]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("edit").unwrap();
        assert_eq!(tool.failure, Some(ToolFailure::Denied));
        assert_eq!(tool.output, None);
    });
}

#[gpui::test]
async fn the_reason_of_a_failed_turn_has_no_terminal_codes(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    let id = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher.agent().fail(
        &id,
        "The app-server was killed.\n\u{1b}[2m17:49\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m out of memory",
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let notice = thread.entries.iter().find_map(|entry| match entry {
            ThreadEntry::Notice {
                text,
                kind: crate::thread::NoticeKind::Error,
            } => Some(text.to_string()),
            _ => None,
        });
        let notice = notice.expect("the failure is shown");
        assert!(
            notice.contains("The app-server was killed.\n17:49 ERROR out of memory"),
            "{notice:?}"
        );
    });
}

#[gpui::test]
async fn a_crash_closes_the_tools_that_still_ran(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    start_tools(&launcher);
    cx.run_until_parked();
    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert_eq!(
            tool_statuses(thread),
            [
                ToolCallStatus::Failed,
                ToolCallStatus::Completed,
                ToolCallStatus::Failed
            ]
        );
        assert_eq!(
            thread.children.get("child-1").unwrap().state,
            ChildState::Unknown
        );
    });
}

#[gpui::test]
async fn a_failed_turn_closes_its_tools(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    start_tools(&launcher);
    cx.run_until_parked();
    let id = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher.agent().fail(&id, "overloaded");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.tool("bash").unwrap().status, ToolCallStatus::Failed)
    });
}

/// Claude Code's adapter once its CLI has died: it answers a prompt of a
/// session it no longer has with "Resource not found".
fn lose_session(message: &Value, agent: &FakeAgentHandle) {
    agent.send(json!({"jsonrpc": "2.0", "id": message["id"],
        "error": {"code": -32002, "message": "Resource not found",
            "data": {"sessionId": "session-1"}}}));
}

fn methods(launcher: &FakeLauncher) -> Vec<String> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter_map(|message| match method(message)? {
            "session/set_config_option" => Some(format!(
                "{}={}",
                message["params"]["configId"].as_str().unwrap_or_default(),
                message["params"]["value"].as_str().unwrap_or_default()
            )),
            name @ ("session/load" | "session/prompt") => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
async fn a_session_the_agent_lost_is_loaded_again_and_the_message_sent_once_more(
    cx: &mut TestAppContext,
) {
    let prompted = Mutex::new(0);
    let launcher = agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return false;
        }
        let mut prompted = prompted.lock();
        *prompted += 1;
        match *prompted {
            1 => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "done"}}),
                );
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                true
            }
            2 => {
                lose_session(message, agent);
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "bypassPermissions".into(), cx)
    });
    cx.run_until_parked();
    send(&thread, "one", cx);
    send(&thread, "two", cx);

    let methods = methods(&launcher);
    let loaded = methods
        .iter()
        .position(|name| name == "session/load")
        .expect("the session is loaded again");
    assert_eq!(
        &methods[loaded..],
        ["session/load", "mode=bypassPermissions", "session/prompt"]
    );
    let two = ("session-1".to_string(), "two".to_string());
    assert_eq!(prompts(&launcher).last(), Some(&two));
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(thread.status, ThreadStatus::Working { .. }),
            "{:?}",
            thread.status
        );
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, .. } if text.contains("sent your message once more")
        )));
        assert_eq!(
            thread
                .entries
                .iter()
                .filter(
                    |entry| matches!(entry, ThreadEntry::User { text } if text.as_ref() == "two")
                )
                .count(),
            1
        );
    });
}

#[gpui::test]
async fn a_session_that_is_lost_again_fails_with_a_retry(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        let prompts = method(message) == Some("session/prompt");
        if prompts {
            lose_session(message, agent);
        }
        prompts
    });
    let thread = start(&launcher, cx);
    send(&thread, "one", cx);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(requests(&launcher, "session/prompt").len(), 2);
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(&thread.status, ThreadStatus::Failed(reason) if reason.contains("Resource not found")),
            "{:?}",
            thread.status
        );
    });
}

#[gpui::test]
async fn a_lost_session_that_cannot_be_loaded_fails_with_a_retry(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| match method(message) {
        Some("session/prompt") => {
            lose_session(message, agent);
            true
        }
        Some("session/load") => {
            agent.fail(&message["id"], "the file is gone");
            true
        }
        _ => false,
    });
    let thread = start(&launcher, cx);
    send(&thread, "one", cx);
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(&thread.status, ThreadStatus::Failed(reason) if reason.contains("the file is gone")),
            "{:?}",
            thread.status
        );
        assert!(thread.entries.iter().any(
            |entry| matches!(entry, ThreadEntry::User { text } if text.as_ref() == "one")
        ));
    });
}

#[gpui::test]
async fn a_message_whose_session_cannot_be_loaded_again_counts_as_unsent(cx: &mut TestAppContext) {
    let prompted = Mutex::new(0);
    let launcher = agent(move |message, agent| match method(message) {
        Some("session/prompt") => {
            let mut prompted = prompted.lock();
            *prompted += 1;
            if *prompted == 1 {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "done"}}),
                );
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            } else {
                lose_session(message, agent);
            }
            true
        }
        Some("session/load") => {
            agent.fail(&message["id"], "the file is gone");
            true
        }
        _ => false,
    });
    let thread = start(&launcher, cx);
    send(&thread, "one", cx);
    send(&thread, "two", cx);
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(&thread.status, ThreadStatus::Failed(_)),
            "{:?}",
            thread.status
        );
        let unsent = thread.untaken_messages();
        let texts: Vec<_> = unsent.iter().map(|message| message.text.as_ref()).collect();
        assert_eq!(texts, ["two"]);
    });
}

#[gpui::test]
async fn messages_typed_while_a_new_conversation_starts_reach_it_in_order(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let launcher = agent({
        let held = held.clone();
        let started = Mutex::new(0);
        move |message, _| {
            if method(message) != Some("session/new") {
                return false;
            }
            let mut started = started.lock();
            *started += 1;
            if *started == 1 {
                return false;
            }
            *held.lock() = Some(message["id"].clone());
            true
        }
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    send(&thread, "first", cx);
    send(&thread, "second", cx);
    assert!(prompts(&launcher).is_empty());
    let id = held.lock().take().unwrap();
    launcher
        .agent()
        .respond(&id, json!({"sessionId": "session-2"}));
    cx.run_until_parked();
    let first = ("session-2".to_string(), "first".to_string());
    let second = ("session-2".to_string(), "second".to_string());
    assert_eq!(prompts(&launcher), std::slice::from_ref(&first));
    thread.read_with(cx, |thread, _| assert_eq!(messages(thread), ["> first"]));
    end_turn(&launcher, cx);
    assert_eq!(prompts(&launcher), [first, second]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> first", "> second"]);
    });
}

pub(super) fn end_turn(launcher: &Arc<FakeLauncher>, cx: &mut TestAppContext) {
    let prompts = requests(launcher, "session/prompt");
    let id = prompts.last().expect("a turn runs")["id"].clone();
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

pub(super) fn held_load(fails: bool) -> (Arc<FakeLauncher>, impl Fn(&FakeLauncher)) {
    let held = Arc::new(Mutex::new(None));
    let launcher = agent({
        let held = held.clone();
        move |message, agent| {
            if method(message) != Some("session/load") {
                return false;
            }
            replay_history(agent, message["params"]["sessionId"].as_str().unwrap(), 1);
            *held.lock() = Some((
                message["id"].clone(),
                message["params"]["sessionId"].clone(),
            ));
            true
        }
    });
    (launcher, move |launcher: &FakeLauncher| {
        let (id, session) = held.lock().take().unwrap();
        let agent = launcher.agent();
        if fails {
            agent.fail(&id, "no such session");
        } else {
            replay_history(&agent, session.as_str().unwrap(), 2);
            agent.respond(&id, json!({"configOptions": default_options()}));
        }
    })
}

fn replay_history(agent: &FakeAgentHandle, session: &str, turn: usize) {
    agent.update(
        session,
        json!({"sessionUpdate": "user_message_chunk", "messageId": format!("user-{turn}"),
            "content": {"type": "text", "text": format!("question {turn}")}}),
    );
    agent.update(
        session,
        json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("agent-{turn}"),
            "content": {"type": "text", "text": format!("answer {turn}")}}),
    );
}

#[gpui::test]
async fn messages_typed_while_a_session_loads_come_after_its_history(cx: &mut TestAppContext) {
    let (launcher, finish) = held_load(false);
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    send(&thread, "go on", cx);
    send(&thread, "please", cx);
    assert!(prompts(&launcher).is_empty());
    finish(&launcher);
    cx.run_until_parked();
    let first = ("earlier".to_string(), "go on".to_string());
    let second = ("earlier".to_string(), "please".to_string());
    assert_eq!(prompts(&launcher), std::slice::from_ref(&first));
    end_turn(&launcher, cx);
    assert_eq!(prompts(&launcher), [first, second]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            [
                "> question 1",
                "answer 1",
                "> question 2",
                "answer 2",
                "> go on",
                "> please"
            ]
        );
    });
}

#[gpui::test]
async fn messages_typed_during_a_failed_switch_go_to_the_old_session(cx: &mut TestAppContext) {
    let (launcher, finish) = held_load(true);
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    send(&thread, "go on", cx);
    finish(&launcher);
    cx.run_until_parked();
    assert_eq!(prompts(&launcher), [("session-1".into(), "go on".into())]);
    thread.read_with(cx, |thread, _| assert_eq!(messages(thread), ["> go on"]));
}

fn choices(thread: &AgentThread) -> Vec<(String, String)> {
    thread
        .options
        .iter()
        .map(|option| (option.id.to_string(), option.current.to_string()))
        .collect()
}

fn choice_requests(launcher: &FakeLauncher) -> Vec<(String, String, String)> {
    requests(launcher, "session/set_config_option")
        .iter()
        .map(|request| {
            let text = |key: &str| request["params"][key].as_str().unwrap().to_string();
            (text("sessionId"), text("configId"), text("value"))
        })
        .collect()
}

fn choose(
    thread: &Entity<AgentThread>,
    option: &str,
    value: &'static str,
    cx: &mut TestAppContext,
) {
    thread.update(cx, |thread, cx| thread.set_option(option, value.into(), cx));
    cx.run_until_parked();
}

#[gpui::test]
async fn a_cleared_conversation_keeps_the_users_choices(cx: &mut TestAppContext) {
    for harness in [Harness::ClaudeCode, Harness::Codex] {
        let launcher = agent(|_, _| false);
        let thread = start_with(harness, Some("opus"), None, &launcher, cx);
        cx.run_until_parked();
        choose(&thread, "effort", "high", cx);
        let before = thread.read_with(cx, |thread, _| choices(thread));
        thread.update(cx, |thread, cx| thread.new_conversation(cx));
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.session_id(), Some("session-2"));
            assert_eq!(choices(thread), before, "{harness:?}");
        });
        let carried = choice_requests(&launcher)
            .into_iter()
            .filter(|(session, ..)| session == "session-2")
            .count();
        assert_eq!(carried, 3, "the agent is told, not only the footer");
    }
}

#[gpui::test]
async fn a_resumed_session_keeps_the_users_choices(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start_with(Harness::ClaudeCode, Some("opus"), None, &launcher, cx);
    cx.run_until_parked();
    // Turning approvals back on by hand must hold as well.
    choose(&thread, "mode", "default", cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            choices(thread),
            [
                ("model".into(), "opus".into()),
                ("mode".into(), "default".into()),
                ("effort".into(), "default".into())
            ]
        );
    });
}

#[gpui::test]
async fn the_thread_is_not_ready_before_its_options_are_set(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(Vec::new()));
    let launcher = agent({
        let held = held.clone();
        move |message, _| {
            let takes = method(message) == Some("session/set_config_option");
            if takes {
                held.lock().push(message["id"].clone());
            }
            takes
        }
    });
    let thread = start_with(Harness::ClaudeCode, Some("opus"), Some("hi"), &launcher, cx);
    let statuses = record_statuses(&thread, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting)
    });
    assert!(prompts(&launcher).is_empty());
    loop {
        let Some(id) = held.lock().pop() else {
            break;
        };
        launcher.agent().fail(&id, "not now");
        cx.run_until_parked();
    }
    assert_eq!(prompts(&launcher), [("session-1".into(), "hi".into())]);
    assert_eq!(*statuses.lock(), ["working"]);
}

#[gpui::test]
async fn a_hung_option_request_does_not_hold_the_first_prompt(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(Vec::new()));
    let launcher = agent({
        let held = held.clone();
        move |message, _| {
            if method(message) == Some("session/set_config_option") {
                held.lock().push(message["id"].clone());
                true
            } else {
                false
            }
        }
    });
    let thread = start_with(Harness::ClaudeCode, Some("opus"), Some("hi"), &launcher, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(prompts(&launcher), [("session-1".into(), "hi".into())]);
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
        assert_eq!(notices(thread).len(), 2, "{:?}", notices(thread));
    });
    for id in held.lock().clone() {
        launcher.agent().fail(&id, "not now");
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.current, "auto");
        assert!(thread.pending_choices.is_empty());
    });
}

#[gpui::test]
async fn clearing_a_restored_session_does_not_retry_the_old_one(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let stored = past_session("old");
    let thread = cx.new(|cx| {
        AgentThread::restore(
            options_for(Harness::ClaudeCode, None),
            stored,
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some("session-1"));
    });
    launcher.agent().exit();
    cx.run_until_parked();
    let stored = thread.read_with(cx, |thread, _| thread.stored_session());
    let retry = agent(|_, _| false);
    let retried = cx.new(|cx| match stored {
        Some(session) => AgentThread::restore(
            options_for(Harness::ClaudeCode, None),
            session,
            retry.clone(),
            None,
            cx,
        ),
        None => AgentThread::start(
            options_for(Harness::ClaudeCode, None),
            None,
            retry.clone(),
            None,
            cx,
        ),
    });
    cx.run_until_parked();
    assert!(
        requests(&retry, "session/load").is_empty(),
        "the cleared conversation is not loaded again"
    );
    drop(retried);
}

#[gpui::test]
async fn stopping_a_restore_leaves_no_replayed_user_message(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let launcher = agent({
        let held = held.clone();
        move |message, agent| {
            if method(message) == Some("session/load") {
                agent.update(
                    "old",
                    json!({"sessionUpdate": "user_message_chunk", "messageId": "replayed",
                        "content": {"type": "text", "text": "half a question"}}),
                );
                *held.lock() = Some(message["id"].clone());
                true
            } else {
                false
            }
        }
    });
    let stored = past_session("old");
    let thread = cx.new(|cx| {
        AgentThread::restore(
            options_for(Harness::ClaudeCode, None),
            stored.clone(),
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.has_conversation());
    });
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    let replayed = held.lock().clone().expect("session/load was held");
    launcher.agent().fail(&replayed, "stopped");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.has_conversation());
        assert_eq!(messages(thread), Vec::<String>::new());
        assert_eq!(thread.stored_session(), Some(stored));
    });
}

#[gpui::test]
async fn a_replayed_thought_has_unknown_duration(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.update(
                "old",
                json!({"sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "pondering"}}),
            );
        }
        false
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("old"), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let Some(ThreadEntry::Thought { text, duration, .. }) = thread
            .entries
            .iter()
            .find(|entry| matches!(entry, ThreadEntry::Thought { .. }))
        else {
            panic!("the thought was replayed");
        };
        assert_eq!(text.as_str(), "pondering");
        assert_eq!(*duration, Some(Duration::ZERO));
    });
}

#[gpui::test]
async fn a_replayed_call_that_never_ended_shows_as_stopped(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if method(message) == Some("session/load") {
            for id in ["quiet", "running"] {
                agent.update(
                    "old",
                    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Run",
                        "kind": "execute", "status": "in_progress"}),
                );
            }
        }
        false
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("old"), cx)
    });
    cx.run_until_parked();
    let state = |thread: &AgentThread, id: &str| {
        let tool = thread.tool(id).unwrap();
        (tool.status, tool.failure)
    };
    let stopped = (ToolCallStatus::Failed, Some(ToolFailure::Cancelled));
    thread.read_with(cx, |thread, _| {
        assert_eq!(state(thread, "quiet"), stopped);
        assert_eq!(state(thread, "running"), stopped);
    });

    launcher.agent().update(
        "old",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "running",
            "_meta": {"terminal_output_delta": {"data": "more"}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(state(thread, "running"), (ToolCallStatus::InProgress, None));
        assert_eq!(state(thread, "quiet"), stopped);
    });
}

#[gpui::test]
async fn an_empty_replayed_user_chunk_adds_no_message(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.update(
                "old",
                json!({"sessionUpdate": "user_message_chunk",
                    "content": {"type": "text", "text": ""},
                    "_meta": {"kiro": {"messageId": "steer-1", "source": "steer",
                        "steeringClearedIds": ["steer-1"]}}}),
            );
        }
        false
    });
    let thread = start_with(Harness::KiroCli, None, None, &launcher, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("old"), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::User { .. }))
        );
    });
}

#[gpui::test]
async fn replayed_messages_with_their_own_ids_stay_apart(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if method(message) == Some("session/load") {
            for (id, text) in [("a", "stop "), ("a", "that"), ("b", "do this")] {
                agent.update(
                    "earlier",
                    json!({"sessionUpdate": "user_message_chunk", "messageId": id,
                        "content": {"type": "text", "text": text}}),
                );
            }
        }
        false
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> stop that", "> do this"])
    });
}

#[gpui::test]
async fn an_echoed_message_is_shown_once(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build the parser", cx);
    let echo = |id: Option<&str>, text: &str| {
        let mut update = json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": text}});
        if let Some(id) = id {
            update["messageId"] = json!(id);
        }
        launcher.agent().update("session-1", update);
    };
    echo(Some("u1"), "build the ");
    echo(Some("u1"), "parser");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> build the parser"])
    });

    // A message the user did not type here, such as one a hook adds.
    echo(Some("u2"), "from elsewhere");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> build the parser", "> from elsewhere"])
    });

    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    send(&thread, "again", cx);
    echo(None, "again");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            ["> build the parser", "> from elsewhere", "> again"]
        )
    });
}

#[gpui::test]
async fn an_agent_that_ignores_stop_is_ended_by_the_second_one(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    thread.update(cx, |thread, cx| {
        thread.cancel(cx);
        thread.cancel(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(thread.status, ThreadStatus::Working { .. }),
            "a double press does not kill the agent"
        );
        assert!(notices(thread).is_empty());
    });

    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(notices(thread).len(), 1));
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Closed("Stopped".into()));
        assert_eq!(thread.session_id(), Some("session-1"));
        assert!(thread.connection.is_none());
    });
}

#[gpui::test]
async fn a_permission_asked_after_stop_is_turned_down(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    ask_permission(&launcher, "late", "session-1");
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher, "late")[0]["result"]["outcome"]["outcome"],
        "cancelled"
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.permissions.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
}

#[gpui::test]
async fn permissions_left_at_the_end_of_a_turn_are_answered(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    ask_permission(&launcher, "left", "session-1");
    cx.run_until_parked();
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher, "left")[0]["result"]["outcome"]["outcome"],
        "cancelled"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn a_background_subagents_permission_outlives_the_turn(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    start_tools(&launcher);
    ask_permission(&launcher, "child-ask", "child-1");
    cx.run_until_parked();
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    assert!(answers(&launcher, "child-ask").is_empty());
    thread.update(cx, |thread, cx| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        thread.answer_permission(&json!("child-ask"), Some("yes".into()), cx);
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn a_message_refuses_nothing_a_subagent_asks(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    start_tools(&launcher);
    for (id, session) in [("child-ask", "child-1"), ("own-ask", "session-1")] {
        launcher.agent().ask(
            id,
            "session/request_permission",
            json!({
                "sessionId": session,
                "toolCall": {"toolCallId": format!("tool-of-{id}"), "title": "Run it"},
                "options": [
                    {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "no", "name": "Reject", "kind": "reject_once"},
                ],
            }),
        );
    }
    cx.run_until_parked();
    send(&thread, "use pnpm", cx);
    assert!(answers(&launcher, "child-ask").is_empty());
    let own = answers(&launcher, "own-ask");
    assert_eq!(own.len(), 1, "the main conversation's request is refused");
    assert_eq!(own[0]["result"]["outcome"]["optionId"], "no");
}

#[gpui::test]
async fn a_request_the_agent_takes_back_leaves_no_card(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "build", cx);
    ask_permission(&launcher, "ask", "session-1");
    cx.run_until_parked();
    launcher
        .agent()
        .send(json!({"jsonrpc": "2.0", "method": "$/cancel_request",
        "params": {"requestId": "ask"}}));
    cx.run_until_parked();
    assert_eq!(answers(&launcher, "ask")[0]["error"]["code"], -32800);
    thread.read_with(cx, |thread, _| {
        assert!(thread.permissions.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
}

#[gpui::test]
async fn stopping_a_switch_returns_to_the_session_before_it(cx: &mut TestAppContext) {
    let (launcher, _finish) = held_load(false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(messages(thread), ["> hello"]);
    });
    send(&thread, "still here", cx);
    assert_eq!(
        prompts(&launcher)[1],
        ("session-1".into(), "still here".into())
    );
}

#[gpui::test]
async fn a_crash_during_a_switch_keeps_the_session_before_it(cx: &mut TestAppContext) {
    let (launcher, _finish) = held_load(false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(messages(thread), ["> hello"]);
    });
}

#[gpui::test]
async fn an_older_option_change_does_not_undo_a_newer_one(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(Vec::new()));
    let launcher = agent({
        let held = held.clone();
        move |message, _| {
            let takes = method(message) == Some("session/set_config_option")
                && message["params"]["configId"] == "model";
            if takes {
                held.lock().push(message["id"].clone());
            }
            takes
        }
    });
    let thread = start(&launcher, cx);
    choose(&thread, "model", "opus", cx);
    choose(&thread, "model", "haiku", cx);
    let model = |cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .unwrap()
                .current
                .to_string()
        })
    };
    let ids = held.lock().clone();
    // The answer to the first change names the model of the first change.
    launcher.agent().respond(
        &ids[0],
        json!({"configOptions": [option("model", "model", "opus", &["auto", "opus", "haiku"])]}),
    );
    cx.run_until_parked();
    assert_eq!(model(cx), "haiku");
    launcher.agent().fail(&ids[1], "no haiku today");
    cx.run_until_parked();
    assert_eq!(
        model(cx),
        "opus",
        "a failed change returns to the last one that worked"
    );

    held.lock().clear();
    choose(&thread, "model", "auto", cx);
    choose(&thread, "model", "haiku", cx);
    let ids = held.lock().clone();
    launcher.agent().fail(&ids[0], "no auto today");
    cx.run_until_parked();
    assert_eq!(
        model(cx),
        "haiku",
        "the older failure leaves the newer choice"
    );
    launcher.agent().fail(&ids[1], "no haiku today");
    cx.run_until_parked();
    assert_eq!(model(cx), "opus");
}

#[gpui::test]
async fn an_agents_own_mode_change_shows_on_a_mode_option(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.option(OptionCategory::Mode).unwrap().current, "plan")
    });
}

#[gpui::test]
async fn stopping_before_the_prompt_is_sent_sends_none(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let launcher = agent({
        let held = held.clone();
        move |message, _| {
            let takes = method(message) == Some("session/set_config_option")
                && message["params"]["configId"] == "effort"
                && held.lock().is_none();
            if takes {
                *held.lock() = Some(message["id"].clone());
            }
            takes
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "ultrathink about it", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    let id = held.lock().clone().unwrap();
    launcher
        .agent()
        .respond(&id, json!({"configOptions": default_options()}));
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty());
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(notices(thread), ["Stopped."]);
    });
}

/// Whether the agent of a dropped thread is let go while `act`'s request
/// stays unanswered.
fn lets_go(
    harness: Harness,
    act: impl FnOnce(&mut AgentThread, &mut Context<AgentThread>),
    cx: &mut TestAppContext,
) -> bool {
    let launcher = agent(|message, _| message["params"]["value"] == "none");
    let thread = start_with(harness, None, None, &launcher, cx);
    cx.run_until_parked();
    let connection = thread.read_with(cx, |thread, _| {
        Rc::downgrade(thread.connection.as_ref().unwrap())
    });
    thread.update(cx, act);
    cx.run_until_parked();
    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    connection.upgrade().is_none()
}

#[gpui::test]
async fn no_unanswered_request_keeps_a_dropped_threads_agent(cx: &mut TestAppContext) {
    assert!(
        lets_go(
            Harness::Codex,
            |thread, cx| thread.set_option("model", "none".into(), cx),
            cx
        ),
        "a change of model"
    );
    assert!(
        lets_go(Harness::Omp, |thread, cx| thread.fork_session(cx), cx),
        "a fork"
    );
    assert!(
        lets_go(
            Harness::Omp,
            |thread, cx| thread.refresh_omp_extensions(cx),
            cx
        ),
        "omp's extensions"
    );
    assert!(
        lets_go(
            Harness::Omp,
            |thread, cx| thread.toggle_omp_provider("mcp", false, cx),
            cx
        ),
        "an extension switch"
    );
    assert!(
        lets_go(
            Harness::KiroCli,
            |thread, cx| thread.compact_kiro(None, cx),
            cx
        ),
        "a Kiro command"
    );
    assert!(
        lets_go(
            Harness::KiroCli,
            |thread, cx| {
                thread.send("one".into(), cx);
                thread.send("two".into(), cx);
            },
            cx
        ),
        "a steered message"
    );
}

#[gpui::test]
async fn a_dead_agents_conversation_goes_on_in_a_new_one(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.stored_session(), None, "nothing to load yet")
    });
    send(&thread, "fix it", cx);
    launcher.agent().exit();
    cx.run_until_parked();
    let stored = thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        thread.stored_session().expect("a session to load again")
    });
    assert_eq!(stored.id, "session-1");
    assert_eq!(stored.cwd, PathBuf::from("/code/app"));
    assert_eq!(stored.title.as_deref(), Some("fix it"));

    let (launcher, finish) = held_load(false);
    let thread = cx.new(|cx| {
        AgentThread::restore(
            options_for(Harness::ClaudeCode, Some("opus")),
            stored.clone(),
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/new"), Vec::<Value>::new());
    send(&thread, "go on", cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting);
        assert_eq!(thread.title, "fix it");
    });
    assert_eq!(prompts(&launcher), []);

    finish(&launcher);
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [("session-1".to_string(), "go on".to_string())]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            [
                "> question 1",
                "answer 1",
                "> question 2",
                "answer 2",
                "> go on"
            ]
        );
        assert_eq!(choices(thread)[0].1, "opus");
        assert_eq!(thread.stored_session(), Some(stored));
    });
}

#[gpui::test]
async fn a_session_that_cannot_be_restored_can_be_tried_again(cx: &mut TestAppContext) {
    let (launcher, finish) = held_load(true);
    let session = past_session("old");
    let thread = cx.new(|cx| {
        AgentThread::restore(
            options_for(Harness::ClaudeCode, None),
            session.clone(),
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    finish(&launcher);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Failed(_)));
        assert_eq!(messages(thread), Vec::<String>::new());
        assert_eq!(thread.stored_session(), Some(session));
    });
}

#[gpui::test]
async fn a_tool_kiro_cancelled_or_denied_is_not_an_error(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start_with(Harness::KiroCli, None, None, &launcher, cx);
    cx.run_until_parked();
    send(&thread, "go", cx);
    for (id, reason) in [("a", "cancelled"), ("b", "denied"), ("c", "error")] {
        for update in [
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Run"}),
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": id,
                "status": "failed",
                "_meta": {"kiro": {"failureReason": reason}},
            }),
        ] {
            launcher.agent().update("session-1", update);
        }
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let failures = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => Some((tool.status, tool.failure)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            failures,
            [
                (ToolCallStatus::Failed, Some(ToolFailure::Cancelled)),
                (ToolCallStatus::Failed, Some(ToolFailure::Denied)),
                (ToolCallStatus::Failed, None),
            ]
        );
    });
}

#[gpui::test]
async fn a_tool_that_goes_on_after_stop_shows_what_became_of_it(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "a", "title": "Run",
            "status": "in_progress"}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "a", "status": "completed"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let Some(ThreadEntry::Tool(tool)) = thread.entries.last() else {
            panic!("no tool: {:?}", messages(thread));
        };
        assert_eq!(
            (tool.status, tool.failure),
            (ToolCallStatus::Completed, None)
        );
    });
}

#[gpui::test]
async fn a_message_typed_after_stop_waits_for_the_turn_to_end(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, _| thread.supports_steering = true);
    send(&thread, "one", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    send(&thread, "two", cx);
    assert_eq!(requests(&launcher, STEERING_METHOD), Vec::<Value>::new());
    answer_prompt(&launcher, 0, "cancelled");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher)
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
}

#[gpui::test]
async fn a_message_typed_after_stop_goes_before_the_ones_that_waited(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "one", cx);
    send(&thread, "queued", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    send(&thread, "two", cx);
    let sent = || {
        prompts(&launcher)
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
    };
    answer_prompt(&launcher, 0, "cancelled");
    cx.run_until_parked();
    assert_eq!(sent(), ["one", "two"]);
    answer_prompt(&launcher, 1, "end_turn");
    cx.run_until_parked();
    assert_eq!(sent(), ["one", "two", "queued"]);
}

fn report(launcher: &FakeLauncher, update: Value) {
    launcher.agent().update("session-1", update);
}

fn say(launcher: &FakeLauncher, text: &str) {
    report(
        launcher,
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

fn count_finished_turns(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> Arc<Mutex<usize>> {
    let finished = Arc::new(Mutex::new(0));
    cx.update(|cx| {
        cx.subscribe(thread, {
            let finished = finished.clone();
            move |_, event, _| {
                if matches!(event, ThreadEvent::TurnFinished) {
                    *finished.lock() += 1;
                }
            }
        })
        .detach()
    });
    finished
}

fn pass(seconds: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

fn is_working(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> bool {
    thread.read_with(cx, |thread, _| {
        matches!(thread.status, ThreadStatus::Working { .. })
    })
}

#[gpui::test]
async fn work_without_a_prompt_lasts_until_its_tools_end_and_it_is_quiet(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let statuses = record_statuses(&thread, cx);
    let finished = count_finished_turns(&thread, cx);
    report(
        &launcher,
        json!({"sessionUpdate": "tool_call", "toolCallId": "bash", "title": "sleep 12",
            "kind": "execute", "status": "in_progress"}),
    );
    cx.run_until_parked();
    pass(10, cx);
    assert!(is_working(&thread, cx), "its command still runs");

    report(
        &launcher,
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "bash", "status": "completed"}),
    );
    say(&launcher, "Done.");
    cx.run_until_parked();
    pass(2, cx);
    assert!(is_working(&thread, cx));
    pass(1, cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(notices(thread).is_empty());
    });
    pass(10, cx);
    assert_eq!(*statuses.lock(), ["working", "idle"]);
    assert_eq!(*finished.lock(), 1);
}

#[gpui::test]
async fn the_result_of_work_without_a_prompt_ends_it_at_once(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let finished = count_finished_turns(&thread, cx);
    say(&launcher, "The command ended.");
    report(
        &launcher,
        json!({"sessionUpdate": "usage_update", "used": 10, "size": 100}),
    );
    cx.run_until_parked();
    assert!(is_working(&thread, cx), "a usage report alone ends nothing");

    report(
        &launcher,
        json!({"sessionUpdate": "usage_update", "used": 12, "size": 100,
            "_meta": {"_claude/origin": {"kind": "task-notification"}}}),
    );
    cx.run_until_parked();
    assert!(!is_working(&thread, cx));
    assert_eq!(*finished.lock(), 1);
    pass(10, cx);
    assert_eq!(*finished.lock(), 1);
}

#[gpui::test]
async fn stop_cancels_work_without_a_prompt(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let finished = count_finished_turns(&thread, cx);
    report(
        &launcher,
        json!({"sessionUpdate": "tool_call", "toolCallId": "bash", "title": "sleep 100",
            "kind": "execute", "status": "in_progress"}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.tool("bash").unwrap().status, ToolCallStatus::Failed);
    });

    pass(3, cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(notices(thread), ["Stopped."]);
    });
    assert_eq!(*finished.lock(), 1);
}

#[gpui::test]
async fn a_message_sent_during_work_without_a_prompt_goes_out_once(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let finished = count_finished_turns(&thread, cx);
    say(&launcher, "The command ended.");
    cx.run_until_parked();
    send(&thread, "next", cx);
    assert_eq!(prompts(&launcher), [("session-1".into(), "next".into())]);

    pass(10, cx);
    assert!(is_working(&thread, cx), "the prompt is still open");
    answer_prompt(&launcher, 0, "end_turn");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(messages(thread), ["The command ended.", "> next"]);
    });
    assert_eq!(prompts(&launcher).len(), 1);
    assert_eq!(*finished.lock(), 1);
}

#[gpui::test]
async fn a_message_typed_while_work_without_a_prompt_stops_waits_for_its_end(
    cx: &mut TestAppContext,
) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    say(&launcher, "The command ended.");
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    send(&thread, "next", cx);
    assert!(prompts(&launcher).is_empty());

    pass(3, cx);
    assert_eq!(prompts(&launcher), [("session-1".into(), "next".into())]);
}

#[gpui::test]
async fn only_claude_codes_words_and_tools_start_work_without_a_prompt(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    for update in [
        json!({"sessionUpdate": "usage_update", "used": 10, "size": 100}),
        json!({"sessionUpdate": "session_info_update", "title": "Named"}),
        json!({"sessionUpdate": "available_commands_update", "availableCommands": []}),
        json!({"sessionUpdate": "config_option_update", "configOptions": default_options()}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "old", "status": "completed"}),
        json!({"sessionUpdate": "plan", "entries": []}),
    ] {
        report(&launcher, update);
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });

    let launcher = agent(|_, _| false);
    let codex = start_with(Harness::Codex, None, None, &launcher, cx);
    cx.run_until_parked();
    say(&launcher, "A late word.");
    cx.run_until_parked();
    codex.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn kiros_new_session_keeps_autopilot_off(cx: &mut TestAppContext) {
    let options =
        |autopilot: &str| json!([option("autopilot", "other", autopilot, &["on", "off"])]);
    let launcher = agent(move |message, agent| match method(message) {
        Some("session/new") => {
            agent.respond(
                &message["id"],
                json!({"sessionId": "kiro", "configOptions": options("off")}),
            );
            true
        }
        Some("session/set_config_option") => {
            let value = message["params"]["value"].as_str().unwrap();
            agent.respond(&message["id"], json!({"configOptions": options(value)}));
            true
        }
        _ => false,
    });
    let thread = start_with(Harness::KiroCli, None, None, &launcher, cx);
    cx.run_until_parked();
    let autopilot = |thread: &AgentThread| thread.options[0].current.to_string();
    thread.read_with(cx, |thread, _| assert_eq!(autopilot(thread), "yolo"));
    choose(&thread, "autopilot", "off", cx);
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(autopilot(thread), "off"));
    choose(&thread, "autopilot", "on", cx);
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(autopilot(thread), "on"));
}
