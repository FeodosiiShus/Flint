//! The opened steps, the plan, a question and the menu of the plus button, each beside its place
//! on the design sheets of the Agents window.

use serde_json::Value;

use super::*;

/// Where each part is on its sheet.
const OPENED_STEPS: Region = (450, 440, 1125, 330);
const QUESTION: Region = (450, 1160, 1125, 225);
const PLAN: Region = (450, 1540, 1125, 215);
const PLUS_MENU: Region = (430, 1362, 392, 310);

fn step(id: &str, name: &str, kind: &str, input: Value, details: Value, output: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": name, "name": name,
        "kind": kind, "status": "completed", "rawInput": input,
        "rawOutput": {"details": details, "content": [{"type": "text", "text": output}]}})
}

fn steps_and_questions() -> Vec<Value> {
    let entry = |content: &str, status: &str| json!({"content": content, "priority": "medium", "status": status});
    vec![
        step(
            "read",
            "read",
            "read",
            json!({"path": "3.log:-25"}),
            json!({}),
            "",
        ),
        step(
            "check",
            "bash",
            "execute",
            json!({"command": "cargo check -p gpui --tests"}),
            json!({"wallTimeMs": 174000}),
            "Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 54s\n\
             0 errors, 1 future-incompat warning",
        ),
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text",
            "text": "The macOS compile finished cleanly in about three minutes"}}),
        step(
            "search",
            "grep",
            "search",
            json!({"pattern": "core-graphics"}),
            json!({"matchCount": 21}),
            "",
        ),
        json!({"sessionUpdate": "plan", "entries": [
            entry("List the open pull requests", "completed"),
            entry("Read diffs, reviews and CI", "in_progress"),
            entry("Estimate the work for each", "pending"),
        ]}),
        json!({"jsonrpc": "2.0", "id": "push", "method": "session/request_permission", "params": {
            "sessionId": "parts",
            "toolCall": {"toolCallId": "push", "title": "git push origin main",
                "kind": "execute", "status": "pending",
                "rawInput": {"command": "git push origin main"}},
            "options": [
                {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            ],
        }}),
    ]
}

fn open_parts(project: &mut Project, updates: Vec<Value>, ends_turn: bool) -> VisualTestContext {
    let code_window = project.cx.update(|window, _| window.window_handle());
    let agents_window = TestAppContext::update(&mut project.cx, |cx| {
        agents_window::test_support::open_design_parts(updates, ends_turn, code_window, cx)
    })
    .expect("the agents window opens");
    let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
    agents.simulate_resize(WINDOW);
    agents.simulate_scale_factor_change(SCALE);
    settle_agents(&mut agents);
    agents
}

fn click(agents: &mut VisualTestContext, selector: &'static str) {
    let bounds = agents
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    agents.simulate_click(bounds.center(), gpui::Modifiers::default());
    settle_agents(agents);
}

/// The corner of the element in the picture of the window, a little outside of it as on the sheets.
fn corner(agents: &mut VisualTestContext, selector: &'static str, margin: f32) -> (u32, u32) {
    let bounds = agents
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    let pixels = |value: Pixels| ((f32::from(value) - margin).max(0.) * SCALE).round() as u32;
    (pixels(bounds.left()), pixels(bounds.top()))
}

#[test]
fn draws_the_windows_of_the_design_pictures_with_parts() {
    run_design_test_with_renderer(gpui_platform::current_headless_renderer, async |cx| {
        let (mut project, _fs) = open_web_app(cx).await;
        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                scale: SCALE,
                ..DEFAULT_CONFIGURATION
            },
        );

        let mut agents = open_parts(&mut project, steps_and_questions(), false);
        click(&mut agents, "thread-steps-1");
        click(&mut agents, "thread-tool-header-2");
        let steps = corner(&mut agents, "thread-steps-1", 8.);
        let question = corner(&mut agents, "thread-tool-5", 4.);
        let plan = corner(&mut agents, "thread-activity", 4.);
        let picture = save(&mut agents, "agents-steps");
        compare_parts(
            "agents_window",
            "steps",
            &[
                (OPENED_STEPS, &picture, steps),
                (QUESTION, &picture, question),
                (PLAN, &picture, plan),
            ],
        );
        std::fs::rename(
            output_directory().join("compare-steps.png"),
            output_directory().join("compare-steps-parts.png"),
        )
        .expect("the comparison is renamed");

        // Without a question the plan stays open.
        let plan_alone = steps_and_questions()
            .into_iter()
            .filter(|update| update["sessionUpdate"] == "plan")
            .collect();
        let mut agents = open_parts(&mut project, plan_alone, false);
        let plan = corner(&mut agents, "thread-activity", 4.);
        let picture = save(&mut agents, "agents-plan");
        compare_parts("agents_window", "steps", &[(PLAN, &picture, plan)]);
        std::fs::rename(
            output_directory().join("compare-steps.png"),
            output_directory().join("compare-plan-open.png"),
        )
        .expect("the comparison is renamed");

        let mut agents = open_parts(&mut project, Vec::new(), true);
        click(&mut agents, "composer-menu");
        let menu = corner(&mut agents, "SURFACE-Popup", 6.);
        let picture = save(&mut agents, "agents-plus-menu");
        compare_parts(
            "agents_window",
            "message-field",
            &[(PLUS_MENU, &picture, menu)],
        );
        std::fs::rename(
            output_directory().join("compare-message-field.png"),
            output_directory().join("compare-plus-menu.png"),
        )
        .expect("the comparison is renamed");
    });
}
