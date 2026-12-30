use super::view_tests::{answer, user};
use super::*;
use crate::thread::{
    OptionChoice, OptionSource, ThreadOption,
    sessions::{ChosenOption, PastSession},
};
use parking_lot::Mutex;

fn follow_end(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.follow_end(cx))
    });
}

#[gpui::test]
async fn the_last_turns_footer_space_is_there_while_the_agent_starts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(
        Harness::ClaudeCode,
        &agent(json!([]), json!([])),
        &app_state,
        cx,
    );
    let mut entries = Vec::new();
    for index in 0..8 {
        entries.push(user(&format!("prompt {index}")));
        entries.push(answer(&"Some text.\n\n".repeat(12), cx));
    }
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_changed_texts(&[("/code/app/a.rs", None, "line\n")], cx);
        });
    });
    let len = 16;
    follow_end(&view, cx);
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "thread-strip"),
        "the changed files keep the strip"
    );
    let footer = assert_bounds(cx, &format!("turn-footer-{len}"));
    assert_eq!(footer.size.height, px(22.));
    let extra_row = assert_bounds(cx, &format!("timeline-row-{len}"));
    let answer_row = assert_bounds(cx, &format!("timeline-row-{}", len - 1));

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Starting;
            cx.notify();
        });
    });
    follow_end(&view, cx);
    draw(cx);
    draw(cx);
    assert!(has_bounds(cx, "thread-strip"));
    assert_eq!(
        assert_bounds(cx, &format!("turn-footer-{len}")),
        footer,
        "the footer's space is there from the first frame"
    );
    assert_eq!(
        assert_bounds(cx, &format!("timeline-row-{len}"))
            .size
            .height,
        extra_row.size.height
    );
    assert_eq!(
        assert_bounds(cx, &format!("timeline-row-{}", len - 1)).top(),
        answer_row.top(),
        "nothing moves when the agent has started"
    );

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Working {
                since: cx.background_executor().now(),
            };
            cx.notify();
        });
    });
    follow_end(&view, cx);
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, &format!("turn-footer-{len}")),
        "no reserved space while a turn runs"
    );

    push_entries(&view, cx, vec![user("next prompt")]);
    draw(cx);
    assert!(
        !has_bounds(cx, &format!("turn-footer-{}", len + 1)),
        "a running turn has no footer of its own yet"
    );
}

fn stored_model(current: &str, choices: &[(&str, &str)]) -> ThreadOption {
    ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: current.into(),
        choices: choices
            .iter()
            .map(|(value, name)| OptionChoice {
                value: (*value).into(),
                name: (*name).into(),
                description: None,
                group: None,
            })
            .collect(),
        source: OptionSource::ConfigOption,
    }
}

fn open_restored<'a>(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    stored_choices: Vec<ChosenOption>,
    stored_model: ThreadOption,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = launcher.clone();
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::restore(
                StartOptions {
                    harness,
                    command: AgentCommand {
                        program: PathBuf::from("agent"),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".into(),
                },
                PastSession {
                    id: "old-session".into(),
                    cwd: PathBuf::from("/code/app"),
                    title: Some("fix the build".into()),
                    updated_at: None,
                },
                launcher,
                None,
                cx,
            )
        });
        thread.update(cx, |thread, cx| {
            thread.restore_options(stored_choices);
            thread.show_model_until_loaded(stored_model);
            cx.notify();
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ChatWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

struct RestoredMode {
    defaults: Value,
    settled: Value,
    stored_mode: &'static str,
    stored_model: ThreadOption,
    effort_selector: &'static str,
    effort_at_end: bool,
    gone_at_end: &'static [&'static str],
}

async fn restored_mode_steps(cx: &mut TestAppContext, harness: Harness, expected: RestoredMode) {
    let RestoredMode {
        defaults,
        settled,
        stored_mode,
        stored_model,
        effort_selector,
        effort_at_end,
        gone_at_end,
    } = expected;
    let held_load = Arc::new(Mutex::new(None::<Value>));
    let held_set = Arc::new(Mutex::new(None::<Value>));
    let launcher = {
        let held_load = held_load.clone();
        let held_set = held_set.clone();
        let defaults = defaults.clone();
        Arc::new(FakeLauncher::new(move |message, agent| {
            match method(message) {
                Some("initialize") => agent.respond(
                    &message["id"],
                    json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
                ),
                Some("session/load") => *held_load.lock() = Some(message["id"].clone()),
                Some("session/set_config_option") => {
                    if message["params"]["configId"] == "mode" {
                        *held_set.lock() = Some(message["id"].clone());
                    } else {
                        agent.respond(&message["id"], json!({"configOptions": defaults}));
                    }
                }
                Some("session/prompt") => {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
                }
                _ => {}
            }
        }))
    };
    let app_state = init(cx);
    let stored_choices = vec![
        ChosenOption {
            option: "model".into(),
            value: stored_model.current.clone(),
        },
        ChosenOption {
            option: "mode".into(),
            value: stored_mode.into(),
        },
    ];
    let (view, cx) = open_restored(
        harness,
        &launcher,
        &app_state,
        stored_choices,
        stored_model,
        cx,
    );
    draw(cx);
    assert!(
        has_bounds(cx, "stored-model"),
        "the stored model shows at once"
    );
    assert!(
        !has_bounds(cx, "thread-option-mode"),
        "no mode until it is known"
    );
    assert!(!has_bounds(cx, "thread-model-picker"));

    let load = held_load
        .lock()
        .clone()
        .expect("the session is being loaded");
    launcher
        .agent()
        .respond(&load, json!({"configOptions": defaults}));
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "stored-model"),
        "the stored model stays while the session's own options are set"
    );
    assert!(
        !has_bounds(cx, "thread-option-mode"),
        "the mode the agent starts with is never shown"
    );
    assert!(!has_bounds(cx, effort_selector));
    assert!(!has_bounds(cx, "thread-model-picker"));

    let set = held_set
        .lock()
        .clone()
        .expect("the session's own mode is being set");
    launcher
        .agent()
        .respond(&set, json!({"configOptions": settled}));
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "thread-option-mode"),
        "the session's own mode shows"
    );
    assert_eq!(
        has_bounds(cx, effort_selector),
        effort_at_end,
        "the controls arrive in one set"
    );
    for selector in gone_at_end {
        assert!(!has_bounds(cx, selector), "{selector} is gone");
    }
    assert!(!has_bounds(cx, "stored-model"));
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .access_option()
                .map(|option| option.current.to_string()),
            Some(stored_mode.to_string())
        );
    });
}

#[gpui::test]
async fn a_restored_claude_session_never_shows_the_agents_default_mode(cx: &mut TestAppContext) {
    let defaults = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "haiku", "options": [
                {"value": "haiku", "name": "Haiku 4.5"}, {"value": "opus", "name": "Opus"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "auto", "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "bypassPermissions", "name": "Bypass permissions"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "medium", "options": [
                {"value": "medium", "name": "Medium"}, {"value": "high", "name": "High"}]},
        {"id": "ultracode", "name": "Ultracode", "category": "model_config", "type": "select",
            "currentValue": "off", "options": [
                {"value": "off", "name": "Off"}, {"value": "on", "name": "On"}]},
    ]);
    let settled = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "haiku", "options": [
                {"value": "haiku", "name": "Haiku 4.5"}, {"value": "opus", "name": "Opus"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "bypassPermissions", "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "bypassPermissions", "name": "Bypass permissions"}]},
    ]);
    restored_mode_steps(
        cx,
        Harness::ClaudeCode,
        RestoredMode {
            defaults,
            settled,
            stored_mode: "bypassPermissions",
            stored_model: stored_model("haiku", &[("haiku", "Haiku 4.5"), ("opus", "Opus")]),
            effort_selector: "thread-option-effort",
            effort_at_end: false,
            gone_at_end: &["thread-option-ultracode"],
        },
    )
    .await;
}

#[gpui::test]
async fn a_restored_codex_session_never_shows_the_agents_default_mode(cx: &mut TestAppContext) {
    let defaults = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "gpt-6.3-astra", "options": [
                {"value": "gpt-6.3-astra", "name": "GPT"},
                {"value": "gpt-6.2-sol", "name": "GPT Sol"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "agent", "options": [
                {"value": "read-only", "name": "Read only"},
                {"value": "workspace-write", "name": "Workspace access"},
                {"value": "agent", "name": "Auto review"},
                {"value": "agent-full-access", "name": "Full access"}]},
        {"id": "reasoning_effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": [
                {"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}]},
    ]);
    let settled = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "gpt-6.3-astra", "options": [
                {"value": "gpt-6.3-astra", "name": "GPT"},
                {"value": "gpt-6.2-sol", "name": "GPT Sol"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "agent-full-access", "options": [
                {"value": "read-only", "name": "Read only"},
                {"value": "workspace-write", "name": "Workspace access"},
                {"value": "agent", "name": "Auto review"},
                {"value": "agent-full-access", "name": "Full access"}]},
        {"id": "reasoning_effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": [
                {"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}]},
    ]);
    restored_mode_steps(
        cx,
        Harness::Codex,
        RestoredMode {
            defaults,
            settled,
            stored_mode: "agent-full-access",
            stored_model: stored_model(
                "gpt-6.3-astra",
                &[("gpt-6.3-astra", "GPT"), ("gpt-6.2-sol", "GPT Sol")],
            ),
            effort_selector: "thread-option-reasoning_effort",
            effort_at_end: true,
            gone_at_end: &[],
        },
    )
    .await;
}

#[gpui::test]
async fn a_waking_session_keeps_showing_its_known_controls(cx: &mut TestAppContext) {
    let base = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "opus", "options": [
                {"value": "opus", "name": "Opus"}, {"value": "haiku", "name": "Haiku 4.5"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "auto", "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "bypassPermissions", "name": "Bypass permissions"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": [
                {"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
    ]);
    let held_model = Arc::new(Mutex::new(None::<Value>));
    let hold_model = Arc::new(Mutex::new(false));
    let state = Arc::new(Mutex::new(base.clone()));
    let launcher = {
        let held_model = held_model.clone();
        let hold_model = hold_model.clone();
        let state = state.clone();
        let base = base.clone();
        Arc::new(FakeLauncher::new(move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
                ),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1", "configOptions": base}))
                }
                Some("session/load") => {
                    *state.lock() = base.clone();
                    agent.respond(id, json!({"configOptions": base}));
                }
                Some("session/set_config_option")
                    if *hold_model.lock() && message["params"]["configId"] == "model" =>
                {
                    *held_model.lock() = Some(id.clone());
                }
                Some("session/set_config_option") => {
                    let mut options = state.lock();
                    if let Some(option) = options.as_array_mut().and_then(|options| {
                        options
                            .iter_mut()
                            .find(|option| option["id"] == message["params"]["configId"])
                    }) {
                        option["currentValue"] = message["params"]["value"].clone();
                    }
                    agent.respond(id, json!({"configOptions": options.clone()}));
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        }))
    };
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"main.rs": ""}))
        .await;
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_option("model", "haiku".into(), cx);
            thread.set_option("mode", "bypassPermissions".into(), cx);
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(has_bounds(cx, "thread-option-mode"));

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, _cx| {
            thread.hibernate();
        });
    });
    view.read_with(cx, |view, cx| {
        assert!(
            view.thread.read(cx).is_hibernated(),
            "the session hibernates"
        );
    });
    *hold_model.lock() = true;
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.wake(cx);
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "thread-option-mode"),
        "the known controls stay while the session wakes"
    );
    assert!(has_bounds(cx, "thread-model-picker"));
    assert!(!has_bounds(cx, "stored-model"));
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let shown = thread.shown_options();
        assert_eq!(
            shown
                .iter()
                .find(|option| option.category == OptionCategory::Mode)
                .map(|option| option.current.to_string()),
            Some("bypassPermissions".to_string()),
            "the session's own mode shows while it wakes"
        );
        assert_eq!(
            shown
                .iter()
                .find(|option| option.category == OptionCategory::Model)
                .map(|option| option.current.to_string()),
            Some("haiku".to_string())
        );
    });

    let held = held_model.lock().clone().expect("the model is being set");
    *hold_model.lock() = false;
    let response = {
        let mut options = state.lock();
        if let Some(option) = options
            .as_array_mut()
            .and_then(|options| options.iter_mut().find(|option| option["id"] == "model"))
        {
            option["currentValue"] = json!("haiku");
        }
        json!({"configOptions": options.clone()})
    };
    launcher.agent().respond(&held, response);
    cx.run_until_parked();
    draw(cx);
    assert!(has_bounds(cx, "thread-option-mode"));
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .option(OptionCategory::Model)
                .map(|model| model.current.to_string()),
            Some("haiku".to_string()),
            "the model chosen before hibernation is kept"
        );
    });
}
