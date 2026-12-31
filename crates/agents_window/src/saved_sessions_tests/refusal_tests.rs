use super::*;

const REFUSED: &str = "opencode-go/deepseek-v4-flash";
const REFUSAL: &str = "HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go";

fn refusing_launcher() -> Arc<FakeLauncher> {
    let current_model = Arc::new(Mutex::new(REFUSED.to_string()));
    agent(Harness::Omp, move |message, agent| {
        let mut options = recorded(Harness::Omp).1["configOptions"].clone();
        for option in options.as_array_mut().expect("the options") {
            if option["category"] == "model" {
                option["currentValue"] = json!(REFUSED);
                option["options"] = json!([
                    {"value": REFUSED, "name": "DeepSeek V4 Flash"},
                    {"value": "opencode-go/deepseek-v4.1-flash-1214", "name": "DeepSeek V4.1 Flash 1214"},
                    {"value": "anthropic/claude", "name": "Claude"},
                ]);
            }
        }
        match method(message) {
            Some("session/new") => {
                agent.respond(
                    &message["id"],
                    json!({"sessionId": "new", "configOptions": options}),
                );
                true
            }
            Some("session/set_config_option") => {
                if message["params"]["configId"] == json!("model")
                    && let Some(value) = message["params"]["value"].as_str()
                {
                    *current_model.lock() = value.to_string();
                }
                let mut current = options.clone();
                if let Some(model) = current.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["category"] == "model")
                }) {
                    model["currentValue"] = json!(current_model.lock().clone());
                }
                agent.respond(&message["id"], json!({"configOptions": current}));
                true
            }
            Some("session/prompt") => {
                if current_model.lock().as_str() == REFUSED {
                    agent.fail(&message["id"], REFUSAL);
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
                true
            }
            _ => false,
        }
    })
}

fn refused_is_listed(window: &mut TestWindow) -> bool {
    listed_models(window).iter().any(|model| model == REFUSED)
}

fn stored_rejected(window: &TestWindow) -> Option<Vec<String>> {
    window.view.read_with(&window.cx, |this, cx| {
        this.store
            .read(cx)
            .model_catalog(Harness::Omp)
            .map(|catalog| {
                catalog
                    .rejected
                    .iter()
                    .map(|model| model.to_string())
                    .collect()
            })
    })
}

#[gpui::test]
async fn a_model_a_provider_refuses_leaves_the_picker(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = refusing_launcher();
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert!(
        refused_is_listed(&mut window),
        "the refused model is offered at first"
    );
    window.click("model-choice-opencode-go/deepseek-v4-flash");
    let id = add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.cx.run_until_parked();
    let thread = session_thread(&window, id);
    thread.read_with(&window.cx, |thread, _| {
        assert!(
            thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Notice { text, .. }
                if text.contains("DeepSeek V4 Flash") && text.contains("isn't included"))),
            "the user is told the model is not included"
        );
        let option = thread.option(OptionCategory::Model).expect("the models");
        assert!(
            option
                .choices
                .iter()
                .all(|choice| choice.value.as_ref() != REFUSED),
            "the refused model leaves the session's list"
        );
        assert_eq!(
            option.current.as_ref(),
            "opencode-go/deepseek-v4.1-flash-1214",
            "the session's current model moves to a remaining one"
        );
        assert_eq!(
            thread
                .chosen_model()
                .map(|model| model.to_string())
                .as_deref(),
            Some("opencode-go/deepseek-v4.1-flash-1214")
        );
    });

    // In the same session, choosing another model still works and the agent's
    // fresh list (which puts the refused model back) does not re-offer it.
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    assert!(
        !refused_is_listed(&mut window),
        "the in-session picker does not re-offer it"
    );
    window.click("model-choice-anthropic/claude");
    window.cx.run_until_parked();
    thread.read_with(&window.cx, |thread, _| {
        let option = thread.option(OptionCategory::Model).expect("the models");
        assert!(
            option
                .choices
                .iter()
                .all(|choice| choice.value.as_ref() != REFUSED),
            "a fresh list from the agent does not put the refused model back"
        );
        assert_eq!(option.current.as_ref(), "anthropic/claude");
    });
    send(&mut window, "follow up");
    window.cx.run_until_parked();
    assert!(
        !thread.read_with(&window.cx, |thread, _| thread.last_turn_failed()),
        "the follow-up on an included model answers"
    );
    assert_eq!(
        stored_rejected(&window),
        Some(vec![REFUSED.to_string()]),
        "the refusal is kept with the catalog"
    );

    // The start page no longer offers it, and the picked model is remembered.
    window.press("cmd-w");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert!(
        !refused_is_listed(&mut window),
        "the refused model leaves the start page"
    );
    assert_eq!(
        start_label(&window),
        "Claude",
        "the model picked after the refusal is remembered"
    );

    // A fresh probe lists it again in omp, but Flint keeps it out.
    let mut window = restart(window, launcher);
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert!(
        !refused_is_listed(&mut window),
        "a restart does not bring the refused model back"
    );
}

#[gpui::test]
async fn a_refusal_without_a_stored_catalog_is_not_offered_again(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = refusing_launcher();
    let mut window = open(app_state, launcher.clone(), cx);
    // The version keep_models will compare with, as detection would set it.
    window.view.update(&mut window.cx, |this, _| {
        this.agent_versions.insert(Harness::Omp, "v1".to_string());
        this.is_window_active = false;
    });
    assert!(
        stored_rejected(&window).is_none(),
        "no catalog is stored yet"
    );
    // A provider refuses the model before any catalog was stored.
    window.view.update(&mut window.cx, |this, cx| {
        this.refuse_models(Harness::Omp, &[REFUSED.into()], cx);
    });
    window.cx.run_until_parked();
    assert_eq!(
        stored_rejected(&window),
        Some(vec![REFUSED.to_string()]),
        "the refusal is stored"
    );
    // The agent lists its models again, with the refused one among them.
    window
        .view
        .update(&mut window.cx, |this, _| this.is_window_active = true);
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert!(
        !refused_is_listed(&mut window),
        "a refused model stored without a catalog is not offered again"
    );
    // After a restart the agent lists its models again, and the refused
    // model is still not offered.
    let mut window = restart(window, launcher);
    window.view.update(&mut window.cx, |this, _| {
        this.agent_versions.insert(Harness::Omp, "v1".to_string());
    });
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert!(
        !refused_is_listed(&mut window),
        "the listing after the restart does not bring the refused model back"
    );
    assert_eq!(
        stored_rejected(&window),
        Some(vec![REFUSED.to_string()]),
        "the refusal survives the listing"
    );
}
