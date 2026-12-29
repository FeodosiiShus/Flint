use std::sync::Mutex;

use super::super::child_session_view::{SubagentClocks, SubagentState, listed_subagents};
use super::*;
use crate::{StopTurn, thread::child_sessions::ChildState};

/// Starts a subagent in the background and one the turn waits on, and lets the
/// test stop the turn. Claude Code reports the end of the one its interrupt
/// stops; neither agent says anything of the other.
fn agent_with_subagents(
    reports_foreground_end: bool,
    cancelled: Arc<Mutex<Vec<String>>>,
) -> Arc<FakeLauncher> {
    let prompt_id = Mutex::new(None);
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => {
                agent.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}))
            }
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                *prompt_id.lock().unwrap_or_else(|error| error.into_inner()) = Some(id.clone());
                for child in ["background", "foreground"] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "subagent_update", "sessionId": child,
                            "title": child, "capabilities": {"cancel": {}},
                            "state": {"state": "running"}}),
                    );
                    agent.update(
                        child,
                        json!({"sessionUpdate": "tool_call", "toolCallId": format!("{child}-tool"),
                            "title": "make", "kind": "execute", "status": "in_progress"}),
                    );
                }
            }
            Some("session/cancel") => {
                let session = message["params"]["sessionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let is_turn = session == "session-1";
                cancelled
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(session);
                if !is_turn {
                    return;
                }
                if reports_foreground_end {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "subagent_update", "sessionId": "foreground",
                            "state": {"state": "idle", "stopReason": "cancelled"}}),
                    );
                }
                if let Some(id) = prompt_id
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .take()
                {
                    agent.respond(&id, json!({"stopReason": "cancelled"}));
                }
            }
            _ => {}
        }
    }))
}

fn send_prompt(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("go".into(), cx));
    });
    cx.run_until_parked();
}

fn open_subagent(id: &str, cx: &mut VisualTestContext) {
    draw(cx);
    let index = (0..8)
        .find(|index| {
            let selector: &'static str =
                Box::leak(format!("thread-child-{index}-{id}").into_boxed_str());
            cx.debug_bounds(selector).is_some()
        })
        .unwrap_or_default();
    click_at(cx, &format!("thread-child-{index}-{id}"));
    draw(cx);
}

fn listed_states(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<(String, bool)> {
    view.read_with(cx, |view, cx| {
        listed_subagents(
            view.thread.read(cx),
            &SubagentClocks::default(),
            cx.background_executor().now(),
        )
        .into_iter()
        .map(|subagent| {
            (
                subagent.id.to_string(),
                subagent.state == SubagentState::Stopped,
            )
        })
        .collect()
    })
}

#[gpui::test]
async fn stop_leaves_claude_background_subagents_running(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let cancelled = Arc::new(Mutex::new(Vec::new()));
    let launcher = agent_with_subagents(true, cancelled.clone());
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    send_prompt(&view, cx);

    cx.dispatch_action(StopTurn);
    cx.run_until_parked();

    assert_eq!(
        listed_states(&view, cx),
        [
            ("background".to_string(), false),
            ("foreground".to_string(), true)
        ]
    );
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(thread.has_background_work(), "it must not be unloaded");
        let tool_of = |id: &str| {
            thread
                .children
                .get(id)
                .and_then(|child| child.tools().next())
                .map(|tool| tool.status)
        };
        assert_eq!(tool_of("background"), Some(ToolCallStatus::InProgress));
        assert_eq!(tool_of("foreground"), Some(ToolCallStatus::Failed));
    });

    open_subagent("foreground", cx);
    assert!(!has_bounds(cx, "stop-subagent-foreground"));
    click_at(cx, "subagent-back");
    open_subagent("background", cx);
    click_at(cx, "stop-subagent-background");
    assert_eq!(
        *cancelled.lock().unwrap_or_else(|error| error.into_inner()),
        ["session-1", "background"]
    );
    view.read_with(cx, |view, cx| {
        let state = view
            .thread
            .read(cx)
            .children
            .get("background")
            .map(|child| child.state);
        assert_eq!(state, Some(ChildState::Running), "only the agent ends it");
    });
}

#[gpui::test]
async fn stop_still_ends_every_codex_subagent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_with_subagents(false, Arc::new(Mutex::new(Vec::new())));
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    send_prompt(&view, cx);

    cx.dispatch_action(StopTurn);
    cx.run_until_parked();

    assert_eq!(
        listed_states(&view, cx),
        [
            ("background".to_string(), true),
            ("foreground".to_string(), true)
        ]
    );
    open_subagent("background", cx);
    assert!(!has_bounds(cx, "stop-subagent-background"));
}

fn shows_its_model_and_effort(harness: Harness, cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_with_subagents(true, Arc::new(Mutex::new(Vec::new())));
    let (view, cx) = open(harness, &launcher, &app_state, cx);
    send_prompt(&view, cx);
    open_subagent("background", cx);
    assert!(!has_bounds(cx, "subagent-model"), "{harness:?}");

    let option = |id: &str, category: &str, value: &str, name: &str| {
        json!({"id": id, "name": id, "category": category, "type": "select",
            "currentValue": value, "options": [{"value": value, "name": name}]})
    };
    launcher.agent().update(
        "background",
        json!({"sessionUpdate": "config_option_update", "configOptions": [
            option("model", "model", "small", "Small 2"),
            option("effort", "thought_level", "high", "High"),
        ]}),
    );
    cx.run_until_parked();
    draw(cx);

    assert_bounds(cx, "subagent-model");
    assert!(!has_bounds(cx, "subagent-model-line"));
    let listed = view.read_with(cx, |view, cx| {
        listed_subagents(
            view.thread.read(cx),
            &SubagentClocks::default(),
            cx.background_executor().now(),
        )
        .into_iter()
        .map(|subagent| subagent.model.map(|model| model.to_string()))
        .collect::<Vec<_>>()
    });
    assert_eq!(listed, [Some("Small 2".to_string()), None], "{harness:?}");
}

#[gpui::test]
async fn a_claude_subagent_shows_its_model_and_effort(cx: &mut TestAppContext) {
    shows_its_model_and_effort(Harness::ClaudeCode, cx);
}

#[gpui::test]
async fn a_codex_subagent_shows_its_model_and_effort(cx: &mut TestAppContext) {
    shows_its_model_and_effort(Harness::Codex, cx);
}

#[gpui::test]
async fn code_in_a_subagents_transcript_is_highlighted(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let registry = Arc::new(language::LanguageRegistry::test(cx.executor()));
    registry.add(language::rust_lang());
    let launcher = agent_with_subagents(true, Arc::new(Mutex::new(Vec::new())));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, _| {
            thread.language_registry = Some(registry);
        });
    });
    send_prompt(&view, cx);
    launcher.agent().update(
        "background",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "```rust\nfn main() {}\n```"}}),
    );
    cx.run_until_parked();
    open_subagent("background", cx);

    view.read_with(cx, |view, cx| {
        let opened = view.timeline.read(cx).opened.as_ref();
        let texts = &opened.expect("the transcript is open").texts;
        let highlighted = texts.values().any(|text| {
            let parsed = text.markdown.read(cx).parsed_markdown();
            parsed
                .languages_by_name
                .get(&SharedString::from("rust"))
                .is_some()
        });
        assert!(highlighted);
    });
}

#[gpui::test]
async fn a_finished_child_sessions_final_answer_is_not_shown_again_as_the_report(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    let answer = "The spec says X, and the scanner reads two files.";
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": answer}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "session_message", "messageId": "answer-1",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "content": [{"type": "text", "text": answer}]}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    open_subagent("child-1", cx);
    draw(cx);

    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    assert!(
        !has_bounds(cx, "thread-child-report-child-1"),
        "the conversation already ends with the answer {answer:?}"
    );
    assert!(
        !has_bounds(cx, "thread-child-report-text-child-1"),
        "the report repeats the final message"
    );
}

#[gpui::test]
async fn a_child_sessions_report_that_differs_only_in_whitespace_is_not_repeated(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "First line.\r\n\r\nSecond line.\r\n"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "session_message", "messageId": "answer-1",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "content": [{"type": "text", "text": "First line.\n\nSecond line."}]}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    open_subagent("child-1", cx);
    draw(cx);

    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    assert!(
        !has_bounds(cx, "thread-child-report-child-1"),
        "whitespace after the answer does not make the report new text"
    );
}

#[gpui::test]
async fn a_child_sessions_distinct_report_is_still_shown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "The spec says X."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "session_message", "messageId": "answer-1",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "content": [{"type": "text", "text": "The spec says X. It also says Y."}]}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    open_subagent("child-1", cx);
    draw(cx);

    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    assert_bounds(cx, "thread-child-report-child-1");
    assert_bounds(cx, "thread-child-report-text-child-1");
}

#[gpui::test]
async fn a_one_line_child_thought_is_not_repeated_above_its_own_body(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "**Looking at the config**"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Found it."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "**Checking the result**\n\nIt matches the spec."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Continuing."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "The configuration lists every module, every test target, and the exact formatting rules the scanner reads when it opens the repository, checks each window, and writes a summary for the parent session."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Checked."}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "2**10"}}),
    );
    cx.run_until_parked();
    open_subagent("child-1", cx);
    draw(cx);

    let short = assert_bounds(cx, "thread-child-said-child-1-Thought(0)");
    let long = assert_bounds(cx, "thread-child-said-child-1-Thought(2)");
    let wrapped = assert_bounds(cx, "thread-child-said-child-1-Thought(4)");
    let math = assert_bounds(cx, "thread-child-said-child-1-Thought(6)");
    assert!(
        short.size.height < px(45.),
        "a one-line thought repeats its preview in its body: {short:?}"
    );
    assert!(
        long.size.height > short.size.height + px(10.),
        "a thought with more lines keeps its body: {long:?} against {short:?}"
    );
    assert!(
        wrapped.size.height > short.size.height,
        "a long one-line thought wraps its preview instead of truncating: {wrapped:?} against {short:?}"
    );
    assert!(
        math.size.height > short.size.height + px(10.),
        "a thought whose preview strips ** inside text keeps its body: {math:?} against {short:?}"
    );
}

#[gpui::test]
async fn a_child_sessions_report_with_different_code_whitespace_is_still_shown(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    let finish = |id: &str, title: &str, message: &str, report: &str| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "subagent_update", "sessionId": id,
                "title": title, "state": {"background": [], "state": "running"}}),
        );
        agent.update(
            id,
            json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": message}}),
        );
        agent.update(
            id,
            json!({"sessionUpdate": "session_message", "messageId": format!("answer-{id}"),
                "senderSessionId": id, "recipientSessionId": "session-1",
                "content": [{"type": "text", "text": report}]}),
        );
        agent.update(
            id,
            json!({"sessionUpdate": "subagent_update", "sessionId": id,
                "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
        );
    };
    finish(
        "child-1",
        "Spaces",
        "```rust\nlet text = \"two  spaces\";\n```",
        "```rust\nlet text = \"two spaces\";\n```",
    );
    finish(
        "child-2",
        "Indent",
        "```rust\nfn main() {\n    let value = 1;\n}\n```",
        "```rust\nfn main() {\n  let value = 1;\n}\n```",
    );
    cx.run_until_parked();

    open_subagent("child-1", cx);
    draw(cx);
    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    assert_bounds(cx, "thread-child-report-child-1");
    assert_bounds(cx, "thread-child-report-text-child-1");
    click_at(cx, "subagent-back");

    open_subagent("child-2", cx);
    draw(cx);
    assert_bounds(cx, "thread-child-said-child-2-Message(0)");
    assert_bounds(cx, "thread-child-report-child-2");
    assert_bounds(cx, "thread-child-report-text-child-2");
}
