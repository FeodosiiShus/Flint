use std::{sync::Arc, time::Duration};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;
use workspace::AppState;

use crate::{
    Harness,
    acp::tests::{FakeLauncher, method},
    tests::window::{self, add_session, click_painted, draw, painted},
};

/// An agent that is still answering, so that the test writes the answer.
fn answering_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

/// A session that was asked something, and the window it shows in.
fn answering_session(cx: &mut TestAppContext) -> (Arc<FakeLauncher>, VisualTestContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let launcher = answering_agent();
    let (view, mut cx) = window::open(app_state, Vec::new(), launcher.clone(), cx);
    let session = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw(&mut cx);
    cx.simulate_input("Draw it");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    (launcher, cx)
}

fn write_answer(launcher: &Arc<FakeLauncher>, text: &str) {
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

#[gpui::test]
async fn a_finished_mermaid_block_of_an_answer_is_a_diagram_that_opens_large(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = &mut answering_session(cx);
    write_answer(launcher, "```mermaid\nflowchart LR\n    Start --> Finish\n");
    cx.run_until_parked();
    draw(cx);
    assert!(painted(cx, "markdown-code-block-0"));
    assert!(!painted(cx, "markdown-diagram-0"));

    write_answer(launcher, "```\n\nThat is all.");
    cx.run_until_parked();
    // Text added to an answer that is being written shows a little at a time.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    assert!(painted(cx, "markdown-diagram-0"));
    assert!(!painted(cx, "markdown-code-block-0"));

    click_painted("markdown-diagram-0", cx);
    assert!(painted(cx, "picture-viewer-1"));
    cx.simulate_keystrokes("escape");
    assert!(!painted(cx, "picture-viewer"));
}

#[gpui::test]
async fn a_diagram_wider_than_the_conversation_is_scaled_down_to_it(cx: &mut TestAppContext) {
    let (launcher, cx) = &mut answering_session(cx);
    let steps: Vec<String> = (1..20)
        .map(|day| format!("S{day}[the forecast of day {day}]"))
        .collect();
    let block = format!(
        "```mermaid\nflowchart LR\n    {}\n```\n",
        steps.join(" --> ")
    );
    write_answer(launcher, &block);
    cx.run_until_parked();
    draw(cx);

    let diagram = cx
        .debug_bounds("markdown-diagram-0")
        .expect("it is painted");
    assert!(
        diagram.size.width <= crate::design::COLUMN_WIDTH,
        "{diagram:?}"
    );
}

#[gpui::test]
async fn a_diagram_turns_to_its_source_and_back(cx: &mut TestAppContext) {
    let (launcher, cx) = &mut answering_session(cx);
    write_answer(
        launcher,
        "```mermaid\nflowchart LR\n    Start --> Finish\n```\n",
    );
    cx.run_until_parked();
    draw(cx);

    hover_painted("markdown-diagram-0", cx);
    click_painted("markdown-diagram-toggle-0", cx);
    assert!(painted(cx, "markdown-code-block-0"));
    assert!(!painted(cx, "markdown-diagram-0"));

    hover_painted("markdown-code-block-0", cx);
    click_painted("markdown-diagram-toggle-0", cx);
    assert!(painted(cx, "markdown-diagram-0"));
}

#[gpui::test]
async fn a_diagram_that_cannot_be_drawn_stays_code_with_a_note(cx: &mut TestAppContext) {
    let (launcher, cx) = &mut answering_session(cx);
    write_answer(launcher, "```mermaid\nnothing that is a diagram\n```\n");
    cx.run_until_parked();
    draw(cx);

    assert!(painted(cx, "markdown-code-block-0"));
    assert!(painted(cx, "markdown-diagram-note-0"));
    assert!(!painted(cx, "markdown-diagram-0"));
}

#[gpui::test]
async fn formulas_of_an_answer_are_drawn_and_what_only_looks_like_one_is_not(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = &mut answering_session(cx);
    write_answer(
        launcher,
        "$$\\frac{a}{b}$$\n\n```math\nx^2\n```\n\nPay $5 and $10.\n\n$$\\frac{1}{$$\n",
    );
    cx.run_until_parked();
    draw(cx);

    assert!(painted(cx, "markdown-formula-0"));
    assert!(painted(cx, "markdown-formula-17"));
    assert!(!painted(cx, "markdown-code-block-17"));
    assert!(!painted(cx, "markdown-formula-45"));
}

fn hover_painted(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(selector).expect("it is painted");
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
    draw(cx);
}
