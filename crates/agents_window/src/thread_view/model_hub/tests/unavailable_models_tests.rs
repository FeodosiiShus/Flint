use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::thread::omp::unavailable as omp_unavailable;

const FLASH: &str = "opencode-go/deepseek-v4-flash";
const FLASH_ERROR: &str = "Model deepseek-v4-flash isn't included in OpenCode Go";

fn options_with_flash_first(model: &str) -> Value {
    let mut options = config_options(model);
    if let Some(choices) = options
        .as_array_mut()
        .and_then(|items| items.first_mut())
        .and_then(|item| item.get_mut("options"))
        .and_then(Value::as_array_mut)
    {
        choices.insert(0, json!({"value": FLASH, "name": "DeepSeek V4 Flash"}));
    }
    options
}

/// The fake prompt fails with `error` while `failing` is set, and answers
/// otherwise. The session starts on Sonnet; FLASH is offered first.
fn refusing_agent(failing: Arc<AtomicBool>, error: &'static str) -> Arc<FakeLauncher> {
    let model = Mutex::new(SONNET.to_string());
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": options_with_flash_first(SONNET)}),
                );
            }
            Some("session/set_config_option") => {
                let mut model = model.lock();
                if message["params"]["configId"] == json!("model")
                    && let Some(value) = message["params"]["value"].as_str()
                {
                    *model = value.to_string();
                }
                agent.respond(
                    id,
                    json!({"configOptions": options_with_flash_first(&model)}),
                );
            }
            Some("session/prompt") => {
                if failing.load(Ordering::SeqCst) {
                    agent.fail(id, error);
                } else {
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
            }
            _ => {}
        }
    }))
}

/// FLASH first in the catalog, so only the refused ordering can move it last.
fn listing_with_flash_first() -> Value {
    let mut listing = listing();
    if let Some(models) = listing.get_mut("models").and_then(Value::as_array_mut) {
        models.insert(
            0,
            json!({"selector": FLASH, "name": "DeepSeek V4 Flash", "kind": "chat",
            "contextWindow": 1_000_000, "maxTokens": 128_000, "reasoning": true,
            "input": ["text"], "cost": {"input": 0.1, "output": 0.2}, "thinking": ["low"]}),
        );
    }
    listing
}

fn choose_flash_and_prompt(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    run_command("/model", cx);
    cx.simulate_input("deepseek");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        !is_open(view, cx),
        "choosing an offered model closes the card"
    );
    cx.simulate_input("hello");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
async fn a_model_the_provider_refused_moves_last_and_cannot_be_chosen(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let failing = Arc::new(AtomicBool::new(true));
    let launcher = refusing_agent(failing.clone(), FLASH_ERROR);
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);

    choose_flash_and_prompt(&view, cx);
    assert!(
        view.read_with(cx, |view, cx| view.thread.read(cx).last_turn_failed()),
        "the refused turn failed"
    );
    let reason = cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app));
    assert!(
        reason
            .as_deref()
            .is_some_and(|text| text.contains("deepseek-v4-flash")),
        "{reason:?}"
    );

    // A successful turn with the model clears the mark, in this session
    // which is still on it.
    failing.store(false, Ordering::SeqCst);
    cx.simulate_input("hello again");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app)),
        None,
        "a successful turn offers the model again"
    );

    // Refuse it once more, so the next session sees it marked.
    failing.store(true, Ordering::SeqCst);
    cx.simulate_input("hello once more");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app))
            .is_some(),
        "the second refusal marks it again"
    );

    // Another session, still on Sonnet: FLASH is first in its catalog, is
    // not its model, and only the refused ordering puts it last.
    let launcher2 = refusing_agent(Arc::new(AtomicBool::new(false)), FLASH_ERROR);
    let cli2 = HubCli::new(Some(listing_with_flash_first()));
    let (view2, cx) = open(Harness::Omp, &launcher2, &cli2, &app_state, cx);
    run_command("/model", cx);
    assert_eq!(listed(&view2, cx).last().map(String::as_str), Some(FLASH));
    assert!(is_drawn("model-hub-unavailable", cx), "the reason is shown");
    let saved_before = cli2.saved_roles().len();
    cx.simulate_input("deepseek");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        is_open(&view2, cx),
        "choosing a refused model must not close the picker"
    );
    assert_eq!(cli2.saved_roles().len(), saved_before, "nothing was saved");
    click("model-hub-model-opencode-go/deepseek-v4-flash", cx);
    assert!(is_open(&view2, cx), "clicking a refused model does nothing");
    assert_eq!(
        cli2.saved_roles().len(),
        saved_before,
        "nothing was saved by the click"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
}

#[gpui::test]
async fn another_error_does_not_mark_the_model(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let failing = Arc::new(AtomicBool::new(true));
    let launcher = refusing_agent(failing, "connection reset by peer");
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);

    choose_flash_and_prompt(&view, cx);
    assert!(
        view.read_with(cx, |view, cx| view.thread.read(cx).last_turn_failed()),
        "the turn failed with the other error"
    );
    let reason = cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app));
    assert_eq!(reason, None, "a lost connection marks nothing");

    // And the model stays choosable in the picker.
    run_command("/model", cx);
    cx.simulate_input("deepseek");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!is_open(&view, cx), "an unmarked model can still be chosen");
}

#[gpui::test]
async fn the_plain_model_dropdown_shows_a_refused_model_last_and_blocks_it(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    // Learn the refusal in a first session.
    let failing = Arc::new(AtomicBool::new(true));
    let launcher = refusing_agent(failing, FLASH_ERROR);
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    choose_flash_and_prompt(&view, cx);
    let reason = cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app));
    assert!(reason.is_some(), "the refusal was learned: {reason:?}");

    // A second session still on Sonnet, with FLASH first among its models:
    // only the refused ordering puts it last in its composer dropdown.
    let launcher2 = refusing_agent(Arc::new(AtomicBool::new(false)), FLASH_ERROR);
    let cli2 = HubCli::new(Some(listing_with_flash_first()));
    let (view2, cx) = open(Harness::Omp, &launcher2, &cli2, &app_state, cx);
    click("thread-model-picker", cx);
    for _ in 0..4 {
        draw(cx);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    draw(cx);
    // Before any search, FLASH (first in this session's choices) stands
    // after the working models in the dropdown's own entries.
    let values: Vec<String> = view2.read_with(cx, |view, cx| {
        let deployed = view
            .composer_area
            .read(cx)
            .model_menu
            .deployed_menu()
            .expect("the dropdown is open");
        let choices = view
            .thread
            .read(cx)
            .option(crate::thread::OptionCategory::Model)
            .map(|option| {
                option
                    .choices
                    .iter()
                    .map(|choice| choice.value.to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        deployed.read_with(cx, |picker, _| {
            picker
                .delegate
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    crate::thread_view::model_picker::ModelEntry::Choice { index, .. } => {
                        choices.get(*index).cloned()
                    }
                    crate::thread_view::model_picker::ModelEntry::Header(_) => None,
                })
                .collect()
        })
    });
    assert_eq!(
        values.last().map(String::as_str),
        Some(FLASH),
        "the refused model is last in the dropdown: {values:?}"
    );
    assert_ne!(
        values.first().map(String::as_str),
        Some(FLASH),
        "the refused model is not first in the dropdown: {values:?}"
    );
    // Search finds the refused model; the row shows why and Enter and a
    // click both do nothing.
    cx.simulate_input("deepseek");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("model-choice-unavailable").is_some(),
        "the reason is shown in the dropdown"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view2.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .option(crate::thread::OptionCategory::Model)
                .map(|o| o.current.as_ref()),
            Some(SONNET),
            "Enter on a refused model changed nothing"
        );
    });
    draw(cx);
    let row = cx
        .debug_bounds("model-choice-opencode-go/deepseek-v4-flash")
        .expect("the refused row is drawn");
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    view2.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .option(crate::thread::OptionCategory::Model)
                .map(|o| o.current.as_ref()),
            Some(SONNET),
            "clicking a refused model changed nothing"
        );
    });
}

#[gpui::test]
async fn a_refusal_learned_while_the_dropdown_searches_reranks_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    // No refusal is known yet: FLASH is first and stays first after a search.
    let launcher = refusing_agent(Arc::new(AtomicBool::new(false)), FLASH_ERROR);
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    click("thread-model-picker", cx);
    for _ in 0..4 {
        draw(cx);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    cx.simulate_input("deep");
    cx.run_until_parked();
    let values = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let deployed = view
                .composer_area
                .read(cx)
                .model_menu
                .deployed_menu()
                .expect("the dropdown is open");
            let choices = view
                .thread
                .read(cx)
                .option(crate::thread::OptionCategory::Model)
                .map(|option| {
                    option
                        .choices
                        .iter()
                        .map(|choice| choice.value.to_string())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            deployed.read_with(cx, |picker, _| {
                picker
                    .delegate
                    .entries
                    .iter()
                    .filter_map(|entry| match entry {
                        crate::thread_view::model_picker::ModelEntry::Choice { index, .. } => {
                            choices.get(*index).cloned()
                        }
                        crate::thread_view::model_picker::ModelEntry::Header(_) => None,
                    })
                    .collect::<Vec<String>>()
            })
        })
    };
    let before = values(cx);
    assert_eq!(
        before.first().map(String::as_str),
        Some(FLASH),
        "before: {before:?}"
    );

    // Another session refuses FLASH while this dropdown stays open on its
    // search; the open list must re-rank without retyping.
    let failing = Arc::new(AtomicBool::new(true));
    let launcher2 = refusing_agent(failing.clone(), FLASH_ERROR);
    let cli2 = HubCli::new(Some(listing_with_flash_first()));
    let (view2, cx) = open(Harness::Omp, &launcher2, &cli2, &app_state, cx);
    choose_flash_and_prompt(&view2, cx);
    assert!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app))
            .is_some(),
        "the refusal was learned while searching"
    );
    let after = values(cx);
    assert_eq!(
        after.last().map(String::as_str),
        Some(FLASH),
        "after: {after:?}"
    );
    assert_ne!(
        after.first().map(String::as_str).unwrap_or(""),
        FLASH,
        "after: {after:?}"
    );

    // The other session now succeeds with FLASH while this search stays
    // open; clearing the last refusal must restore the search's order.
    failing.store(false, Ordering::SeqCst);
    cx.simulate_input("hello again");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app)),
        None,
        "a successful turn cleared the refusal"
    );
    let cleared = values(cx);
    assert_eq!(
        cleared.first().map(String::as_str),
        Some(FLASH),
        "after clearing: {cleared:?}"
    );
}

#[gpui::test]
async fn a_model_switched_while_the_prompt_is_built_is_the_one_marked(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let failing = Arc::new(AtomicBool::new(true));
    let launcher = refusing_agent(failing.clone(), FLASH_ERROR);
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);

    // The prompt is built and then sent; the switch below lands between
    // starting the turn and `session/prompt` going out.
    cx.simulate_input("hello");
    let mid_window = cx.windows()[0];
    // Dispatch Enter without running tasks: the turn spawns, but the
    // prompt is still being built when the model switches below.
    cx.dispatch_keystroke(
        mid_window,
        gpui::Keystroke::parse("enter").expect("enter parses"),
    );
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_option("model", FLASH.into(), cx);
        })
    });
    cx.run_until_parked();

    assert!(
        view.read_with(cx, |view, cx| view.thread.read(cx).last_turn_failed()),
        "the refused turn failed"
    );
    assert_eq!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app))
            .as_deref()
            .map(|reason| reason.contains("deepseek-v4-flash")),
        Some(true),
        "the model actually sent is marked, not the one at send time"
    );
    assert_eq!(
        cx.update(|_, app| omp_unavailable::refused_reason(SONNET, app)),
        None,
        "the model at send time is not marked"
    );

    // And a successful turn with a model switched in mid-build clears it:
    // start this one on Sonnet, then switch to FLASH before the prompt
    // goes out.
    failing.store(false, Ordering::SeqCst);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_option("model", SONNET.into(), cx);
        })
    });
    cx.run_until_parked();
    cx.simulate_input("hello again");
    cx.dispatch_keystroke(
        mid_window,
        gpui::Keystroke::parse("enter").expect("enter parses"),
    );
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_option("model", FLASH.into(), cx);
        })
    });
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, cx| view.thread.read(cx).last_turn_failed()));
    assert_eq!(
        cx.update(|_, app| omp_unavailable::refused_reason(FLASH, app)),
        None,
        "a successful turn clears the model that was sent"
    );
}

#[gpui::test]
async fn an_enter_pressed_while_the_hub_searches_takes_the_found_model(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing_with_flash_first()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);

    // The search runs on the background executor; parking is allowed so
    // Enter lands before it completes and waits in `confirm_when_found`.
    cx.executor().allow_parking();
    let hub_window = cx.windows()[0];
    cx.dispatch_keystroke(
        hub_window,
        gpui::Keystroke {
            modifiers: gpui::Modifiers::none(),
            key: "o".into(),
            key_char: Some("o".into()),
        },
    );
    cx.dispatch_keystroke(
        hub_window,
        gpui::Keystroke {
            modifiers: gpui::Modifiers::none(),
            key: "p".into(),
            key_char: Some("p".into()),
        },
    );
    cx.dispatch_keystroke(
        hub_window,
        gpui::Keystroke {
            modifiers: gpui::Modifiers::none(),
            key: "u".into(),
            key_char: Some("u".into()),
        },
    );
    cx.dispatch_keystroke(
        hub_window,
        gpui::Keystroke {
            modifiers: gpui::Modifiers::none(),
            key: "s".into(),
            key_char: Some("s".into()),
        },
    );
    let is_searching = read_hub(&view, cx, |hub, _| hub.is_searching);
    assert!(is_searching, "the search is still running");
    cx.dispatch_keystroke(
        hub_window,
        gpui::Keystroke::parse("enter").expect("enter parses"),
    );
    assert!(
        read_hub(&view, cx, |hub, _| hub.confirm_when_found),
        "Enter while searching waits for the found model"
    );

    // Another session's refusal rebuilds the hub list and starts a fresh
    // search; the pending Enter must survive that rebuild.
    cx.update(|_, app| omp_unavailable::refuse(FLASH.into(), FLASH_ERROR.into(), app));
    assert!(
        read_hub(&view, cx, |hub, _| hub.confirm_when_found),
        "the pending Enter survives a refusal rebuild"
    );
    cx.executor().forbid_parking();
    cx.run_until_parked();

    assert!(
        !is_open(&view, cx),
        "the pending Enter took the found model"
    );
    assert_eq!(switched_models(&launcher), [json!(OPUS)]);
}
