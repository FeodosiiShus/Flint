use std::ops::Range;

use agent_client_protocol_schema::v1::ToolCallStatus;

use super::*;
use crate::thread::{ToolFailure, sessions::PastSession};

fn omp_command_started(id: &str, command: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "name": "bash",
        "title": format!("$ {command}"),
        "kind": "execute",
        "status": "pending",
        "rawInput": {"command": command},
    })
}

fn omp_allowed_result() -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": "status",
        "status": "completed",
        "rawOutput": {
            "content": [{"type": "text", "text": "On branch main"}],
            "details": {"wallTimeMs": 12.0, "exitCode": 0},
        },
        "content": [{"type": "content",
            "content": {"type": "text", "text": "On branch main"}}],
    })
}

fn omp_rejected_result(id: &str) -> Value {
    let refusal = "Tool call rejected by user (bash)";
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "failed",
        "rawOutput": {
            "content": [{"type": "text", "text": refusal}],
            "details": {"isError": true, "error": refusal},
        },
        "content": [{"type": "content",
            "content": {"type": "text", "text": refusal}}],
    })
}

fn omp_rejected_call(id: &str, command: &str) -> Value {
    let mut call = omp_command_started(id, command);
    let result = omp_rejected_result(id);
    call["status"] = result["status"].clone();
    call["rawOutput"] = result["rawOutput"].clone();
    call["content"] = result["content"].clone();
    call
}

fn omp_restarted_frames() -> Vec<Value> {
    vec![
        omp_command_started("status", "git status"),
        omp_allowed_result(),
        omp_command_started("push", "git push"),
        omp_rejected_result("push"),
        omp_rejected_call("publish", "cargo publish"),
    ]
}

fn omp_replay_launcher(frames: Vec<Value>) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1,
                    "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                for frame in &frames {
                    agent.update("replayed-omp", frame.clone());
                }
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }))
}

fn open_replayed_omp<'a>(
    app_state: &Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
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
                    id: "replayed-omp".into(),
                    cwd: PathBuf::from("/code/app"),
                    title: Some("replayed".into()),
                    updated_at: None,
                },
                launcher,
                None,
                cx,
            )
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ChatWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn rejected_line_words(
    view: &Entity<ThreadView>,
    rows: Range<usize>,
    cx: &mut VisualTestContext,
) -> crate::thread_view::steps::LineText {
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        crate::thread_view::steps::line_text(thread.shown_entries(), rows, &thread.directory)
    })
}

fn rejected_step_detail(
    view: &Entity<ThreadView>,
    id: &str,
    cx: &mut VisualTestContext,
) -> Option<String> {
    view.read_with(cx, |view, cx| {
        let tool = view.thread.read(cx).tool(id).expect("the replayed command");
        crate::thread_view::tool_body::ToolCache::default()
            .prepare(
                None,
                crate::thread_view::tool_body::ToolLook::Omp,
                tool,
                false,
            )
            .summary
            .detail
            .as_ref()
            .map(ToString::to_string)
    })
}

#[gpui::test]
async fn a_rejected_omp_command_stays_requested_and_denied_after_a_restart(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = omp_replay_launcher(omp_restarted_frames());
    let (view, cx) = open_replayed_omp(&app_state, launcher, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    cx.run_until_parked();
    draw(cx);

    assert_bounds(cx, "thread-steps-0");
    let line = rejected_line_words(&view, 0..3, cx);
    assert_eq!(
        line.text.as_ref(),
        "Ran 1 command, requested 2 commands, 2 denied"
    );
    assert!(
        line.failed_range.is_none(),
        "rejected commands are not counted as failed"
    );
    for id in ["push", "publish"] {
        assert_eq!(
            rejected_step_detail(&view, id, cx).as_deref(),
            Some("Denied")
        );
    }
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        for id in ["push", "publish"] {
            let tool = thread.tool(id).expect("the replayed rejection");
            assert_eq!(tool.status, ToolCallStatus::Failed);
            assert_eq!(tool.failure, Some(ToolFailure::Denied));
            assert_eq!(
                tool.output, None,
                "the refusal is not shown as command output"
            );
        }
    });
}

const ADAPTER_REFUSAL: &str = "```\nUser refused permission to run tool\n```";

fn permission_options() -> Value {
    json!([
        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
        {"optionId": "always", "name": "Always Allow", "kind": "allow_always"},
        {"optionId": "no", "name": "Reject", "kind": "reject_once"},
    ])
}

fn edit_call(id: &str, path: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "title": format!("Edit {path}"),
        "kind": "edit",
        "status": "pending",
        "locations": [{"path": format!("/code/app/{path}")}],
        "content": [{"type": "diff", "path": format!("/code/app/{path}"),
            "oldText": "old\n", "newText": "new\n"}],
    })
}

fn edit_done(id: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "completed",
    })
}

fn edit_refused(id: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "failed",
        "content": [{"type": "content", "content":
            {"type": "text", "text": ADAPTER_REFUSAL}}],
    })
}

fn command_call(id: &str, command: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "title": format!("$ {command}"),
        "kind": "execute",
        "status": "pending",
        "rawInput": {"command": command},
    })
}

fn command_done(id: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": "ok"}}],
    })
}

fn command_refused(id: &str) -> Value {
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "failed",
        "content": [{"type": "content", "content":
            {"type": "text", "text": ADAPTER_REFUSAL}}],
    })
}

/// The agent of the first window: it asks before the second edit and before the second
/// command, and goes on once Flint answers.
fn asking_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                for frame in [
                    edit_call("edit-one", "src/one.txt"),
                    edit_done("edit-one"),
                    edit_call("edit-two", "src/two.txt"),
                    {
                        let mut denied = command_call("run-two", "cargo publish");
                        denied["status"] = json!("pending");
                        denied
                    },
                    command_call("run-one", "cargo check"),
                ] {
                    agent.update("session-1", frame);
                }
                agent.update("session-1", command_done("run-one"));
                agent.ask(
                    "ask-edit",
                    "session/request_permission",
                    json!({
                        "sessionId": "session-1",
                        "toolCall": {"toolCallId": "edit-two", "title": "Edit src/two.txt",
                            "kind": "edit", "status": "pending",
                            "locations": [{"path": "/code/app/src/two.txt"}],
                            "content": [{"type": "diff", "path": "/code/app/src/two.txt",
                                "oldText": "old\n", "newText": "new\n"}]},
                        "options": permission_options(),
                    }),
                );
                agent.ask(
                    "ask-run",
                    "session/request_permission",
                    json!({
                        "sessionId": "session-1",
                        "toolCall": {"toolCallId": "run-two", "title": "$ cargo publish",
                            "kind": "execute", "status": "pending",
                            "rawInput": {"command": "cargo publish"}},
                        "options": permission_options(),
                    }),
                );
            }
            Some("session/cancel") => {
                agent.respond(id, json!({"stopReason": "cancelled"}));
            }
            _ => {}
        }
    }))
}

/// The agent of the reopened window: it replays the turn as the adapter does, with the
/// refusal in a code block and without the kind that says the user rejected it.
fn replaying_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "make the changes"}}),
                );
                for frame in [
                    edit_call("edit-one", "src/one.txt"),
                    edit_done("edit-one"),
                    {
                        let mut call = edit_call("edit-two", "src/two.txt");
                        call["status"] = json!("failed");
                        call["content"] = json!([{"type": "content", "content":
                            {"type": "text", "text": ADAPTER_REFUSAL}}]);
                        call
                    },
                    command_call("run-one", "cargo check"),
                    {
                        let mut done = command_done("run-one");
                        done["sessionUpdate"] = json!("tool_call_update");
                        done
                    },
                    {
                        let mut call = command_call("run-two", "cargo publish");
                        call["status"] = json!("failed");
                        call["content"] = json!([{"type": "content", "content":
                            {"type": "text", "text": ADAPTER_REFUSAL}}]);
                        call
                    },
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Done."}}),
                ] {
                    agent.update("session-1", frame);
                }
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }))
}

fn open_thread<'a>(
    harness: Harness,
    launcher: Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness,
                    command: AgentCommand {
                        program: PathBuf::from("agent"),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".into(),
                },
                None,
                launcher,
                None,
                cx,
            )
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ChatWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn open_restored<'a>(
    launcher: Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    tail: crate::thread::transcript_tail::TranscriptTail,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            let mut thread = AgentThread::restore(
                StartOptions {
                    harness: Harness::ClaudeCode,
                    command: AgentCommand {
                        program: PathBuf::from("agent"),
                        arguments: Vec::new(),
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
                    title: Some("make the changes".into()),
                    updated_at: None,
                },
                launcher,
                None,
                cx,
            );
            thread.show_until_loaded(tail, cx);
            thread
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ChatWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn steps_line(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
) -> crate::thread_view::steps::LineText {
    steps_lines(view, cx)
        .into_iter()
        .next()
        .expect("a run of steps")
}

fn steps_lines(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
) -> Vec<crate::thread_view::steps::LineText> {
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let entries = thread.shown_entries();
        crate::thread_view::steps::runs_of(entries, &std::collections::HashSet::new())
            .into_iter()
            .map(|run| crate::thread_view::steps::line_text(entries, run.rows, &thread.directory))
            .collect()
    })
}

#[gpui::test]
async fn a_reopened_session_keeps_a_refused_edit_and_command_as_denied(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_agent();
    let (view, cx) = open_thread(Harness::ClaudeCode, launcher.clone(), &app_state, cx);
    cx.simulate_input("make the changes");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let requests = view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            thread.permissions.len(),
            2,
            "the second edit and command wait"
        );
        thread
            .permissions
            .iter()
            .map(|permission| permission.request_id.clone())
            .collect::<Vec<_>>()
    });
    for request in &requests {
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.answer_permission(request, Some("no".into()), cx)
            })
        });
    }
    cx.run_until_parked();
    launcher
        .agent()
        .update("session-1", edit_refused("edit-two"));
    launcher
        .agent()
        .update("session-1", command_refused("run-two"));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done."}}),
    );
    let prompt_id = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .next()
        .expect("the prompt");
    launcher
        .agent()
        .respond(&prompt_id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    draw(cx);

    let before = steps_line(&view, cx);
    assert_eq!(before.text.as_ref(), "Edited src/one.txt, 1 denied");
    let before_commands = steps_lines(&view, cx)
        .into_iter()
        .nth(1)
        .expect("the command run");
    assert_eq!(
        before_commands.text.as_ref(),
        "Requested 1 command, ran 1 command, 1 denied"
    );
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (view, cx) = open_restored(replaying_agent(), &app_state, tail, cx);
    cx.run_until_parked();
    draw(cx);

    let after = steps_line(&view, cx);
    assert_eq!(after.text.as_ref(), before.text.as_ref());
    assert_eq!(before.counts, Some((1, 1)), "the live line counts the edit");
    assert_eq!(after.counts, before.counts, "the +1 is still counted");
    assert!(after.failed_range.is_none(), "a refusal is not a failure");
    let after_commands = steps_lines(&view, cx)
        .into_iter()
        .nth(1)
        .expect("the command run");
    // The agent asks about the refused command before the one it ran, so the
    // live line leads with the request; the replay tells them in the other
    // order. What must stay is the wording for each part.
    assert_eq!(
        after_commands.text.as_ref(),
        "Ran 1 command, requested 1 command, 1 denied",
        "a refused command still reads as requested, not ran"
    );
    assert!(
        after_commands.failed_range.is_none(),
        "a refused command is not counted as failed: {}",
        after_commands.text
    );
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        for id in ["edit-two", "run-two"] {
            let tool = thread.tool(id).expect("the replayed call");
            assert_eq!(tool.failure, Some(ToolFailure::Denied), "{id}");
        }
    });
}

fn done_edit(id: &str, path: &str) -> crate::thread::ThreadEntry {
    crate::thread::ThreadEntry::Tool(ToolEntry {
        id: id.into(),
        title: format!("Edit {path}").into(),
        kind: ToolKind::Edit,
        status: ToolCallStatus::Completed,
        paths: vec![PathBuf::from(format!("/code/app/{path}"))],
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

fn denied_edit(id: &str, path: &str) -> crate::thread::ThreadEntry {
    crate::thread::ThreadEntry::Tool(ToolEntry {
        id: id.into(),
        title: format!("Edit {path}").into(),
        kind: ToolKind::Edit,
        status: ToolCallStatus::Failed,
        paths: vec![PathBuf::from(format!("/code/app/{path}"))],
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: Some(ToolFailure::Denied),
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

/// An agent that replays a refusal as a plain failure: no words Flint knows as a
/// refusal, and no kind that says the user turned it down.
fn plain_failure_replay() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "внеси правки 🚀"}}),
                );
                agent.update("session-1", edit_call("edit-one", "src/файл-🚀.txt"));
                agent.update("session-1", edit_done("edit-one"));
                let mut call = edit_call("edit-two", "src/сбой-🚀.txt");
                call["status"] = json!("failed");
                call["content"] = json!([{"type": "content", "content":
                    {"type": "text", "text": "не удалось записать файл 🚀"}}]);
                agent.update("session-1", call);
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Done."}}),
                );
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }))
}

#[gpui::test]
async fn a_refusal_the_replay_calls_a_plain_failure_is_denied_again_from_the_kept_end(
    cx: &mut TestAppContext,
) {
    // The kept end says the call was denied. The replay says only that it failed, so
    // nothing but the kept end can bring the refusal back: drop the kept-end restore
    // in marks.rs and the reopened line counts the edit as failed again.
    let app_state = init(cx);
    let (view, cx) = open_thread(Harness::Omp, asking_agent(), &app_state, cx);
    let answer = cx.new(|cx| markdown::Markdown::new_answer("Done.".into(), None, cx));
    push_entries(
        &view,
        cx,
        vec![
            crate::thread::ThreadEntry::User {
                text: "внеси правки 🚀".into(),
            },
            done_edit("edit-one", "src/файл-🚀.txt"),
            denied_edit("edit-two", "src/сбой-🚀.txt"),
            crate::thread::ThreadEntry::Assistant {
                text: "Done.".into(),
                markdown: answer,
            },
        ],
    );
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (view, cx) = open_restored(plain_failure_replay(), &app_state, tail, cx);
    cx.run_until_parked();
    draw(cx);

    let line = steps_line(&view, cx);
    assert_eq!(line.text.as_ref(), "Edited src/файл-🚀.txt, 1 denied");
    assert!(line.failed_range.is_none(), "a refusal is not a failure");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        let tool = thread.tool("edit-two").expect("the replayed call");
        assert_eq!(tool.failure, Some(ToolFailure::Denied));
        assert_eq!(tool.output, None, "the failure is not shown as output");
    });
}

fn same_prompt_turns(cx: &mut TestAppContext, has_answer: bool) -> Vec<crate::thread::ThreadEntry> {
    let first = cx.new(|cx| markdown::Markdown::new_answer("First.".into(), None, cx));
    let mut entries = vec![
        crate::thread::ThreadEntry::User {
            text: "продолжай 🚀".into(),
        },
        crate::thread::ThreadEntry::Assistant {
            text: "First.".into(),
            markdown: first,
        },
        crate::thread::ThreadEntry::TurnEnd(crate::thread::TurnStats {
            duration: std::time::Duration::from_secs(3),
            total_tokens: Some(300),
            ..crate::thread::TurnStats::default()
        }),
        crate::thread::ThreadEntry::User {
            text: "продолжай 🚀".into(),
        },
        crate::thread::ThreadEntry::Notice {
            text: "Remote Control connected 🚀".into(),
            kind: crate::thread::NoticeKind::Info,
        },
        done_edit("edit-one", "src/файл-🚀.txt"),
        denied_edit("edit-two", "src/сбой-🚀.txt"),
    ];
    if has_answer {
        let done = cx.new(|cx| markdown::Markdown::new_answer("Done.".into(), None, cx));
        entries.push(crate::thread::ThreadEntry::Assistant {
            text: "Done.".into(),
            markdown: done,
        });
    }
    entries.push(crate::thread::ThreadEntry::TurnEnd(
        crate::thread::TurnStats {
            duration: std::time::Duration::from_secs(12),
            total_tokens: Some(1200),
            cost: Some(0.42),
            ..crate::thread::TurnStats::default()
        },
    ));
    entries
}

fn held_load_agent() -> (Arc<FakeLauncher>, Arc<parking_lot::Mutex<Option<Value>>>) {
    let load_id = Arc::new(parking_lot::Mutex::new(None));
    let load_for_agent = load_id.clone();
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => *load_for_agent.lock() = Some(id.clone()),
            _ => {}
        }
    }));
    (launcher, load_id)
}

fn replay_user(agent: &crate::acp::tests::FakeAgentHandle, text: &str) {
    agent.update(
        "session-1",
        json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

fn replay_agent(agent: &crate::acp::tests::FakeAgentHandle, text: &str) {
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

fn replay_refused_edit(agent: &crate::acp::tests::FakeAgentHandle) {
    let mut call = edit_call("edit-two", "src/сбой-🚀.txt");
    call["status"] = json!("failed");
    call["content"] = json!([{"type": "content", "content":
        {"type": "text", "text": "не удалось записать файл 🚀"}}]);
    agent.update("session-1", call);
}

#[gpui::test]
async fn a_refusal_is_denied_again_when_the_load_is_handed_to_what_ran(cx: &mut TestAppContext) {
    // When the load ends without its usual finish — the session fails to set up
    // while the replay is still coming in — entries run so far take the place
    // of the kept end, and the rest of the replay arrives after that handover,
    // as it does for a long conversation in several parts. The refusal still
    // comes back from what was kept, and so do the notice and the numbers of
    // the turn. The same prompt twice: what is kept belongs to the later turn,
    // whose last part here is answered only after the load itself finished, so
    // its notice and numbers are flushed when the load finishes.
    let app_state = init(cx);
    let (view, cx) = open_thread(Harness::Omp, asking_agent(), &app_state, cx);
    let entries = same_prompt_turns(cx, true);
    push_entries(&view, cx, entries);
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (hold_load, load_id) = held_load_agent();
    let (view, cx) = open_restored(hold_load.clone(), &app_state, tail, cx);
    cx.run_until_parked();
    let agent = hold_load.agent();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(
            thread.stored_tail().is_some(),
            "the replay has not arrived yet"
        );
    });
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.fail("the session could not be set up".into(), cx);
        })
    });
    cx.run_until_parked();
    // The first part of the replay ends inside the first turn: only one of the
    // two equal prompts has arrived, so nothing says yet which turn it is.
    replay_user(&agent, "продолжай 🚀");
    replay_agent(&agent, "First.");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(
            thread.stored_tail().is_none(),
            "the first part has taken the place of the kept end"
        );
        assert_eq!(
            shown_of(thread),
            ["user: продолжай 🚀", "agent: First."],
            "the later turn's notice and numbers are not in this turn"
        );
    });
    replay_user(&agent, "продолжай 🚀");
    cx.run_until_parked();
    agent.update("session-1", edit_call("edit-one", "src/файл-🚀.txt"));
    agent.update("session-1", edit_done("edit-one"));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "user: продолжай 🚀",
                "tool: edit-one",
            ],
            "its notice is not placed before its tools have arrived"
        );
    });
    replay_refused_edit(&agent);
    cx.run_until_parked();

    let line = steps_line(&view, cx);
    assert_eq!(line.text.as_ref(), "Edited src/файл-🚀.txt, 1 denied");
    assert!(line.failed_range.is_none(), "a refusal is not a failure");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let tool = thread.tool("edit-two").expect("the replayed call");
        assert_eq!(tool.failure, Some(ToolFailure::Denied));
        assert_eq!(tool.output, None, "the failure is not shown as output");
    });
    // The load ends now, before the answer of the last turn has arrived: its
    // notice and numbers are flushed into that turn.
    let Some(id) = load_id.lock().clone() else {
        panic!("the load was asked for");
    };
    agent.respond(&id, json!({}));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "turn: 3s 300 tok",
                "user: продолжай 🚀",
                "notice: Remote Control connected 🚀",
                "tool: edit-one",
                "tool: edit-two",
                "turn: 12s 1200 tok",
            ],
            "the notice and numbers stand in the later turn"
        );
    });
    replay_agent(&agent, "Done.");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "turn: 3s 300 tok",
                "user: продолжай 🚀",
                "notice: Remote Control connected 🚀",
                "tool: edit-one",
                "tool: edit-two",
                "turn: 12s 1200 tok",
                "agent: Done.",
            ],
            "the first turn keeps its own numbers, and nothing is shown twice"
        );
    });
}

#[gpui::test]
async fn another_session_gets_nothing_of_a_half_replayed_one(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open_thread(Harness::Omp, asking_agent(), &app_state, cx);
    let entries = same_prompt_turns(cx, true);
    push_entries(&view, cx, entries);
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (hold_load, load_id) = held_load_agent();
    let (view, cx) = open_restored(hold_load.clone(), &app_state, tail, cx);
    cx.run_until_parked();
    let agent = hold_load.agent();
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.fail("the session could not be set up".into(), cx);
        })
    });
    replay_user(&agent, "продолжай 🚀");
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            let other = PastSession {
                id: "session-2".into(),
                cwd: thread.directory.clone(),
                title: None,
                updated_at: None,
            };
            thread.resume_session(other, cx);
        })
    });
    cx.run_until_parked();
    for update in [
        json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": "продолжай 🚀"}}),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Другое 🚀"}}),
    ] {
        agent.update("session-2", update);
    }
    cx.run_until_parked();
    let Some(id) = load_id.lock().clone() else {
        panic!("the other session was asked for");
    };
    agent.respond(&id, json!({}));
    cx.run_until_parked();

    view.read_with(cx, |view, cx| {
        assert_eq!(
            shown_of(view.thread.read(cx)),
            ["user: продолжай 🚀", "agent: Другое 🚀"]
        );
    });
}

fn shown_of(thread: &crate::thread::AgentThread) -> Vec<String> {
    thread
        .shown_entries()
        .iter()
        .filter_map(|entry| match entry {
            crate::thread::ThreadEntry::User { text } => Some(format!("user: {text}")),
            crate::thread::ThreadEntry::Notice { text, .. } => Some(format!("notice: {text}")),
            crate::thread::ThreadEntry::Tool(tool) => Some(format!("tool: {}", tool.id)),
            crate::thread::ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
            crate::thread::ThreadEntry::TurnEnd(stats) => Some(format!(
                "turn: {}s {} tok",
                stats.duration.as_secs(),
                stats.total_tokens.unwrap_or_default()
            )),
            crate::thread::ThreadEntry::Thought { .. }
            | crate::thread::ThreadEntry::Subagent(_) => None,
        })
        .collect()
}
