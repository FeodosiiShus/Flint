use super::*;

/// A window that starts Claude Code, whose stored models are `default` and `opus`, and whose
/// agent is now `launcher`.
pub(super) async fn window_with_stored_models(
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let app_state = app(cx).await;
    let first = agent_with_models(Harness::ClaudeCode, &["default", "opus"]);
    let mut window = open(app_state, first, cx);
    window.click("harness-pill-claude");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-opus");
    window.click("start-page-effort-picker");
    let_menu_open(&mut window);
    let mut window = restart(window, launcher);
    window.cx.update(|window, _| window.activate_window());
    window.cx.run_until_parked();
    // The activated window looks for the harnesses, of which this machine may have none.
    install_every_harness(&mut window);
    window.view.update(&mut window.cx, |this, _| {
        this.installed
            .retain(|(harness, _)| *harness == Harness::ClaudeCode);
    });
    window.click("harness-pill-claude");
    window
}

fn refusing_opus(refused: Arc<Mutex<bool>>) -> Arc<FakeLauncher> {
    agent(Harness::ClaudeCode, move |message, agent| {
        if method(message) == Some("session/set_config_option")
            && message["params"]["configId"] == "model"
            && message["params"]["value"] == "opus"
            && *refused.lock()
        {
            agent.fail(&message["id"], "opus is overloaded");
            return true;
        }
        false
    })
}

async fn a_session_whose_start_model_is_refused(
    cx: &mut TestAppContext,
) -> (TestWindow, Arc<FakeLauncher>, Arc<Mutex<bool>>) {
    let refused = Arc::new(Mutex::new(true));
    let launcher = refusing_opus(refused.clone());
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    window.type_text("fix the build");
    window.press("enter");
    window.cx.run_until_parked();
    (window, launcher, refused)
}

fn opus_sets(launcher: &Arc<FakeLauncher>) -> usize {
    requests(launcher, "session/set_config_option")
        .into_iter()
        .filter(|params| params["configId"] == "model" && params["value"] == "opus")
        .count()
}

#[gpui::test]
async fn retrying_a_session_whose_model_was_refused_tries_the_model_again(cx: &mut TestAppContext) {
    let (mut window, launcher, refused) = a_session_whose_start_model_is_refused(cx).await;
    let id = window.active().expect("the refused session is active");
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the first prompt is not sent to the model the session is on"
    );
    assert_eq!(
        session_status(&window, id),
        Some(ThreadStatus::Failed(
            "The model could not be set, so the message was not sent.".into()
        ))
    );
    let failed_thread = session_thread(&window, id).entity_id();

    *refused.lock() = false;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the kept message is sent after the retry"
    );
    assert_ne!(
        session_thread(&window, id).entity_id(),
        failed_thread,
        "the agent was started again"
    );
    assert_eq!(
        opus_sets(&launcher),
        2,
        "the chosen model is asked for again"
    );
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone())
        }),
        Some("opus".into())
    );
}

#[gpui::test]
async fn a_refused_start_model_can_go_on_with_the_model_the_session_is_on(cx: &mut TestAppContext) {
    let (mut window, launcher, _refused) = a_session_whose_start_model_is_refused(cx).await;
    let id = window.active().expect("the refused session is active");
    assert!(requests(&launcher, "session/prompt").is_empty());
    assert_eq!(
        session_status(&window, id),
        Some(ThreadStatus::Failed(
            "The model could not be set, so the message was not sent.".into()
        ))
    );

    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.set_option("model", "default".into(), cx);
    });
    window.cx.run_until_parked();
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the kept message goes on with the model the user chose instead"
    );
    assert_eq!(
        opus_sets(&launcher),
        1,
        "the refused model is not asked for again"
    );
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone())
        }),
        Some("default".into())
    );
}

#[gpui::test]
async fn retrying_a_restored_session_keeps_the_chosen_model_for_its_queued_message(
    cx: &mut TestAppContext,
) {
    let refused = Arc::new(Mutex::new(false));
    let launcher = agent(Harness::ClaudeCode, {
        let refused = refused.clone();
        move |message, agent| {
            if method(message) == Some("session/set_config_option")
                && message["params"]["configId"] == "model"
                && message["params"]["value"] == "opus"
                && *refused.lock()
            {
                agent.fail(&message["id"], "opus is overloaded");
                return true;
            }
            false
        }
    });
    let app_state = app(cx).await;
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.set_option("model", "opus".into(), cx);
    });
    window.cx.run_until_parked();
    assert_eq!(session_status(&window, id), Some(ThreadStatus::Idle));

    launcher.agent().exit();
    window.cx.run_until_parked();
    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.send("go on".into(), cx);
    });
    window.cx.run_until_parked();
    *refused.lock() = true;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(
        session_status(&window, id),
        Some(ThreadStatus::Failed(
            "The model could not be set, so the message was not sent.".into()
        ))
    );
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "only the first session's prompt so far"
    );
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .queue()
                .iter()
                .map(|queued| queued.message.text.to_string())
                .collect::<Vec<_>>()
        }),
        ["go on"],
        "the queued message is kept"
    );

    *refused.lock() = false;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(
        prompts.len(),
        2,
        "the queued message is sent after the retry"
    );
    assert_eq!(prompts[1]["prompt"][0]["text"], json!("go on"));
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone())
        }),
        Some("opus".into()),
        "the chosen model is still the one in use"
    );
    assert_eq!(
        requests(&launcher, "session/set_config_option")
            .into_iter()
            .filter(|params| params["configId"] == "model" && params["value"] == "default")
            .count(),
        0,
        "the default model never replaces the chosen one"
    );
}

fn model_sets(launcher: &Arc<FakeLauncher>, value: &str) -> usize {
    requests(launcher, "session/set_config_option")
        .into_iter()
        .filter(|params| params["configId"] == "model" && params["value"] == value)
        .count()
}

fn refusal(
    refused: Arc<Mutex<bool>>,
    holds_load: Option<Arc<Mutex<bool>>>,
) -> impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static {
    move |message, agent| {
        if holds_load
            .as_ref()
            .is_some_and(|holds_load| *holds_load.lock())
            && method(message) == Some("session/load")
        {
            return true;
        }
        if method(message) == Some("session/set_config_option")
            && message["params"]["configId"] == "model"
            && message["params"]["value"] == "opus"
            && *refused.lock()
        {
            agent.fail(&message["id"], "opus is overloaded");
            return true;
        }
        if method(message) == Some("session/set_config_option")
            && message["params"]["configId"] == "model"
            && *refused.lock()
            && holds_load.is_some()
        {
            agent.fail(&message["id"], "the model service is unreachable");
            return true;
        }
        false
    }
}

#[gpui::test]
async fn picking_a_model_while_offline_then_retrying_goes_on_with_that_model(
    cx: &mut TestAppContext,
) {
    let refused = Arc::new(Mutex::new(true));
    let holds_load = Arc::new(Mutex::new(false));
    let launcher = agent(
        Harness::ClaudeCode,
        refusal(refused.clone(), Some(holds_load.clone())),
    );
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    window.type_text("fix the build");
    window.press("enter");
    window.cx.run_until_parked();
    let id = window.active().expect("the refused session is active");
    assert!(requests(&launcher, "session/prompt").is_empty());
    assert_eq!(
        session_status(&window, id),
        Some(ThreadStatus::Failed(
            "The model could not be set, so the message was not sent.".into()
        ))
    );

    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.set_option("model", "sonnet".into(), cx);
    });
    window.cx.run_until_parked();
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the refused pick does not send the message"
    );

    *refused.lock() = false;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the kept message is sent after the retry"
    );
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone())
        }),
        Some("sonnet".into()),
        "the model picked while offline is the one in use"
    );
    assert_eq!(
        model_sets(&launcher, "sonnet"),
        2,
        "picked once, retried once"
    );
    assert_eq!(model_sets(&launcher, "opus"), 1);
}

#[gpui::test]
async fn an_interrupted_retry_does_not_bring_back_the_default_model(cx: &mut TestAppContext) {
    let refused = Arc::new(Mutex::new(false));
    let holds_load = Arc::new(Mutex::new(false));
    let launcher = agent(
        Harness::ClaudeCode,
        refusal(refused.clone(), Some(holds_load.clone())),
    );
    let app_state = app(cx).await;
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.set_option("model", "opus".into(), cx);
    });
    window.cx.run_until_parked();
    assert_eq!(session_status(&window, id), Some(ThreadStatus::Idle));

    launcher.agent().exit();
    window.cx.run_until_parked();
    session_thread(&window, id).update(&mut window.cx, |thread, cx| {
        thread.send("go on".into(), cx);
    });
    window.cx.run_until_parked();
    *refused.lock() = true;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(
        session_status(&window, id),
        Some(ThreadStatus::Failed(
            "The model could not be set, so the message was not sent.".into()
        ))
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    *holds_load.lock() = true;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    launcher.agent().exit();
    window.cx.run_until_parked();
    assert!(
        matches!(
            session_status(&window, id),
            Some(ThreadStatus::Failed(_) | ThreadStatus::Closed(_))
        ),
        "{:?}",
        session_status(&window, id)
    );

    *holds_load.lock() = false;
    *refused.lock() = false;
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(
        prompts.len(),
        2,
        "the queued message is sent after the third retry"
    );
    assert_eq!(prompts[1]["prompt"][0]["text"], json!("go on"));
    assert_eq!(
        session_thread(&window, id).read_with(&window.cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone())
        }),
        Some("opus".into()),
        "the chosen model is still the one in use"
    );
    assert_eq!(
        model_sets(&launcher, "default"),
        0,
        "the default model never replaces the chosen one"
    );
}
