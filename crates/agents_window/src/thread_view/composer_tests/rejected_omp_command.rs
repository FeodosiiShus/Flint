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
