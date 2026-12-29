use super::{
    view_tests::{answer, user},
    *,
};
use crate::thread::{
    omp::tests::{omp_agent, session_id},
    sessions::ChosenOption,
};

fn omp_task_ask_before_commands(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.restore_options(vec![ChosenOption {
                option: "flint_approvals".into(),
                value: "ask".into(),
            }]);
            cx.notify();
        });
    });
}

fn omp_task_tool_call(tasks: &Value) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "call_task",
        "name": "task",
        "title": "Delegate",
        "kind": "other",
        "status": "pending",
        "rawInput": {"tasks": tasks, "i": "Delegate"}
    })
}

fn omp_task_permission_request(tasks: Option<&Value>) -> Value {
    let mut tool_call = json!({
        "toolCallId": "call_task",
        "title": "task",
        "kind": "other",
        "status": "pending"
    });
    if let Some(tasks) = tasks {
        tool_call["rawInput"] = json!({"tasks": tasks, "i": "Delegate"});
    }
    json!({
        "sessionId": session_id(),
        "toolCall": tool_call,
        "options": [
            {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "always", "name": "Always allow in this session", "kind": "allow_always"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
        ]
    })
}

fn omp_task_launcher(tasks: Value, repeat_tasks_in_request: bool) -> Arc<FakeLauncher> {
    omp_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let session = session_id();
        agent.update(&session, omp_task_tool_call(&tasks));
        let request = if repeat_tasks_in_request {
            omp_task_permission_request(Some(&tasks))
        } else {
            omp_task_permission_request(None)
        };
        agent.ask("ask-1", "session/request_permission", request);
    })
}

fn omp_task_screen_text(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                [node.label(), node.value()]
                    .into_iter()
                    .flatten()
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn omp_task_assert_card_text(cx: &mut VisualTestContext, title: &str, entries: &[&str]) {
    let text = omp_task_screen_text(cx);
    assert!(
        text.contains(title),
        "the approval card says {title:?}: {text}"
    );
    assert!(
        !text.contains("omp wants to use a tool"),
        "the card says what is about to happen: {text}"
    );
    for entry in entries {
        assert!(
            text.contains(entry),
            "the approval card shows {entry:?}: {text}"
        );
    }
}

fn task_approval_launcher(tool_name: &str, title: &str, raw_input: Value) -> Arc<FakeLauncher> {
    let tool_call = json!({
        "toolCallId": "call_tool",
        "name": tool_name,
        "title": title,
        "kind": "other",
        "status": "pending",
        "rawInput": raw_input
    });
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                let mut update = tool_call.clone();
                update["sessionUpdate"] = "tool_call".into();
                agent.update("session-1", update);
                agent.ask(
                    "ask-1",
                    "session/request_permission",
                    json!({
                        "sessionId": "session-1",
                        "toolCall": tool_call.clone(),
                        "options": [
                            {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                            {"optionId": "always", "name": "Always allow in this session", "kind": "allow_always"},
                            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
                        ]
                    }),
                );
            }
            _ => {}
        }
    }))
}

#[gpui::test]
async fn omp_task_approval_shows_subagent_count_names_and_tasks(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let tasks = json!([
        {"name": "Scanner", "task": "List the files"},
        {"name": "Reader", "task": "Read the readme"},
    ]);
    let launcher = omp_task_launcher(tasks, true);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    omp_task_ask_before_commands(&view, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    assert_bounds(cx, "question-title");
    assert_bounds(cx, "permission-option-0-0");
    omp_task_assert_card_text(
        cx,
        "omp wants to start 2 subagents",
        &["Scanner", "List the files", "Reader", "Read the readme"],
    );
}

#[gpui::test]
async fn omp_task_approval_shows_a_single_subagent_without_raw_input_in_the_request(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let tasks = json!([{"name": "Scout", "task": "Map the repository"}]);
    let launcher = omp_task_launcher(tasks, false);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    omp_task_ask_before_commands(&view, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    assert_bounds(cx, "question-title");
    assert_bounds(cx, "permission-option-0-0");
    omp_task_assert_card_text(
        cx,
        "omp wants to start 1 subagent",
        &["Scout", "Map the repository"],
    );
}

#[gpui::test]
async fn omp_task_approval_above_the_composer_lists_subagents_when_out_of_sight(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let tasks = json!([
        {"name": "Scanner", "task": "List the files"},
        {"name": "Reader", "task": "Read the readme"},
    ]);
    let launcher = omp_task_launcher(tasks, true);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    omp_task_ask_before_commands(&view, cx);
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);

    assert_bounds(cx, "permission-card-0");
    assert_bounds(cx, "question-title");
    assert_bounds(cx, "permission-option-0-0");
    omp_task_assert_card_text(
        cx,
        "omp wants to start 2 subagents",
        &["Scanner", "List the files", "Reader", "Read the readme"],
    );
}

#[gpui::test]
async fn omp_task_approval_leaves_other_tools_alone(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let raw_input = json!({"tasks": [
        {"name": "Scanner", "task": "List the files"},
        {"name": "Reader", "task": "Read the readme"},
    ]});
    for (harness, tool_name) in [
        (Harness::ClaudeCode, "task"),
        (Harness::ClaudeCode, "add_tasks"),
        (Harness::Omp, "add_tasks"),
    ] {
        let launcher = task_approval_launcher(tool_name, tool_name, raw_input.clone());
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        cx.simulate_resize(gpui::size(px(1500.), px(900.)));
        cx.run_until_parked();
        if harness == Harness::Omp {
            omp_task_ask_before_commands(&view, cx);
        }
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        draw(cx);
        draw(cx);

        assert_bounds(cx, "question-title");
        assert_bounds(cx, "permission-option-0-0");
        let text = omp_task_screen_text(cx);
        let generic = format!("{} wants to use a tool", harness.name());
        assert!(text.contains(&generic), "{harness:?} {tool_name}: {text}");
        assert!(
            !text.contains("wants to start"),
            "{harness:?} {tool_name}: {text}"
        );
        assert!(!text.contains("Scanner"), "{harness:?} {tool_name}: {text}");
        assert!(
            !text.contains("List the files"),
            "{harness:?} {tool_name}: {text}"
        );
        assert!(text.contains(tool_name), "{harness:?} {tool_name}: {text}");
    }
}

#[gpui::test]
async fn omp_task_approval_shows_a_single_flat_task(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = task_approval_launcher(
        "task",
        "Delegate",
        json!({"agent": "explorer", "task": "Map the repository", "i": "Explore"}),
    );
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    omp_task_ask_before_commands(&view, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    assert_bounds(cx, "question-title");
    assert_bounds(cx, "permission-option-0-0");
    omp_task_assert_card_text(
        cx,
        "omp wants to start 1 subagent",
        &["explorer", "Map the repository"],
    );
}
