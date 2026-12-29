use std::sync::Arc;

use gpui::{Modifiers, Pixels, TestAppContext};
use serde_json::{Value, json};

use super::tests::TestWindow;
use crate::{
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    tests::{shell::install_every_harness, window::init},
};

fn model_options(current: &str) -> Value {
    json!([{
        "id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": current,
        "options": [
            {"value": "auto", "name": "Auto"},
            {"value": "minimax-m2.5", "name": "minimax-m2.5"},
        ],
    }])
}

fn start_page_models_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "s", "configOptions": model_options("auto")}),
                ),
                Some("session/set_config_option") => {
                    let value = message["params"]["value"].as_str().unwrap_or("auto");
                    agent.respond(id, json!({"configOptions": model_options(value)}));
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ))
}

fn open_start_model_menu(window: &mut TestWindow) {
    window.draw();
    let trigger = window.expect_bounds("start-page-model-picker");
    window
        .cx
        .simulate_click(trigger.center(), Modifiers::none());
    window.cx.run_until_parked();
    for _ in 0..8 {
        window.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        window.cx.run_until_parked();
        if window.view.read_with(&window.cx, |this, _| {
            !this.model_probes.contains_key(&this.selected_harness)
        }) && window.view.update_in(&mut window.cx, |this, window, cx| {
            this.model_menu.is_focused(window, cx)
        }) {
            break;
        }
    }
    window.draw();
}

fn send_button_edges(window: &mut TestWindow) -> (Pixels, Pixels) {
    let card = window.expect_bounds("start-session-card");
    let attach = window.expect_bounds("attach-files");
    let send = window.expect_bounds("start-agent-session");
    (send.right(), card.right() - (attach.left() - card.left()))
}

#[gpui::test]
async fn the_send_button_stays_at_the_right_edge_of_a_short_and_a_long_model_name(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let mut window = TestWindow::open_with(app_state, start_page_models_agent(), cx);
    install_every_harness(&mut window);
    window.click("harness-pill-kiro-cli");

    open_start_model_menu(&mut window);
    window.click("model-choice-auto");
    window.cx.run_until_parked();
    window.draw();
    assert!(
        window.bounds("start-page-effort-picker").is_none(),
        "Auto offers no effort, so the model menu stands alone beside the send button"
    );
    let short_picker_width = window.expect_bounds("start-page-model-picker").size.width;
    let (short_edge, expected_edge) = send_button_edges(&mut window);
    assert_eq!(
        short_edge, expected_edge,
        "the send button is at the right edge of the card with the short model name"
    );

    open_start_model_menu(&mut window);
    window.click("model-choice-minimax-m2.5");
    window.cx.run_until_parked();
    window.draw();
    let long_picker_width = window.expect_bounds("start-page-model-picker").size.width;
    assert!(
        long_picker_width > short_picker_width,
        "choosing minimax-m2.5 shows a longer model name: {long_picker_width:?} vs {short_picker_width:?}"
    );
    let (long_edge, long_expected) = send_button_edges(&mut window);
    assert_eq!(
        long_edge, long_expected,
        "the send button is at the right edge of the card with the longer model name"
    );
    assert_eq!(
        long_edge, short_edge,
        "the send button does not jump when the model name changes"
    );
}
