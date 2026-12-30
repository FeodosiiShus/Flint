use gpui::TestAppContext;
use serde_json::json;
use workspace::AppState;

use crate::{
    Harness,
    acp::tests::{FakeLauncher, method},
    tests::window::{self, add_session, click_painted, draw, painted},
};

/// An agent that is still answering, so that the test writes the answer.
fn answering_agent() -> std::sync::Arc<FakeLauncher> {
    std::sync::Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn a_finished_mermaid_block_of_an_answer_is_a_diagram_that_opens_large(
    cx: &mut TestAppContext,
) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let launcher = answering_agent();
    let (view, mut cx) = window::open(app_state, Vec::new(), launcher.clone(), cx);
    let cx = &mut cx;
    let session = add_session(&view, Harness::ClaudeCode, "first", cx);
    view.update_in(cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw(cx);
    cx.simulate_input("Draw it");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let write = |text: &str| {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text}}),
        );
    };

    write("```mermaid\nflowchart LR\n    Start --> Finish\n");
    cx.run_until_parked();
    draw(cx);
    assert!(painted(cx, "markdown-code-block-0"));
    assert!(!painted(cx, "markdown-diagram-0"));

    write("```\n\nThat is all.");
    cx.run_until_parked();
    draw(cx);
    assert!(painted(cx, "markdown-diagram-0"));
    assert!(!painted(cx, "markdown-code-block-0"));

    click_painted("markdown-diagram-0", cx);
    assert!(painted(cx, "picture-viewer-1"));
    cx.simulate_keystrokes("escape");
    assert!(!painted(cx, "picture-viewer"));
}
