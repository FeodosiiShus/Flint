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

/// The model omp offers and the provider accepts, and the one it rejects.
const WORKING_MODEL: &str = "opencode-go/fake-large";
const REJECTED_MODEL: &str = "opencode-go/fake-small";
/// What the provider ranked the rejected model out with, and what its row
/// shows for it in the picker.
const REFUSAL: &str = "HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go";
const NOT_AVAILABLE: &str =
    "· not available — HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go";

/// The not-available sentence painted for `model`, if its row shows one, and
/// where: `model-detail-{model}: {sentence}`.
fn shown_not_available(window: &mut TestWindow, model: &str) -> Option<(String, f32)> {
    let selector = format!("model-detail-{model}: {NOT_AVAILABLE}");
    window
        .bounds(&selector)
        .map(|bounds| (NOT_AVAILABLE.to_string(), f32::from(bounds.origin.y)))
}

fn omp_session_model(window: &TestWindow, id: ThreadId) -> Option<String> {
    session_thread(window, id).read_with(&window.cx, |thread, _| {
        thread
            .option(OptionCategory::Model)
            .map(|option| option.current.to_string())
    })
}

fn open_model_picker(window: &mut TestWindow) {
    if window
        .bounds(&format!("model-choice-{WORKING_MODEL}"))
        .is_none()
    {
        window.click("thread-model-picker");
        let_menu_open(window);
    }
}

/// Choosing `model` with a click in the open picker, and settling.
fn click_model(window: &mut TestWindow, model: &str) {
    window.click(&format!("model-choice-{model}"));
    window.cx.run_until_parked();
}

/// Searching the open picker for `query`, and settling.
fn search_models(window: &mut TestWindow, query: &str) {
    window.type_text(query);
    window.cx.run_until_parked();
}

/// Confirming the picker's selected row with the keyboard, and settling.
fn confirm_picker_choice(window: &mut TestWindow) {
    window.press("enter");
    window.cx.run_until_parked();
}

/// What the open picker shows for the two models: both listed, the refused
/// one below the working one with its reason, the working one without.
fn assert_picker_shows_mark(window: &mut TestWindow) {
    open_model_picker(window);
    assert_eq!(
        listed_models_in_order(window),
        [WORKING_MODEL, REJECTED_MODEL],
        "no model is hidden, and the refused one stands below the working one"
    );
    assert_eq!(
        shown_not_available(window, REJECTED_MODEL).map(|(sentence, _)| sentence),
        Some(NOT_AVAILABLE.to_string()),
        "its row says it is not available, with the provider's reason"
    );
    assert_eq!(
        shown_not_available(window, WORKING_MODEL),
        None,
        "the working model's row says no such thing"
    );
}

#[gpui::test]
async fn a_model_the_provider_rejects_cannot_be_chosen_in_any_omp_session(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    // The message names a model the session is not on: the session's own
    // model is the one that has to be remembered, not the message's.
    let launcher = agent(Harness::Omp, |message, agent| {
        if method(message) == Some("session/prompt")
            && message["params"]["prompt"][0]["text"] == "go on"
        {
            agent.fail(&message["id"], REFUSAL);
            return true;
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.cx.run_until_parked();
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click(&format!("model-choice-{REJECTED_MODEL}"));
    window.cx.run_until_parked();
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );

    focus_composer(&mut window);
    window.type_text("go on");
    window.press("enter");
    window.cx.run_until_parked();
    session_thread(&window, first).read_with(&window.cx, |thread, _| {
        assert!(thread.last_turn_failed(), "the turn failed");
        assert!(
            thread.entries.iter().any(|entry| matches!(
                entry,
                ThreadEntry::Notice { text, .. }
                    if text.contains("Model deepseek-v4-flash isn't included in OpenCode Go")
            )),
            "the failure is the provider rejecting the model"
        );
        assert_eq!(
            thread.chosen_model().as_deref(),
            Some(REJECTED_MODEL),
            "the session goes on with the rejected model as its model"
        );
    });

    // The rejected model stays listed, saying it is not available and why,
    // and choosing it does nothing, while the working model can still be
    // chosen. The session is back on the working model by now, so the row
    // is the disabled one.
    assert_picker_shows_mark(&mut window);
    let working_sets = model_sets(&launcher, WORKING_MODEL);
    click_model(&mut window, WORKING_MODEL);
    assert_eq!(
        model_sets(&launcher, WORKING_MODEL),
        working_sets + 1,
        "another model can be chosen"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );

    open_model_picker(&mut window);
    assert_eq!(listed_models(&mut window), [WORKING_MODEL, REJECTED_MODEL]);
    let rejected_sets = model_sets(&launcher, REJECTED_MODEL);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        rejected_sets,
        "choosing the rejected model with a click does nothing"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );

    open_model_picker(&mut window);
    window.press("down");
    confirm_picker_choice(&mut window);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        rejected_sets,
        "choosing the rejected model with the keyboard does nothing"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );

    // Searching for the rejected model puts its row under the keyboard, so
    // confirming it has to be refused itself, not just skipped on the way.
    open_model_picker(&mut window);
    search_models(&mut window, "fake-small");
    assert_eq!(
        listed_models(&mut window),
        [REJECTED_MODEL],
        "the search leaves only the rejected model's row"
    );
    assert_eq!(
        shown_not_available(&mut window, REJECTED_MODEL).map(|(sentence, _)| sentence),
        Some(NOT_AVAILABLE.to_string()),
        "its row there still says it is not available, with the provider's reason"
    );
    let working_sets = model_sets(&launcher, WORKING_MODEL);
    confirm_picker_choice(&mut window);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        rejected_sets,
        "confirming the rejected model from the keyboard does nothing"
    );
    assert_eq!(
        model_sets(&launcher, WORKING_MODEL),
        working_sets,
        "confirming it chooses no other model either"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );
    window.press("escape");
    window.cx.run_until_parked();

    // In another omp session the mark is there too.
    let second = add_session(&window.view, Harness::Omp, "second", &mut window.cx);
    assert_eq!(
        omp_session_model(&window, second).as_deref(),
        Some(WORKING_MODEL)
    );
    assert_picker_shows_mark(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        rejected_sets,
        "choosing the rejected model does nothing in the other session either"
    );
    assert_eq!(
        omp_session_model(&window, second).as_deref(),
        Some(WORKING_MODEL)
    );
}

/// What the model picker paints, in order: the model ids under their rows.
fn listed_models_in_order(window: &mut TestWindow) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = window
        .cx
        .debug_bounds_with_prefix("model-choice-")
        .into_iter()
        .map(|(selector, bounds)| {
            (
                f32::from(bounds.origin.y),
                selector.trim_start_matches("model-choice-").to_string(),
            )
        })
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows.into_iter()
        .map(|(_, model)| model)
        .filter(|model| !model.is_empty())
        .collect()
}

/// Sends `text` and settles the turn.
fn send_turn(window: &mut TestWindow, text: &str) {
    focus_composer(window);
    window.type_text(text);
    window.press("enter");
    window.cx.run_until_parked();
}

/// Opens the picker and checks what a marked model's row shows: the model
/// below the working one, with the not-available sentence in its own row,
/// and no such sentence on the working model's row.
fn assert_marked_row_shown(window: &mut TestWindow) {
    open_model_picker(window);
    assert_eq!(
        listed_models_in_order(window),
        [WORKING_MODEL, REJECTED_MODEL],
        "the refused model stands below the working one"
    );
    let rejected_bounds = window.expect_bounds(&format!("model-choice-{REJECTED_MODEL}"));
    let working_bounds = window.expect_bounds(&format!("model-choice-{WORKING_MODEL}"));
    assert!(
        rejected_bounds.origin.y > working_bounds.origin.y,
        "painted below"
    );
    let (sentence, detail_y) =
        shown_not_available(window, REJECTED_MODEL).expect("its row says not available");
    assert_eq!(sentence, NOT_AVAILABLE);
    let row_top = f32::from(rejected_bounds.origin.y);
    assert!(
        row_top <= detail_y && detail_y < row_top + f32::from(rejected_bounds.size.height),
        "the sentence sits in the rejected model's row"
    );
    assert_eq!(
        shown_not_available(window, WORKING_MODEL),
        None,
        "the working model's row says no such thing"
    );
}

#[gpui::test]
async fn only_a_provider_refusal_marks_a_model_and_a_good_turn_unmarks_it(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let fail_network = Arc::new(parking_lot::Mutex::new(true));
    let fail_refused = Arc::new(parking_lot::Mutex::new(false));
    let cap_tokens = Arc::new(parking_lot::Mutex::new(false));
    let network = fail_network.clone();
    let refused = fail_refused.clone();
    let capped = cap_tokens.clone();
    let launcher = agent(Harness::Omp, move |message, agent| {
        if method(message) == Some("session/prompt") {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or("");
            if *network.lock() && text == "network" {
                agent.fail(&message["id"], "stream error: connection reset by peer");
                return true;
            }
            if *refused.lock() && text == "go on" {
                agent.fail(&message["id"], REFUSAL);
                return true;
            }
            if *capped.lock() && text == "fill up" {
                agent.respond(&message["id"], json!({"stopReason": "max_tokens"}));
                return true;
            }
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.cx.run_until_parked();
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL)
    );

    // On the model to be, a network failure marks nothing: it can be chosen.
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );

    send_turn(&mut window, "network");
    session_thread(&window, first).read_with(&window.cx, |thread, _| {
        assert!(thread.last_turn_failed(), "the turn failed");
    });
    assert_eq!(
        thread_marked(&window, first),
        false,
        "a network failure marks nothing"
    );

    // Chosen again after the failure, the model still switches.
    open_model_picker(&mut window);
    click_model(&mut window, WORKING_MODEL);
    let sets = model_sets(&launcher, REJECTED_MODEL);
    open_model_picker(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        sets + 1,
        "a model a network failure touched can still be chosen"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );

    // The provider refuses it: now it is marked, painted last with its reason.
    *fail_network.lock() = false;
    *fail_refused.lock() = true;
    send_turn(&mut window, "go on");
    assert!(
        thread_marked(&window, first),
        "the refusal marked the model"
    );
    assert_marked_row_shown(&mut window);

    // The session is still on that model, as after any refusal. The provider
    // answering a turn on it — even one it stops at its token limit — takes
    // the mark off: it has included the model in the plan.
    *fail_refused.lock() = false;
    *cap_tokens.lock() = true;
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );
    send_turn(&mut window, "fill up");
    session_thread(&window, first).read_with(&window.cx, |thread, _| {
        assert!(!thread.last_turn_failed(), "the provider answered");
    });
    assert_eq!(
        thread_marked(&window, first),
        false,
        "a turn the provider answered unmarked the model"
    );

    // And the plain good turn still does, so refusing and answering again
    // leaves nothing marked either.
    *fail_refused.lock() = true;
    send_turn(&mut window, "go on");
    assert!(thread_marked(&window, first), "marked again");
    *fail_refused.lock() = false;
    *cap_tokens.lock() = false;
    send_turn(&mut window, "again");
    session_thread(&window, first).read_with(&window.cx, |thread, _| {
        assert!(!thread.last_turn_failed(), "the turn went through");
    });
    assert_eq!(
        thread_marked(&window, first),
        false,
        "a good turn unmarked the model"
    );

    // The model can be chosen again, by click.
    open_model_picker(&mut window);
    click_model(&mut window, WORKING_MODEL);
    let sets = model_sets(&launcher, REJECTED_MODEL);
    open_model_picker(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        sets + 1,
        "the model can be chosen again after a good turn"
    );

    // Refuse it once more, so the restart below has a mark to forget.
    *fail_refused.lock() = true;
    send_turn(&mut window, "go on");
    assert!(thread_marked(&window, first), "marked again");

    // Restarting forgets the marks: nothing was written to disk. The test
    // app lives on, so drop the registry the way process death would, before
    // anything is reopened — a mark written to disk and reloaded on reopen
    // would still show here.
    let launcher2 = agent(Harness::Omp, |_, _| false);
    window.cx.update(|_window, cx| {
        cx.remove_global::<crate::thread::omp::unavailable::RejectedModels>();
    });
    let mut window = restart(window, launcher2.clone());
    window.click(&row(first));
    window.cx.run_until_parked();
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(WORKING_MODEL),
        "the session resumed with its stored model; the mark is gone"
    );
    assert_eq!(
        thread_marked(&window, first),
        false,
        "no mark was reloaded when the window reopened"
    );
    open_model_picker(&mut window);
    assert_eq!(
        shown_not_available(&mut window, REJECTED_MODEL).map(|(sentence, _)| sentence),
        None,
        "the reopened picker's row for the model says it is not available no longer"
    );
    let sets = model_sets(&launcher2, REJECTED_MODEL);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        model_sets(&launcher2, REJECTED_MODEL),
        sets + 1,
        "after a restart the model can be chosen again"
    );
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );
}

#[gpui::test]
async fn the_start_page_never_remembers_a_model_the_provider_rejected(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |message, agent| {
        if method(message) == Some("session/prompt")
            && message["params"]["prompt"][0]["text"] == "go on"
        {
            agent.fail(&message["id"], REFUSAL);
            return true;
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.cx.run_until_parked();

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        omp_session_model(&window, first).as_deref(),
        Some(REJECTED_MODEL)
    );
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(REJECTED_MODEL),
        "picking it in the session remembers it as the start model"
    );

    send_turn(&mut window, "go on");
    assert!(thread_marked(&window, first), "the provider refused it");

    window.press("cmd-n");
    window.cx.run_until_parked();
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this.selected_harness),
        Harness::Omp,
        "the start page shows omp"
    );
    assert!(
        window.cx.update(|_, cx| cx
            .try_global::<crate::thread::omp::unavailable::RejectedModels>()
            .is_some_and(|rejected| rejected.is_rejected(REJECTED_MODEL))),
        "the refusal is marked in this app"
    );
    assert_eq!(
        window.view.read_with(&window.cx, |this, cx| {
            let harness = Harness::Omp;
            (
                this.start_model(harness, None, cx).cloned(),
                this.remembered_models.get(&harness).cloned(),
                this.model_catalogs.contains_key(&harness),
            )
        }),
        (None, Some(REJECTED_MODEL.into()), true),
        "the refused model is remembered, and it is not the start model"
    );
    assert_eq!(
        start_label(&window),
        "Fake Large",
        "the start page does not start with the refused model"
    );

    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(
        listed_models_in_order(&mut window),
        [WORKING_MODEL, REJECTED_MODEL],
        "the refused model is listed last on the start page too"
    );
    assert_eq!(
        shown_not_available(&mut window, REJECTED_MODEL).map(|(sentence, _)| sentence),
        Some(NOT_AVAILABLE.to_string()),
        "its row says it is not available, with the provider's reason"
    );
    // Remember a working model first, so that clicking the refused row has
    // something to change: if choosing it worked, the remembered model
    // would become the refused one.
    click_model(&mut window, WORKING_MODEL);
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(WORKING_MODEL),
        "the working model can be chosen on the start page"
    );

    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    // The first row the keyboard starts on can be chosen: confirming at once
    // keeps the working model.
    confirm_picker_choice(&mut window);
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(WORKING_MODEL),
        "confirming the row the picker starts on chooses the working model"
    );

    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    click_model(&mut window, REJECTED_MODEL);
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(WORKING_MODEL),
        "choosing the refused model on the start page changes nothing"
    );
    assert_eq!(
        start_label(&window),
        "Fake Large",
        "the start page still starts with a working model"
    );

    // Searching puts the refused model behind the working one even when it
    // is the better match, and confirming the search still chooses working.
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    search_models(&mut window, "fake");
    assert_eq!(
        listed_models_in_order(&mut window),
        [WORKING_MODEL, REJECTED_MODEL],
        "in a search the refused model stands behind the working one"
    );
    confirm_picker_choice(&mut window);
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(WORKING_MODEL),
        "confirming the search chooses the working model"
    );

    // A search that only finds the refused model confirms nothing, and
    // Escape still closes the picker.
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    search_models(&mut window, "fake-small");
    assert_eq!(
        listed_models_in_order(&mut window),
        [REJECTED_MODEL],
        "the search leaves only the refused model's row"
    );
    confirm_picker_choice(&mut window);
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this
                .remembered_models
                .get(&Harness::Omp)
                .cloned())
            .as_deref(),
        Some(WORKING_MODEL),
        "confirming a search of only the refused model chooses nothing"
    );
    window.press("escape");
    window.cx.run_until_parked();
    assert!(
        window
            .bounds(&format!("model-choice-{REJECTED_MODEL}"))
            .is_none(),
        "Escape closes the picker"
    );

    // Starting a session from here never starts it on the refused model,
    // even though that model is still the one remembered from before.
    let rejected_sets = model_sets(&launcher, REJECTED_MODEL);
    window.type_text_in_prompt("fix the build");
    window.press("enter");
    window.cx.run_until_parked();
    let second = window.active().expect("the new session is active");
    assert_eq!(
        model_sets(&launcher, REJECTED_MODEL),
        rejected_sets,
        "the new session is never asked for the refused model"
    );
    assert_eq!(
        omp_session_model(&window, second).as_deref(),
        Some(WORKING_MODEL),
        "the new session starts on the working model"
    );
}

fn thread_marked(window: &TestWindow, id: ThreadId) -> bool {
    session_thread(window, id).read_with(&window.cx, |_, cx| {
        cx.try_global::<crate::thread::omp::unavailable::RejectedModels>()
            .is_some_and(|rejected| rejected.is_rejected(REJECTED_MODEL))
    })
}
