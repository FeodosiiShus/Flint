use super::*;

/// Config options where each model brings its own thinking levels, as
/// Claude Code's and Codex's do.
pub(super) fn options_with_thinking(model: &str) -> Value {
    let levels = if model == "opus" {
        json!([{"value": "low", "name": "Low"}, {"value": "max", "name": "Max"}])
    } else {
        json!([{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}])
    };
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": model, "options": [
                {"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": levels},
    ])
}

#[gpui::test]
async fn a_start_model_that_cannot_be_reached_holds_the_first_prompt(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => {
                    agent.fail(id, "connection reset while contacting the model service")
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let thread = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the prompt is not sent to the model the session is on"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.status,
            ThreadStatus::Failed("The model could not be set, so the message was not sent.".into())
        );
        assert_eq!(
            thread
                .unanswered_messages()
                .iter()
                .map(|message| message.text.to_string())
                .collect::<Vec<_>>(),
            ["hi"],
            "the message is kept"
        );
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("sonnet".into())
        );
    });
}

#[gpui::test]
async fn picking_another_model_while_the_start_model_is_pending_goes_on_with_it(
    cx: &mut TestAppContext,
) {
    let held_opus = Arc::new(Mutex::new(None::<Value>));
    let launcher = {
        let held_opus = held_opus.clone();
        scripted_agent(
            json!({"protocolVersion": 1}),
            json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
            move |message, agent| {
                let id = &message["id"];
                match method(message) {
                    Some("session/set_config_option") if message["params"]["value"] == "opus" => {
                        *held_opus.lock() = Some(id.clone());
                    }
                    Some("session/set_config_option") => {
                        let value = message["params"]["value"].as_str().unwrap_or_default();
                        agent.respond(id, json!({"configOptions": options_with_thinking(value)}));
                    }
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        )
    };
    let thread = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    assert!(held_opus.lock().is_some(), "the chosen model is being set");

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "sonnet".into(), cx);
    });
    cx.run_until_parked();
    let opus = held_opus.lock().clone().expect("the held request");
    launcher.agent().fail(&opus, "opus is overloaded");
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the message goes on with the model picked meanwhile"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("sonnet".into())
        );
    });
}

#[gpui::test]
async fn stopping_while_the_start_model_is_being_set_stays_stopped(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None::<Value>));
    let launcher = {
        let held = held.clone();
        scripted_agent(
            json!({"protocolVersion": 1}),
            json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
            move |message, agent| match method(message) {
                Some("session/set_config_option") => *held.lock() = Some(message["id"].clone()),
                Some("session/prompt") => {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
                }
                _ => {}
            },
        )
    };
    let thread = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    assert!(held.lock().is_some(), "the chosen model is being set");

    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert!(requests(&launcher, "session/prompt").is_empty());
    thread.read_with(cx, |thread, _| {
        assert!(
            matches!(thread.status, ThreadStatus::Closed(_)),
            "{:?}",
            thread.status
        );
        assert!(thread.was_stopped());
    });
}

#[gpui::test]
async fn a_start_model_the_agent_is_already_on_is_not_unapplied(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("opus")}),
        |message, agent| match method(message) {
            Some("session/set_config_option") => {
                let value = message["params"]["value"].as_str().unwrap_or_default();
                agent.respond(
                    &message["id"],
                    json!({"configOptions": options_with_thinking(value)}),
                );
            }
            Some("session/prompt") => {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
            }
            _ => {}
        },
    );
    let thread = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/set_config_option").is_empty(),
        "nothing had to be changed"
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| assert_eq!(thread.unapplied_model(), None));
}

#[gpui::test]
async fn two_refused_models_in_a_row_still_hold_the_first_prompt(cx: &mut TestAppContext) {
    let held_haiku = Arc::new(Mutex::new(None::<Value>));
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "opus", "options": [
                {"value": "opus", "name": "Opus"}, {"value": "haiku", "name": "Haiku"},
                {"value": "sonnet", "name": "Sonnet"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": [{"value": "low", "name": "Low"}]},
    ]);
    let launcher = {
        let held_haiku = held_haiku.clone();
        scripted_agent(
            json!({"protocolVersion": 1}),
            json!({"sessionId": "session-1", "configOptions": options}),
            move |message, agent| {
                let id = &message["id"];
                match method(message) {
                    Some("session/set_config_option") if message["params"]["value"] == "haiku" => {
                        *held_haiku.lock() = Some(id.clone());
                    }
                    Some("session/set_config_option") => agent.fail(id, "sonnet is unavailable"),
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        )
    };
    let thread = start(&launcher, Some("hi"), Some("haiku"), cx);
    cx.run_until_parked();
    assert!(held_haiku.lock().is_some(), "the chosen model is being set");

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "sonnet".into(), cx);
    });
    cx.run_until_parked();
    let haiku = held_haiku.lock().clone().expect("the held request");
    launcher.agent().fail(&haiku, "haiku is overloaded");
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the prompt is not sent to the model the session is on"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.status,
            ThreadStatus::Failed("The model could not be set, so the message was not sent.".into())
        );
        assert_eq!(thread.unapplied_model(), Some("sonnet".into()));
    });
}

#[gpui::test]
async fn a_refused_start_model_without_a_message_does_not_say_so(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => agent.fail(id, "opus is overloaded"),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let thread = start(&launcher, None, Some("opus"), cx);
    cx.run_until_parked();
    assert!(requests(&launcher, "session/prompt").is_empty());
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.status,
            ThreadStatus::Failed("The model could not be set.".into())
        );
    });
}

#[gpui::test]
async fn an_unconfirmed_start_model_holds_the_first_prompt(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| match method(message) {
            Some("session/prompt") => {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
            }
            _ => {}
        },
    );
    let thread = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/set_config_option").len(), 1);
    assert!(requests(&launcher, "session/prompt").is_empty());
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting)
    });

    cx.executor().advance_clock(Duration::from_secs(21));
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the prompt is not sent while the chosen model is unconfirmed"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.status,
            ThreadStatus::Failed("The model could not be set, so the message was not sent.".into())
        );
        assert_eq!(
            thread
                .unanswered_messages()
                .iter()
                .map(|message| message.text.to_string())
                .collect::<Vec<_>>(),
            ["hi"],
            "the message is kept"
        );
    });
}
