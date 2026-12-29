use super::*;

#[gpui::test]
async fn an_omp_subagent_opens_to_what_it_writes_and_back_keeps_the_place(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &agent(json!([]), json!([])), &app_state, cx);
    let mut written = format!("{}\n", json!({"type": "session", "id": "subagent"}));
    written.push_str(&transcript_line(json!({"role": "user",
        "content": [{"type": "text", "text": "Complete assignment"}]})));
    written.push_str(&transcript_line(json!({"role": "assistant", "content": [
        {"type": "thinking", "thinking": "Look around."},
        {"type": "text", "text": "Listing the files."},
        {"type": "toolCall", "id": "call-1", "name": "read",
            "arguments": {"path": "README.md"}}]})));
    written.push_str(&transcript_line(
        json!({"role": "toolResult", "toolCallId": "call-1",
        "toolName": "read", "content": [{"type": "text", "text": "# Readme"}],
        "isError": false}),
    ));
    let fs = app_state.fs.as_fake();
    fs.insert_tree(TRANSCRIPTS, json!({"Scanner.jsonl": written.clone()}))
        .await;
    let transcript = format!("{TRANSCRIPTS}/Scanner.jsonl");
    let mut entries = (0..60)
        .map(|index| user(&format!("message {index}")))
        .collect::<Vec<_>>();
    entries.push(two_running_subagents());
    push_entries(&view, cx, entries);
    draw(cx);
    let line = assert_bounds(cx, "thread-tool-60");
    assert!(line.size.height < px(40.), "one line: {line:?}");
    assert_bounds(cx, "thread-subagent-row-Scanner");
    assert_bounds(cx, "thread-subagent-row-Reader");

    cx.simulate_keystrokes("pageup");
    draw(cx);
    let place = scroll_top(&view, cx);
    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    assert!(!has_bounds(cx, "thread-scrollbar"), "the conversation left");
    for selector in [
        "subagent-view",
        "thread-composer",
        "thread-subagent-row-open-Scanner",
        "thread-child-task-Scanner",
        "thread-child-said-Scanner-Thought(0)",
        "thread-child-said-Scanner-Message(1)",
        "thread-child-tool-Scanner-2",
    ] {
        assert_bounds(cx, selector);
    }
    assert!(!has_bounds(cx, "subagent-progress-Scanner"));

    let next = transcript_line(json!({"role": "assistant",
        "content": [{"type": "text", "text": "Done."}]}));
    let (beginning, rest) = next.split_at(20);
    for (appended, is_shown) in [(beginning, false), (rest, true)] {
        written.push_str(appended);
        fs.insert_file(&transcript, written.clone().into_bytes())
            .await;
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        draw(cx);
        assert_eq!(
            has_bounds(cx, "thread-child-said-Scanner-Message(3)"),
            is_shown
        );
    }

    click_at(cx, "subagent-back");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert!(!has_bounds(cx, "thread-subagent-row-open-Scanner"));
    assert_eq!(scroll_top(&view, cx), place);

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert_eq!(scroll_top(&view, cx), place);
    view.update_in(cx, |view, window, cx| {
        assert!(view.composer().focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
async fn an_omp_subagent_without_a_transcript_shows_its_progress_until_it_is_gone(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &agent(json!([]), json!([])), &app_state, cx);
    push_entries(&view, cx, vec![two_running_subagents()]);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    for selector in [
        "thread-child-task-Scanner",
        "subagent-progress-activity-Scanner",
        "subagent-progress-tool-Scanner-0",
        "thread-child-report-Scanner",
        "subagent-stats",
    ] {
        assert_bounds(cx, selector);
    }

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.remove(0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert!(!has_bounds(cx, "thread-subagents"));
}

#[gpui::test]
async fn a_claude_code_subagent_opens_from_the_bar_and_the_conversation_and_stops(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                        "title": "Scout", "capabilities": {"cancel": {}},
                        "state": {"background": [], "state": "running"}}),
                );
                agent.update(
                    "child-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Looking."}}),
                );
            }
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(cx);

    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    assert_bounds(cx, "subagent-name");
    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    launcher.agent().update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read a.rs",
            "kind": "read", "status": "completed"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-child-tool-child-1-1");

    click_at(cx, "stop-subagent-child-1");
    let cancelled = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/cancel"))
        .map(|message| message["params"].clone())
        .collect::<Vec<_>>();
    assert_eq!(cancelled, [json!({"sessionId": "child-1"})]);

    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    click_at(cx, "thread-child-1-child-1");
    draw(cx);
    assert_bounds(cx, "subagent-view");
    click_at(cx, "subagent-back");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert_bounds(cx, "thread-child-1-child-1");
}

#[gpui::test]
async fn an_opened_subagent_has_the_way_to_its_end_and_the_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1", "title": "Scout",
            "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "session-1", "recipientSessionId": "child-1",
            "content": [{"type": "text", "text": "Read the spec"}]}),
    );
    let report = "A paragraph of the report.\n\n".repeat(80);
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": report}}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-jump-to-latest"),
        "the end of a running subagent is followed"
    );

    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., 400.);
    click_at(cx, "thread-jump-to-latest");
    draw(cx);
    assert!(!has_bounds(cx, "thread-jump-to-latest"));
    agent.update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "ls", "title": "ls",
            "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "a.rs"}}]}),
    );
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Copy Output");
    assert_eq!(copied(cx).as_deref(), Some("a.rs"));
    let above_the_tool = assert_bounds(cx, "thread-child-tool-child-1-1");
    controls_tests::right_click_at(
        cx,
        gpui::point(above_the_tool.center().x, above_the_tool.top() - px(60.)),
    );
    click_at(cx, "MENU_ITEM-Copy Message");
    assert_eq!(
        copied(cx).as_deref().map(str::trim_end),
        Some(report.trim_end())
    );

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Copy Conversation as Markdown");
    let conversation = copied(cx).expect("the conversation is copied");
    let position = |text: &str| conversation.find(text).expect("it is all there");
    assert!(position("Read the spec") < position("A paragraph of the report."));

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Scroll to Top");
    draw(cx);
    assert_bounds(cx, "thread-child-task-child-1");
    assert!(!has_bounds(cx, "thread-child-tool-child-1-1"));
    controls_tests::right_click(cx, "thread-child-task-text-child-1");
    click_at(cx, "MENU_ITEM-Scroll to Bottom");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-child-tool-child-1-1");
    view.read_with(cx, |view, cx| {
        let opened = view.timeline.read(cx).opened.as_ref();
        assert!(opened.is_some_and(|opened| opened.list.is_following_tail()));
    });
}

#[gpui::test]
async fn finished_subagents_stay_in_the_bar_until_the_next_turn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                if message["params"]["prompt"][0]["text"] == "go" {
                    for state in [
                        json!({"background": [], "state": "running"}),
                        json!({"background": [], "state": "idle", "stopReason": "end_turn"}),
                    ] {
                        agent.update(
                            "session-1",
                            json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                                "title": "Scout", "state": state}),
                        );
                    }
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-subagents-header");
    assert_bounds(cx, "thread-subagent-row-child-1");

    cx.simulate_input("next");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "thread-subagents"));
}
