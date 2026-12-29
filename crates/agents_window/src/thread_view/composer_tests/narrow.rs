//! The composer in a narrow window.

use super::*;

#[gpui::test]
async fn narrow_composer_and_footer_labels_stay_inside_the_viewport(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let long_name = "very-long-model-name-".repeat(12);
    let models = json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "openai/long-model",
            "options": [
                {"value": "openai/long-model", "name": long_name},
                {"value": "openai/other", "name": "Other"},
            ],
        },
        {
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "default",
            "options": [
                {"value": "default", "name": "Default"},
                {"value": "plan", "name": "Plan"},
            ],
        },
    ]);
    let launcher = agent(json!([]), models);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(760.), px(720.)));
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Idle;
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(1),
                output_tokens: Some(19_300),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    let composer = assert_bounds(cx, "thread-composer");
    let picker = assert_bounds(cx, "thread-model-picker");
    let send = assert_bounds(cx, "ICON-ArrowUp");
    let footer = assert_bounds(cx, "session-footer");
    assert!(composer.right() <= timeline.right() + px(2.));
    assert!(footer.right() <= timeline.right() + px(2.));
    assert!(picker.right() <= send.left() + px(1.));
    assert!(send.right() <= composer.right() + px(1.));
    let details = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
    let (_, speed) = details
        .iter()
        .find(|(label, _)| label.as_ref() == "Speed")
        .expect("the speed is in the details");
    assert!(speed.ends_with(" tok/s"), "{speed}");
}

#[gpui::test]
async fn narrow_subagent_view_keeps_its_header_inside_the_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(760.), px(720.)));
    cx.run_until_parked();
    let task = tool_entry(
        "task-narrow",
        "Delegate",
        ToolKind::Other,
        ToolCallStatus::InProgress,
        Some("task"),
        Some(json!({"tasks": [{"name": "Scanner"}]})),
        Some(json!({"details": {"progress": [{
            "index": 0,
            "id": "Scanner",
            "agent": "task",
            "status": "running",
            "task": "Complete assignment thoroughly: list every fixture file in the repository",
            "assignment": "List every fixture file",
            "description": "List every fixture file",
            "recentTools": [{"tool": "bash", "args": "ls"}],
            "toolCount": 1,
            "tokens": 2200,
            "durationMs": 2000,
            "contextTokens": 1000,
            "contextWindow": 10000,
            "resolvedModelIdentity": "anthropic/claude-sonnet-4-5"
        }]}})),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(task)]);
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    draw(cx);

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    let header = assert_bounds(cx, "subagent-header");
    let name = assert_bounds(cx, "subagent-name");
    let role = assert_bounds(cx, "subagent-role");
    let model = assert_bounds(cx, "subagent-model");
    let stats = assert_bounds(cx, "subagent-stats");
    assert!(header.right() <= timeline.right() + px(1.));
    for (label, bounds) in [
        ("name", name),
        ("role", role),
        ("model", model),
        ("stats", stats),
    ] {
        assert!(
            bounds.left() + px(1.) >= header.left(),
            "{label} starts outside the header: {bounds:?} vs {header:?}"
        );
        assert!(
            bounds.right() <= header.right() + px(1.),
            "{label} is clipped by the header: {bounds:?} vs {header:?}"
        );
        assert!(bounds.top() + px(1.) >= header.top(), "{label}");
        assert!(bounds.bottom() <= header.bottom() + px(1.), "{label}");
    }
    assert!(stats.size.width.as_f32() > 80.);
}
