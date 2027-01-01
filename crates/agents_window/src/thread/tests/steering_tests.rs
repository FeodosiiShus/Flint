use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher};
use parking_lot::Mutex;
use serde_json::{Value, json};

pub(super) fn steering_agent(
    outcome: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
    pending_turn: Arc<Mutex<Option<Value>>>,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}},
            "_meta": {"steering": {"supported": true}}}),
        json!({"sessionId": "session-1"}),
        move |message, agent| match method(message) {
            Some("session/prompt") => {
                let mut pending_turn = pending_turn.lock();
                if pending_turn.is_none() {
                    *pending_turn = Some(message["id"].clone());
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            }
            Some("_session/steering") => outcome(message, agent),
            _ => {}
        },
    )
}

#[gpui::test]
async fn messages_during_a_turn_join_it_when_the_agent_steers(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.respond(&message["id"], json!({"outcome": "injected"})),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("also check the tests".into(), cx)
    });
    cx.run_until_parked();

    let steers = requests(&launcher, "_session/steering");
    assert_eq!(steers.len(), 1);
    assert_eq!(
        steers[0]["params"],
        json!({
            "sessionId": "session-1",
            "prompt": [{"type": "text", "text": "also check the tests"}],
            "_meta": {"steering": {"idleBehavior": "promptRequired"}},
        })
    );
    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the steered message needs no turn of its own"
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.supports_steering);
        assert_eq!(
            summary(thread),
            ["user: first", "user: also check the tests"]
        );
    });
}

#[gpui::test]
async fn a_slow_steered_message_is_not_sent_again(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let pending_steer = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        {
            let pending_steer = pending_steer.clone();
            move |message, _| *pending_steer.lock() = Some(message["id"].clone())
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    cx.executor().advance_clock(Duration::from_secs(61));
    cx.run_until_parked();
    let steer = pending_steer.lock().clone().expect("the steer waits");
    launcher
        .agent()
        .respond(&steer, json!({"outcome": "injected"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first", "user: second"]);
        assert!(thread.queue().is_empty());
    });

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(summary(thread), ["user: first", "user: second"]);
    });
}

#[gpui::test]
async fn a_steer_the_agent_turns_down_gets_its_own_turn(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| {
            agent.respond(
                &message["id"],
                json!({"outcome": "promptRequired", "reason": "noRunningTurn"}),
            )
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Codex, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "second");
    thread.read_with(cx, |thread, _| assert!(thread.supports_steering));
}

#[gpui::test]
async fn a_failing_steer_falls_back_to_waiting(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.fail(&message["id"], "Method not found"),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Omp, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.supports_steering, "it is not tried again");
    });
    thread.update(cx, |thread, cx| thread.send("third".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    let texts = prompts
        .iter()
        .map(|prompt| &prompt["params"]["prompt"][0]["text"])
        .collect::<Vec<_>>();
    assert_eq!(texts, ["first", "second", "third"]);
}

pub(super) fn send_with_image(
    thread: &Entity<AgentThread>,
    text: &str,
    data: &str,
    cx: &mut TestAppContext,
) {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("base64");
    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes));
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image]);
        thread.send(text.to_string(), cx);
    });
    cx.run_until_parked();
}

pub(super) fn text_block(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

pub(super) fn image_block(data: &str) -> Value {
    json!({"type": "image", "data": data, "mimeType": "image/png"})
}

pub(super) fn end_turn(
    launcher: &Arc<FakeLauncher>,
    pending_turn: &Mutex<Option<Value>>,
    cx: &mut TestAppContext,
) {
    let turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

pub(super) fn prompt_blocks_sent(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    requests(launcher, name)
        .iter()
        .map(|request| request["params"]["prompt"].clone())
        .collect()
}
