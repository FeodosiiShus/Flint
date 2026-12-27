use super::*;

fn write_answer(message: &Value, answer: &Value) {
    let text = message["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let Some((_, arguments)) = text.split_once(' ') else {
        return;
    };
    let Ok(arguments) = serde_json::from_str::<Value>(arguments) else {
        return;
    };
    let Some(out) = arguments.get("out").and_then(Value::as_str) else {
        return;
    };
    std::fs::write(out, answer.to_string()).unwrap();
}

fn flint_tree_agent(tree: Value, navigation: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                    "availableCommands": [
                        {"name": "flint-tree", "description": "tree"},
                        {"name": "flint-navigate", "description": "navigate"},
                        {"name": "flint-clear", "description": "clear"},
                        {"name": "flint-btw", "description": "btw"}
                    ]}),
                );
            }
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text.starts_with("/flint-tree ") {
                    write_answer(message, &tree);
                } else if text.starts_with("/flint-navigate ") {
                    write_answer(message, &navigation);
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }))
}

#[gpui::test]
async fn omp_tree_command_opens_panel_and_navigation_restores_composer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let tree = json!({
        "leafId": "e2",
        "entries": [
            {"id": "e1", "depth": 0, "kind": "user", "text": "first question", "onPath": true},
            {"id": "e2", "depth": 1, "kind": "assistant", "text": "answer", "onPath": true}
        ]
    });
    let navigation = json!({
        "cancelled": false,
        "editorText": "first question",
        "tree": {
            "leafId": "e1",
            "entries": [
                {"id": "e1", "depth": 0, "kind": "user", "text": "first question", "onPath": true}
            ]
        }
    });
    let launcher = flint_tree_agent(tree, navigation);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("/tree".into(), cx))
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer_area.read(cx).omp_tab,
            Some(super::super::omp_panel::OmpTab::Tree)
        );
        assert!(!view.thread.read(cx).omp.extension.open_tree);
    });
    draw(cx);
    assert_bounds(cx, "omp-tree-entry-0");
    assert_bounds(cx, "omp-tree-entry-1");
    click_at(cx, "omp-tree-entry-0");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "first question");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).omp.extension.composer_text, None);
    });
    assert!(prompts(&launcher).iter().any(|prompt| {
        prompt[0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("/flint-navigate "))
    }));
}

#[gpui::test]
async fn omp_tree_error_is_shown_in_the_tree_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = flint_tree_agent(json!({"error": "tree missing"}), json!({}));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("/tree".into(), cx))
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer_area.read(cx).omp_tab,
            Some(super::super::omp_panel::OmpTab::Tree)
        );
    });
    draw(cx);
    assert_bounds(cx, "omp-tree-error");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            thread.omp.extension.tree_error.as_deref(),
            Some("Could not read the session tree: tree missing")
        );
    });
}

#[gpui::test]
async fn long_tool_output_is_not_clipped_to_a_fixed_height(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    let long_output = (0..30)
        .map(|line| format!("output line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut tool = tool_entry(
        "tool-1",
        "Run command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    tool.output = Some(long_output.into());
    push_entries(&view, cx, vec![ThreadEntry::Tool(tool)]);
    click_at(cx, "thread-tool-0");
    let output = assert_bounds(cx, "thread-output");
    let row_height = cx.update(|_, cx| crate::text_style::AgentText::Code.row_height(cx));
    assert_eq!(
        output.size.height,
        row_height * 12. + px(16.),
        "long output scrolls inside twelve lines"
    );
}

#[gpui::test]
async fn long_kiro_command_output_is_not_clipped_to_a_fixed_height(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    let long_output = (0..30)
        .map(|line| format!("output line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let tool = tool_entry(
        "cmd-1",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("run_command"),
        Some(json!({"command": "run"})),
        Some(json!({"output": long_output, "exitCode": 0})),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(tool)]);
    click_at(cx, "thread-tool-0");
    let body = assert_bounds(cx, "kiro-command-body");
    let row_height = cx.update(|_, cx| crate::text_style::AgentText::Code.row_height(cx));
    assert_eq!(
        body.size.height,
        row_height * 12. + px(16.),
        "Kiro command output scrolls inside twelve lines"
    );
}

#[gpui::test]
async fn long_omp_command_output_is_not_clipped_to_a_fixed_height(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    let long_output = (0..30)
        .map(|line| format!("output line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let tool = tool_entry(
        "bash-1",
        "$ run",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("bash"),
        Some(json!({"command": "run"})),
        Some(
            json!({"content": [{"type": "text", "text": long_output}], "details": {"wallTimeMs": 10.0}}),
        ),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(tool)]);
    click_at(cx, "thread-tool-0");
    let body = assert_bounds(cx, "omp-command");
    let row_height = cx.update(|_, cx| crate::text_style::AgentText::Code.row_height(cx));
    assert_eq!(
        body.size.height,
        row_height * 12. + px(16.),
        "omp command output scrolls inside twelve lines"
    );
}

#[gpui::test]
async fn long_kiro_command_output_shows_the_earlier_lines_count(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let long_output = (0..450)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let tool = tool_entry(
        "cmd-1",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("run_command"),
        Some(json!({"command": "run"})),
        Some(json!({"output": long_output, "exitCode": 0})),
    );
    let view_model = expect_kiro_view(&tool);
    assert_eq!(
        view_model
            .output
            .as_deref()
            .map(|text| text.lines().count()),
        Some(450)
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(tool)]);
    click_at(cx, "thread-tool-0");
    let body = assert_bounds(cx, "kiro-command-body");
    assert!(body.size.height.as_f32() > 0.);
}
