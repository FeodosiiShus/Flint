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

fn suggestion_text_bounds(
    cx: &mut VisualTestContext,
    text: &str,
    row: gpui::Bounds<gpui::Pixels>,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        let mut best: Option<(f32, gpui::Bounds<gpui::Pixels>)> = None;
        for node in window.read_accessibility_tree(cx) {
            if node.value() != Some(text) {
                continue;
            }
            let Some(rect) = node.bounds() else {
                continue;
            };
            let bounds = gpui::Bounds {
                origin: gpui::point(px((rect.x0 / scale) as f32), px((rect.y0 / scale) as f32)),
                size: gpui::size(
                    px(((rect.x1 - rect.x0) / scale) as f32),
                    px(((rect.y1 - rect.y0) / scale) as f32),
                ),
            };
            let left = bounds.left().as_f32().max(row.left().as_f32());
            let right = bounds.right().as_f32().min(row.right().as_f32());
            let top = bounds.top().as_f32().max(row.top().as_f32());
            let bottom = bounds.bottom().as_f32().min(row.bottom().as_f32());
            let overlap = (right - left).max(0.) * (bottom - top).max(0.);
            if best.as_ref().map_or(true, |(area, _)| overlap > *area) {
                best = Some((overlap, bounds));
            }
        }
        best.map(|(_, bounds)| bounds)
    })
}

#[gpui::test]
async fn a_short_hint_is_not_clipped_and_the_row_does_not_move_while_typing_its_argument(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(
        json!([{"name": "review", "description": "Review changes", "input": {"hint": "focus"}}]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.simulate_input("/review ");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(suggested(&view, cx), ["/review"]);

    let row = assert_bounds(cx, "suggestion-0");
    let list = assert_bounds(cx, "composer-suggestion-list");
    let hint = suggestion_text_bounds(cx, "focus", row).expect("the hint is drawn");
    assert!(
        hint.bottom() <= list.bottom() + px(2.) && row.bottom() <= list.bottom() + px(2.),
        "the hint is clipped: {hint:?} and {row:?} in {list:?}"
    );

    cx.simulate_input("x");
    cx.run_until_parked();
    draw(cx);
    let row_after = assert_bounds(cx, "suggestion-0");
    assert_eq!(
        row_after.top(),
        row.top(),
        "the row moved while typing its argument: {row:?} then {row_after:?}"
    );
}

#[gpui::test]
async fn moving_the_selection_to_a_command_with_a_hint_keeps_visible_rows_still(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(
        json!([
            {"name": "alpha", "description": "Alpha description"},
            {"name": "beta", "description": "Beta description", "input": {"hint": "[policies [ask-for-approval|approve-for-me] | add <preset> | remove <preset>]"}},
            {"name": "gamma", "description": "Gamma description"},
        ]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(520.), px(800.)));
    cx.simulate_input("/");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        suggested(&view, cx).iter().take(3).collect::<Vec<_>>(),
        ["/alpha", "/beta", "/gamma"],
        "the agent's commands come first, before the built-in ones"
    );

    let first = assert_bounds(cx, "suggestion-0");
    let second = assert_bounds(cx, "suggestion-1");
    let description = suggestion_text_bounds(cx, "Beta description", second)
        .expect("the description of an unselected command is drawn");
    assert!(
        description.size.width >= px(28.) && description.right() <= second.right() + px(2.),
        "the description is squeezed out by the hint: {description:?} in {second:?}"
    );

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        assert_bounds(cx, "suggestion-0").top(),
        first.top(),
        "the first row moved when a hint appeared above the field"
    );
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        assert_bounds(cx, "suggestion-0").top(),
        first.top(),
        "the first row moved when the hint went away above the field"
    );
}

#[gpui::test]
async fn a_kiro_command_with_a_long_hint_keeps_its_description_in_a_narrow_window(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.simulate_input("/permissions");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(suggested(&view, cx), ["/permissions"]);
    let wide_row = assert_bounds(cx, "suggestion-0");
    let hint = "[policies [ask-for-approval|approve-for-me] | add <preset> | remove <preset>]";
    let wide_hint =
        suggestion_text_bounds(cx, hint, wide_row).expect("the hint is drawn when wide");

    cx.simulate_resize(gpui::size(px(520.), px(800.)));
    cx.run_until_parked();
    draw(cx);
    let row = assert_bounds(cx, "suggestion-0");
    let list = assert_bounds(cx, "composer-suggestion-list");
    let narrow_hint = suggestion_text_bounds(cx, hint, row).expect("the hint is drawn when narrow");
    let description =
        suggestion_text_bounds(cx, "Show or change how Kiro handles permissions", row)
            .expect("the description is drawn when narrow");
    assert!(
        narrow_hint.right() <= row.right() + px(2.)
            && narrow_hint.bottom() <= row.bottom() + px(2.)
            && narrow_hint.top() >= list.top() - px(2.)
            && narrow_hint.bottom() <= list.bottom() + px(2.),
        "the hint is cut off: {narrow_hint:?} in {row:?} and {list:?}"
    );
    assert!(
        narrow_hint.size.width >= wide_hint.size.width - px(2.)
            || narrow_hint.size.height > wide_hint.size.height + px(2.),
        "the hint is cut short: {narrow_hint:?} vs wide {wide_hint:?}"
    );
    assert!(
        description.right() <= row.right() + px(2.)
            && description.bottom() <= row.bottom() + px(2.)
            && description.top() >= list.top() - px(2.)
            && description.bottom() <= list.bottom() + px(2.),
        "the description is outside the row: {description:?} in {row:?} and {list:?}"
    );
    assert!(
        description.size.width >= px(28.),
        "the description has no visible width: {description:?}"
    );
}
