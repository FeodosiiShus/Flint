use std::{path::PathBuf, sync::Arc};

use db::kvp::KeyValueStore;
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use crate::{
    AgentsWindow,
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    tests::window::{init, open},
};

mod opening_slash_commands;

fn claude_mode(current: &str) -> Value {
    json!([{
        "id": "mode", "name": "Mode", "category": "mode", "type": "select",
        "currentValue": current,
        "options": [
            {"value": "default", "name": "Manual"},
            {"value": "acceptEdits", "name": "Accept edits"},
            {"value": "bypassPermissions", "name": "Bypass permissions"},
        ],
    }])
}

/// An agent in `acceptEdits` that leaves every change of its mode for the test to answer.
fn claude_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "s", "configOptions": claude_mode("acceptEdits")}),
                ),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ))
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    draw(cx);
}

/// What the window has kept under `key` before it was opened.
fn keep(key: &str, value: &str, cx: &mut TestAppContext) {
    let store = cx.update(|cx| KeyValueStore::global(cx));
    futures::executor::block_on(store.write_kvp(key.into(), value.into())).unwrap();
}

fn stored(key: &str, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    let store = cx.update(|_, cx| KeyValueStore::global(cx));
    futures::executor::block_on(store.write_kvp("agents_window_test_barrier".into(), "".into()))
        .unwrap();
    store.read_kvp(key).unwrap()
}

fn keep_modes(harness: Harness, current: &str, choices: &[(&str, &str)], cx: &mut TestAppContext) {
    let choices: Vec<Value> = choices
        .iter()
        .map(|(value, name)| {
            json!({"value": value, "name": name, "description": null, "group": null})
        })
        .collect();
    let option = json!({
        "id": "mode", "name": "Mode", "category": "Mode", "current": current,
        "choices": choices, "source": "ConfigOption",
    });
    keep(
        &format!("agents_window_modes_{}", harness.program()),
        &option.to_string(),
        cx,
    );
}

const CLAUDE_MODES: &[(&str, &str)] = &[
    ("default", "Manual"),
    ("acceptEdits", "Accept edits"),
    ("bypassPermissions", "Bypass permissions"),
];

async fn open_start_page(
    harness: Harness,
    launcher: Arc<FakeLauncher>,
    arguments: &[&str],
    app_state: Arc<workspace::AppState>,
    cx: &mut TestAppContext,
) -> (Entity<AgentsWindow>, VisualTestContext) {
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"main.rs": ""}))
        .await;
    let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
    cx.run_until_parked();
    let command = AgentCommand {
        program: PathBuf::from("/bin/agent"),
        arguments: arguments
            .iter()
            .map(|argument| argument.to_string())
            .collect(),
        environment: Vec::new(),
    };
    view.update(&mut cx, |this, cx| {
        this.installed = vec![(harness, Some(command))];
        this.harnesses_detected = true;
        this.select_harness(harness, cx);
    });
    draw(&mut cx);
    (view, cx)
}

fn send_prompt(cx: &mut VisualTestContext) {
    click("start-session-card", cx);
    cx.simulate_input("fix it");
    click("start-agent-session", cx);
}

/// The mode changes and prompts the agent of the session got, in order.
fn told(agent: &FakeAgentHandle) -> Vec<String> {
    agent
        .received
        .lock()
        .iter()
        .filter_map(|message| match method(message)? {
            "session/set_config_option" => Some(format!(
                "mode={}",
                message["params"]["value"].as_str().unwrap_or_default()
            )),
            "session/prompt" => Some("prompt".to_string()),
            _ => None,
        })
        .collect()
}

fn mode_request(agent: &FakeAgentHandle) -> Value {
    agent
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["id"].clone())
        .expect("the mode was asked for")
}

#[gpui::test]
async fn the_first_message_waits_for_the_mode_picked_on_the_start_page(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(Harness::ClaudeCode, "default", CLAUDE_MODES, cx);
    let launcher = claude_agent();
    let (view, mut cx) =
        open_start_page(Harness::ClaudeCode, launcher.clone(), &[], app_state, cx).await;

    click("start-page-mode-picker", &mut cx);
    click("MENU_ITEM-Manual", &mut cx);
    assert_eq!(
        stored("agents_window_last_mode_claude", &mut cx).as_deref(),
        Some("default")
    );
    send_prompt(&mut cx);
    let agent = launcher.agent();
    assert_eq!(told(&agent), ["mode=default"]);

    agent.respond(
        &mode_request(&agent),
        json!({"configOptions": claude_mode("default")}),
    );
    cx.run_until_parked();
    assert_eq!(told(&agent), ["mode=default", "prompt"]);
    view.read_with(&cx, |this, _| {
        assert_eq!(
            this.start_modes.chosen(Harness::ClaudeCode).as_deref(),
            Some("default")
        );
    });
}

#[gpui::test]
async fn the_first_message_is_not_sent_when_the_picked_mode_is_refused(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(Harness::ClaudeCode, "default", CLAUDE_MODES, cx);
    keep("agents_window_last_mode_claude", "default", cx);
    let launcher = claude_agent();
    let (view, mut cx) =
        open_start_page(Harness::ClaudeCode, launcher.clone(), &[], app_state, cx).await;

    send_prompt(&mut cx);
    let agent = launcher.agent();
    agent.fail(&mode_request(&agent), "not allowed");
    cx.run_until_parked();

    assert_eq!(told(&agent), ["mode=default"]);
    view.read_with(&cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        assert!(matches!(
            session.thread.read(cx).status,
            crate::thread::ThreadStatus::Failed(_)
        ));
    });
}

#[gpui::test]
async fn retry_after_a_refused_mode_still_holds_the_message_for_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(Harness::ClaudeCode, "default", CLAUDE_MODES, cx);
    keep("agents_window_last_mode_claude", "default", cx);
    let launcher = claude_agent();
    let (_view, mut cx) =
        open_start_page(Harness::ClaudeCode, launcher.clone(), &[], app_state, cx).await;

    send_prompt(&mut cx);
    let first = launcher.agent();
    first.fail(&mode_request(&first), "not allowed");
    cx.run_until_parked();
    click("retry-session", &mut cx);

    let agent = launcher.agent();
    assert_eq!(told(&agent), ["mode=default"]);
    agent.respond(
        &mode_request(&agent),
        json!({"configOptions": claude_mode("default")}),
    );
    cx.run_until_parked();
    assert_eq!(told(&agent), ["mode=default", "prompt"]);
}

#[gpui::test]
async fn a_remembered_mode_that_is_gone_gives_the_default_one(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(Harness::ClaudeCode, "default", CLAUDE_MODES, cx);
    keep("agents_window_last_mode_claude", "gone", cx);
    let launcher = claude_agent();
    let (_view, mut cx) =
        open_start_page(Harness::ClaudeCode, launcher.clone(), &[], app_state, cx).await;

    send_prompt(&mut cx);

    assert_eq!(told(&launcher.agent()), ["mode=bypassPermissions"]);
}

#[gpui::test]
async fn an_agent_that_never_ran_offers_only_its_default_mode(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = claude_agent();
    let (_view, mut cx) = open_start_page(Harness::Codex, launcher, &[], app_state, cx).await;

    click("start-page-mode-picker", &mut cx);

    assert!(cx.debug_bounds("MENU_ITEM-Full access").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Manual").is_none());
}

#[gpui::test]
async fn omp_starts_once_in_the_mode_picked_on_the_start_page(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(
        Harness::Omp,
        "default",
        &[("default", "Ask before commands"), ("yolo", "YOLO")],
        cx,
    );
    let launcher = claude_agent();
    let (_view, mut cx) = open_start_page(
        Harness::Omp,
        launcher.clone(),
        &["--approval-mode=yolo", "acp"],
        app_state,
        cx,
    )
    .await;

    click("start-page-mode-picker", &mut cx);
    click("MENU_ITEM-Ask before commands", &mut cx);
    send_prompt(&mut cx);

    let sessions: Vec<Vec<String>> = launcher
        .launched
        .lock()
        .iter()
        .map(|(command, _)| command.arguments.clone())
        .filter(|arguments| !arguments.iter().any(|argument| argument == "--session-dir"))
        .collect();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert!(
        sessions[0].contains(&"--approval-mode=write".to_string()),
        "{sessions:?}"
    );
}

fn autopilot(current: &str) -> Value {
    json!([{
        "id": "autopilot", "name": "Autopilot", "category": "other", "type": "select",
        "currentValue": current,
        "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}],
    }])
}

#[gpui::test]
async fn kiros_spawned_session_asks_as_the_one_that_spawned_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    keep_modes(
        Harness::KiroCli,
        "yolo",
        &[("on", "Ask"), ("yolo", "YOLO")],
        cx,
    );
    keep("agents_window_last_mode_kiro-cli", "on", cx);
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "s", "configOptions": autopilot("off")}),
                ),
                Some("session/set_config_option") => {
                    let value = message["params"]["value"].as_str().unwrap_or_default();
                    agent.respond(id, json!({"configOptions": autopilot(value)}))
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ));
    let (view, mut cx) = open_start_page(Harness::KiroCli, launcher, &[], app_state, cx).await;
    send_prompt(&mut cx);
    let source = view.read_with(&cx, |this, _| this.sessions[0].thread.clone());
    source.read_with(&cx, |thread, _| assert!(!thread.approves_all_tools()));

    source.update(&mut cx, |thread, cx| {
        thread.send("/spawn review the diff".into(), cx)
    });
    cx.run_until_parked();

    view.read_with(&cx, |this, cx| {
        assert_eq!(this.sessions.len(), 2);
        let spawned = this.sessions[0].thread.read(cx);
        assert!(!spawned.approves_all_tools());
        assert_eq!(
            spawned
                .access_option()
                .map(|option| option.current.as_ref()),
            Some("on")
        );
    });
}
