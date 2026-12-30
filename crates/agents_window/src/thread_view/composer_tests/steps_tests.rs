use agent_client_protocol_schema::v1::ToolCallStatus;

use super::{
    view_tests::{edit_tool, read_tool, user},
    *,
};

fn command_tool(id: &str, status: ToolCallStatus) -> ThreadEntry {
    ThreadEntry::Tool(tool_entry(
        id,
        "cargo check",
        ToolKind::Execute,
        status,
        None,
        Some(json!({"command": "cargo check"})),
        None,
    ))
}

fn spoken_thought(text: &str, seconds: u64) -> ThreadEntry {
    ThreadEntry::Thought {
        text: text.to_string(),
        started: Instant::now(),
        duration: Some(Duration::from_secs(seconds)),
    }
}

fn run_words(
    view: &Entity<ThreadView>,
    rows: std::ops::Range<usize>,
    cx: &mut VisualTestContext,
) -> super::super::steps::LineText {
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        super::super::steps::line_text(thread.shown_entries(), rows, &thread.directory)
    })
}

#[gpui::test]
async fn neighbouring_steps_fold_into_one_line_and_open_and_close(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    push_entries(
        &view,
        cx,
        vec![
            command_tool("cmd-1", ToolCallStatus::Completed),
            read_tool(0, ToolCallStatus::Completed),
            spoken_thought("A thought", 2),
        ],
    );
    draw(cx);

    assert_bounds(cx, "thread-steps-0");
    assert!(!has_bounds(cx, "thread-tool-0"));
    assert!(!has_bounds(cx, "thread-tool-1"));
    assert!(!has_bounds(cx, "thread-thought-2"));
    assert_eq!(
        run_words(&view, 0..3, cx).text.as_ref(),
        "Ran 1 command, read 1 file"
    );
    view.read_with(cx, |view, cx| {
        assert!(matches!(
            view.timeline.read(cx).entry_key(0),
            Some(super::super::timeline::EntryKey::Steps(_))
        ));
    });

    click_at(cx, "thread-steps-0");
    draw(cx);
    assert_bounds(cx, "thread-tool-0");
    assert_bounds(cx, "thread-tool-1");
    assert_bounds(cx, "thread-thought-2");

    click_at(cx, "thread-steps-0");
    draw(cx);
    assert!(!has_bounds(cx, "thread-tool-0"));
    assert!(!has_bounds(cx, "thread-tool-1"));
    assert!(!has_bounds(cx, "thread-thought-2"));
}

#[gpui::test]
async fn a_one_line_thought_does_not_unfold_a_second_copy_of_its_preview(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    push_entries(
        &view,
        cx,
        vec![
            spoken_thought("**Looking at the config**", 2),
            spoken_thought("**Checking the result**\n\nIt matches the spec.", 2),
            spoken_thought(
                "The configuration lists every module, every test target, and the exact formatting rules the scanner reads when it opens the repository, checks each window, and writes a summary for the parent session.",
                2,
            ),
            spoken_thought("2**10", 2),
            spoken_thought("Run **cargo test** now", 2),
            spoken_thought("Run `cargo test` now", 2),
            spoken_thought("## Title", 2),
            spoken_thought("[the spec](https://example.com/spec)", 2),
            spoken_thought("![diagram](https://example.com/diagram.png)", 2),
            spoken_thought("Run `a * b` now", 2),
            spoken_thought("Run `cargo", 2),
            spoken_thought("x**(n+1) and y**(m)", 2),
            spoken_thought("**(n+1)**", 2),
        ],
    );
    draw(cx);
    click_at(cx, "thread-steps-0");
    draw(cx);

    assert_bounds(cx, "thread-thought-preview-0");
    assert_bounds(cx, "thread-thought-preview-1");
    click_at(cx, "thread-thought-0");
    draw(cx);
    let preview = has_bounds(cx, "thread-thought-preview-0");
    let body = has_bounds(cx, "thread-thought-body-0");
    assert!(
        preview ^ body,
        "a one-line thought shows its text once, not as preview and body: preview={preview} body={body}"
    );

    let multi_line_collapsed = assert_bounds(cx, "timeline-row-content-1").size.height;
    click_at(cx, "thread-thought-1");
    draw(cx);
    let multi_line_unfolded = assert_bounds(cx, "timeline-row-content-1").size.height;
    assert!(
        multi_line_unfolded > multi_line_collapsed + px(10.),
        "a multiline thought still unfolds its body: {multi_line_unfolded:?} against {multi_line_collapsed:?}"
    );
    assert_bounds(cx, "thread-thought-preview-1");
    assert_bounds(cx, "thread-thought-body-1");

    let long_preview_collapsed = assert_bounds(cx, "thread-thought-preview-2").size.height;
    click_at(cx, "thread-thought-2");
    draw(cx);
    let long_preview_unfolded = assert_bounds(cx, "thread-thought-preview-2").size.height;
    assert!(
        long_preview_unfolded > long_preview_collapsed,
        "a long one-line thought wraps its preview instead of truncating: {long_preview_unfolded:?} against {long_preview_collapsed:?}"
    );
    assert!(!has_bounds(cx, "thread-thought-body-2"));

    click_at(cx, "thread-thought-3");
    draw(cx);
    assert_bounds(cx, "thread-thought-preview-3");
    assert_bounds(cx, "thread-thought-body-3");

    for index in 4..=6 {
        click_at(cx, &format!("thread-thought-{index}"));
        draw(cx);
        assert!(
            !has_bounds(cx, &format!("thread-thought-body-{index}")),
            "thought {index} repeats its preview"
        );
    }
    click_at(cx, "thread-thought-11");
    draw(cx);
    assert_bounds(cx, "thread-thought-body-11");
    click_at(cx, "thread-thought-12");
    draw(cx);
    assert!(!has_bounds(cx, "thread-thought-body-12"));
    for index in 7..=10 {
        click_at(cx, &format!("thread-thought-{index}"));
        draw(cx);
        assert_bounds(cx, &format!("thread-thought-body-{index}"));
    }
}

#[gpui::test]
async fn an_edit_between_commands_is_its_own_line_with_counts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![
            command_tool("cmd-1", ToolCallStatus::Completed),
            command_tool("cmd-2", ToolCallStatus::Completed),
            edit_tool("edit", "/code/app/Cargo.toml", 2),
            read_tool(0, ToolCallStatus::Completed),
            read_tool(1, ToolCallStatus::Completed),
        ],
    );
    draw(cx);

    assert_bounds(cx, "thread-steps-0");
    assert_bounds(cx, "thread-tool-2");
    assert_bounds(cx, "thread-tool-header-2");
    assert_bounds(cx, "thread-steps-3");
    assert!(!has_bounds(cx, "thread-steps-2"));
    let edit = run_words(&view, 2..3, cx);
    assert_eq!(edit.text.as_ref(), "Edited Cargo.toml");
    assert_eq!(edit.counts, Some((2, 0)));

    click_at(cx, "thread-tool-header-2");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-2");
    assert_bounds(cx, "diff-card");
}

#[gpui::test]
async fn a_permission_call_stays_outside_the_fold_and_folds_after_answering(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "danger", "title": "rm -rf target",
                        "kind": "execute", "status": "pending"},
                    "options": [
                        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "no", "name": "Reject", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    push_entries(
        &view,
        cx,
        vec![command_tool("next", ToolCallStatus::Completed)],
    );
    draw(cx);

    assert_bounds(cx, "thread-tool-1");
    assert_bounds(cx, "permission-option-0-0");
    assert!(!has_bounds(cx, "thread-steps-1"));

    click_at(cx, "permission-option-0-0");
    draw(cx);
    assert_bounds(cx, "thread-steps-1");
    assert!(!has_bounds(cx, "thread-tool-1"));
}

#[gpui::test]
async fn an_approval_card_shows_the_whole_wrapped_multi_line_command(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let raw = "bash -c 'echo \"a\"\nrm -rf \"build dir\"'";
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "danger", "title": raw,
                        "kind": "execute", "status": "pending",
                        "rawInput": {"command": raw}},
                    "options": [
                        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "no", "name": "Reject", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);

    assert_bounds(cx, "tool-command");
}

#[gpui::test]
async fn a_failed_command_reports_one_failure(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![
            command_tool("ok", ToolCallStatus::Completed),
            command_tool("failed", ToolCallStatus::Failed),
        ],
    );
    draw(cx);

    assert_bounds(cx, "thread-steps-0");
    let line = run_words(&view, 0..2, cx);
    assert_eq!(line.text.as_ref(), "Ran 2 commands, 1 failed");
    let failed = line.failed_range.expect("the failed count is marked");
    assert_eq!(&line.text[failed], "1 failed");
}

fn denied(entry: ThreadEntry) -> ThreadEntry {
    let ThreadEntry::Tool(mut tool) = entry else {
        return entry;
    };
    tool.status = ToolCallStatus::Failed;
    tool.failure = Some(crate::thread::ToolFailure::Denied);
    ThreadEntry::Tool(tool)
}

#[gpui::test]
async fn a_denied_command_is_not_said_to_have_run(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![
            spoken_thought("A thought", 2),
            denied(command_tool("no", ToolCallStatus::Failed)),
            command_tool("yes", ToolCallStatus::Completed),
        ],
    );
    draw(cx);

    assert_eq!(
        run_words(&view, 0..2, cx).text.as_ref(),
        "Requested `cargo check`, 1 denied"
    );
    assert_eq!(
        run_words(&view, 0..3, cx).text.as_ref(),
        "Requested 1 command, ran 1 command, 1 denied"
    );
}

#[gpui::test]
async fn a_denied_edit_is_not_said_to_be_edited(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![denied(edit_tool("edit", "/code/app/Cargo.toml", 2))],
    );
    draw(cx);

    let line = run_words(&view, 0..1, cx);
    assert_eq!(line.text.as_ref(), "Requested edit of Cargo.toml");
    assert_eq!(line.counts, None);
}

fn kiro_permission_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "run-1",
                        "title": "cd /private/tmp/flint-regression.bcqNgT && node --test",
                        "kind": "execute", "status": "pending",
                        "rawInput": {"command": "cd /private/tmp/flint-regression.bcqNgT && node --test"}},
                    "options": [
                        {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "no", "name": "Deny", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }))
}

fn command_row(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .shown_entries()
            .iter()
            .position(
                |entry| matches!(entry, ThreadEntry::Tool(tool) if tool.id.as_ref() == "run-1"),
            )
            .expect("the command in the transcript")
    })
}

#[gpui::test]
async fn a_command_stopped_at_its_permission_request_is_not_said_to_have_run(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);

    {
        let launcher = kiro_permission_agent();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        cx.simulate_input("run the tests");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        draw(cx);
        assert!(
            has_bounds(cx, "permission-option-0-0"),
            "Kiro asks before running the command"
        );

        cx.dispatch_action(crate::StopTurn);
        cx.run_until_parked();
        answer_the_prompt(&launcher, json!({"stopReason": "cancelled"}), cx);
        draw(cx);

        let row = command_row(&view, cx);
        assert!(
            has_bounds(cx, &format!("thread-tool-detail-{row}")),
            "the command stopped at its request says it stopped"
        );
        assert!(
            !has_bounds(cx, "permission-option-0-0"),
            "no permission card is left"
        );
        let line = run_words(&view, row..row + 1, cx);
        assert!(
            !line.text.starts_with("Ran"),
            "a command stopped at its permission request was never run: {}",
            line.text
        );
    }

    {
        let launcher = kiro_permission_agent();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        cx.simulate_input("run the tests");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        click_at(cx, "permission-option-0-0");
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
                "status": "in_progress"}),
        );
        cx.run_until_parked();

        cx.dispatch_action(crate::StopTurn);
        cx.run_until_parked();
        answer_the_prompt(&launcher, json!({"stopReason": "cancelled"}), cx);
        draw(cx);

        let row = command_row(&view, cx);
        let line = run_words(&view, row..row + 1, cx);
        assert!(
            line.text.starts_with("Ran"),
            "a command that was allowed and then stopped may still be said to have run: {}",
            line.text
        );
    }

    {
        let launcher = kiro_permission_agent();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        cx.simulate_input("run the tests");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        draw(cx);
        assert!(
            has_bounds(cx, "permission-option-0-0"),
            "Kiro asks before running the command"
        );

        launcher.agent().exit();
        cx.run_until_parked();
        draw(cx);

        let row = command_row(&view, cx);
        assert!(
            has_bounds(cx, &format!("thread-tool-detail-{row}")),
            "the command stopped at its request says it stopped"
        );
        assert!(
            !has_bounds(cx, "permission-option-0-0"),
            "no permission card is left"
        );
        let line = run_words(&view, row..row + 1, cx);
        assert!(
            !line.text.starts_with("Ran"),
            "a command whose agent vanished at its permission request was never run: {}",
            line.text
        );
    }
}

#[gpui::test]
async fn the_running_step_shows_its_words(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = super::agent_that_keeps_working();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(2));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1",
            "title": "cargo check", "kind": "execute", "status": "pending",
            "rawInput": {"command": "cargo check"}}),
    );
    cx.run_until_parked();
    draw(cx);

    // Claude Code says only after a while that a command runs.
    assert_bounds(cx, "thread-tool-header-1");
    assert_bounds(cx, "thread-live-step");
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
            "status": "in_progress"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-live-step");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let last = thread.shown_entries().last().expect("the running step");
        let words = super::super::steps::live_words(last).expect("the live words");
        assert!(!words.is_empty());
    });
    view.update(cx, |view, cx| view.tick(cx));
    cx.run_until_parked();
}

#[gpui::test]
async fn a_running_command_stays_live_while_another_call_waits_for_approval(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "push", "title": "git push", "kind": "execute",
                        "status": "pending", "rawInput": {"command": "git push"}},
                    "options": [
                        {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "no", "name": "Deny", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    push_entries(
        &view,
        cx,
        vec![command_tool("cmd-1", ToolCallStatus::InProgress)],
    );
    draw(cx);

    assert_bounds(cx, "thread-live-step");
    assert_bounds(cx, "thread-tool-header-1");
    assert_bounds(cx, "permission-option-0-0");
    click_at(cx, "permission-option-0-0");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "question-title"));
    assert_bounds(cx, "thread-live-step");
}

#[gpui::test]
async fn a_pending_edit_waits_while_another_call_awaits_approval(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "push", "title": "git push", "kind": "execute",
                        "status": "pending", "rawInput": {"command": "git push"}},
                    "options": [
                        {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "no", "name": "Deny", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let mut edit = edit_tool("edit-pending", "/code/app/src/two.txt", 1);
    let ThreadEntry::Tool(tool) = &mut edit else {
        panic!("the pending edit is a tool")
    };
    tool.status = ToolCallStatus::Pending;
    push_entries(&view, cx, vec![edit]);
    draw(cx);

    let row = view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .shown_entries()
            .iter()
            .position(|entry| {
                matches!(entry, ThreadEntry::Tool(tool) if tool.id.as_ref() == "edit-pending")
            })
            .expect("the pending edit")
    });
    let status = view.read_with(cx, |view, cx| view.thread.read(cx).status.clone());
    assert!(matches!(status, ThreadStatus::NeedsApproval));
    assert_bounds(cx, "permission-option-0-0");
    assert_bounds(cx, &format!("thread-tool-header-{row}"));
    assert!(
        !has_bounds(cx, "thread-live-step"),
        "a pending call is not shown as the live step"
    );
    let line = run_words(&view, row..row + 1, cx);
    assert_eq!(line.text.as_ref(), "Waiting to edit src/two.txt");
    assert_eq!(line.counts, None);
}

#[gpui::test]
async fn a_user_message_is_a_right_aligned_bubble_without_image_markers(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    push_entries(&view, cx, vec![user("look [Image #1]")]);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.set_user_images(
                0,
                vec![Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    b"pixels".to_vec(),
                ))],
            );
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);

    let row = assert_bounds(cx, "timeline-row-content-0");
    let bubble = assert_bounds(cx, "thread-bubble-0");
    assert_bounds(cx, "sent-image-0-1");
    assert_bounds(cx, "message-text-0");
    let right = row.right() - px(16.);
    assert!(
        (bubble.right() - right).abs() <= px(1.5),
        "{bubble:?} in {row:?}"
    );
    assert!(bubble.size.width <= px(736.) * 0.8 + px(1.), "{bubble:?}");
    assert!(bubble.left() > row.left() + px(16.) + px(1.), "{bubble:?}");
    view.read_with(cx, |view, cx| {
        let source = view
            .timeline
            .read(cx)
            .messages
            .first()
            .and_then(Option::as_ref)
            .map(|message| message.markdown.read(cx).source().to_string())
            .expect("the message markdown");
        assert!(!source.contains("[Image #1]"), "{source}");
        assert!(source.contains("look"), "{source}");
    });
}

#[gpui::test]
async fn a_short_user_message_bubble_shrinks_to_its_text_and_a_long_one_stops_at_eighty_percent(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let long_text = "the quick brown fox jumps over the lazy dog ".repeat(6);
    push_entries(&view, cx, vec![user("hi"), user(&long_text)]);
    draw(cx);

    let row = assert_bounds(cx, "timeline-row-content-0");
    let short = assert_bounds(cx, "thread-bubble-0");
    let right = row.right() - px(16.);
    assert!(
        (short.right() - right).abs() <= px(1.5),
        "{short:?} in {row:?}"
    );
    assert!(
        short.size.width < px(294.),
        "a short message must not span the whole 80 % column: {short:?}"
    );

    let row = assert_bounds(cx, "timeline-row-content-1");
    let long = assert_bounds(cx, "thread-bubble-1");
    let right = row.right() - px(16.);
    assert!(
        (long.right() - right).abs() <= px(1.5),
        "{long:?} in {row:?}"
    );
    assert!(long.size.width <= px(736.) * 0.8 + px(1.), "{long:?}");
    assert!(
        long.size.width > short.size.width + px(100.),
        "{long:?} beside {short:?}"
    );

    let with_code = format!("{long_text}\n\n```\n{}\n```", "x".repeat(160));
    push_entries(
        &view,
        cx,
        vec![
            user("- fix the login\n- add a test"),
            user(&with_code),
            user("hi"),
        ],
    );
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.set_user_images(
                4,
                (0..4)
                    .map(|_| {
                        Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::Png,
                            b"pixels".to_vec(),
                        ))
                    })
                    .collect(),
            );
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);

    let listed = assert_bounds(cx, "thread-bubble-2");
    assert!(listed.size.width > px(100.), "{listed:?}");
    assert!(listed.size.height < px(120.), "{listed:?}");

    let row = assert_bounds(cx, "timeline-row-3");
    let coded = assert_bounds(cx, "thread-bubble-3");
    assert!(coded.size.width <= px(736.) * 0.8 + px(1.), "{coded:?}");
    assert!(
        coded.bottom() <= row.bottom() + px(1.),
        "{coded:?} in {row:?}"
    );

    let first = assert_bounds(cx, "sent-image-4-1");
    let last = assert_bounds(cx, "sent-image-4-4");
    let pictured = assert_bounds(cx, "thread-bubble-4");
    assert!(
        pictured.size.width < last.right() - first.left(),
        "{pictured:?} beside {first:?}..{last:?}"
    );
}

#[gpui::test]
async fn the_column_is_768_pixels_wide_with_736_pixels_of_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let answer = view_tests::answer("Done.", cx);
    push_entries(
        &view,
        cx,
        vec![
            user("hello"),
            answer,
            command_tool("cmd-1", ToolCallStatus::Completed),
        ],
    );
    draw(cx);

    let column = assert_bounds(cx, "timeline-row-content-0");
    assert!((column.size.width - px(768.)).abs() <= px(1.), "{column:?}");
    let text = assert_bounds(cx, "thread-tool-2");
    assert!((text.size.width - px(736.)).abs() <= px(1.), "{text:?}");
}

#[gpui::test]
async fn a_running_command_and_a_question_are_worded_without_a_prompt_sign(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "push", "title": "git push", "kind": "execute",
                        "status": "pending", "rawInput": {"command": "git push"}},
                    "options": [
                        {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "no", "name": "Deny", "kind": "reject_once"}
                    ],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    push_entries(
        &view,
        cx,
        vec![command_tool("cmd-1", ToolCallStatus::InProgress)],
    );
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let words = thread
            .shown_entries()
            .last()
            .and_then(super::super::steps::live_words);
        assert_eq!(words.as_deref(), Some("Running cargo check"));
    });
    draw(cx);
    draw(cx);

    let title = assert_bounds(cx, "question-title");
    let allow = assert_bounds(cx, "permission-option-0-0");
    let deny = assert_bounds(cx, "permission-option-0-1");
    assert!(allow.top() > title.bottom());
    assert!(
        allow.left() - title.left() < px(4.),
        "the answers stand at the left: {allow:?} {title:?}"
    );
    assert!(deny.left() > allow.right());

    click_at(cx, "permission-option-0-0");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "question-title"));
}

#[gpui::test]
async fn an_opened_command_is_not_said_again_above_its_output(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let mut command = tool_entry(
        "cmd",
        "cargo check",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "cargo check"})),
        None,
    );
    command.output = Some("Finished".into());
    push_entries(
        &view,
        cx,
        vec![
            ThreadEntry::Tool(command),
            read_tool(0, ToolCallStatus::Completed),
        ],
    );
    click_at(cx, "thread-steps-0");
    click_at(cx, "thread-tool-header-0");
    draw(cx);

    assert_bounds(cx, "tool-command");
    assert!(!has_bounds(cx, "command-text"));
}

#[gpui::test]
async fn a_wrapped_multi_line_command_keeps_its_command_section_when_opened(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let raw = "bash -c 'echo \"a\"\nrm -rf \"build dir\"'";
    let mut command = tool_entry(
        "cmd",
        raw,
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": raw})),
        None,
    );
    command.output = Some("done".into());
    push_entries(
        &view,
        cx,
        vec![
            ThreadEntry::Tool(command),
            read_tool(0, ToolCallStatus::Completed),
        ],
    );
    click_at(cx, "thread-steps-0");
    click_at(cx, "thread-tool-header-0");
    draw(cx);

    assert_bounds(cx, "tool-command");
}

#[gpui::test]
async fn one_folded_step_says_what_it_was_about_once_opened(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    push_entries(&view, cx, vec![read_tool(0, ToolCallStatus::Completed)]);
    draw(cx);
    assert!(!has_bounds(cx, "thread-tool-title-0"));

    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert_bounds(cx, "thread-tool-title-0");
}

fn knows_rust(markdown: &Entity<markdown::Markdown>, cx: &App) -> bool {
    let languages = &markdown.read(cx).parsed_markdown().languages_by_name;
    languages.get(&SharedString::from("rust")).is_some()
}

#[gpui::test]
async fn code_outside_the_answer_is_highlighted_too(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let registry = Arc::new(language::LanguageRegistry::test(cx.executor()));
    registry.add(language::rust_lang());
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, _| {
            thread.language_registry = Some(registry);
        });
    });
    let code = "```rust\nfn main() {}\n```";
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": code}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "plan", "title": "Plan",
            "kind": "switch_mode", "status": "pending", "rawInput": {"plan": code}}),
    );
    agent.ask(
        "ask-1",
        "elicitation/create",
        json!({"mode": "form", "sessionId": "session-1", "message": code,
            "requestedSchema": {"type": "object", "properties": {
                "value": {"type": "string"}}}}),
    );
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let thought = view
            .thread
            .read(cx)
            .shown_entries()
            .iter()
            .position(|entry| matches!(entry, ThreadEntry::Thought { .. }));
        view.timeline.update(cx, |timeline, cx| {
            timeline.toggle_entry(thought.expect("the thought is shown"), cx)
        });
    });
    draw(cx);

    view.read_with(cx, |view, cx| {
        let timeline = view.timeline.read(cx);
        let thoughts = timeline.thoughts.values().collect::<Vec<_>>();
        assert_eq!(thoughts.len(), 1);
        assert!(knows_rust(thoughts[0], cx), "thought");
        let plan = timeline.card_texts.values().next().expect("the plan");
        assert!(knows_rust(plan, cx), "plan");
        let card = view.composer_area.read(cx).elicitation_cards[0].read(cx);
        let elicitation_card::ElicitationSubject::Question(question) = &card.subject else {
            panic!("a question");
        };
        assert!(knows_rust(question, cx), "question");
    });
}

#[gpui::test]
async fn typing_after_clicking_a_step_line_reaches_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![read_tool(0, ToolCallStatus::Completed)]);
    draw(cx);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    cx.simulate_input("hello");
    assert_eq!(composer_text(&view, cx), "hello");
}
