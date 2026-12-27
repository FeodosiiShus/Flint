//! Sessions beyond the life of their agents: restarts, the history, names and deletion, driven
//! with clicks and keys.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 5806 lines")
)]

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{Context, Focusable as _, Modifiers, TestAppContext, VisualTestContext, px, size};
use parking_lot::Mutex;
use serde_json::{Value, json};
use workspace::AppState;

use crate::{
    ACTIVE_AGENT_IDLE_TIMEOUT, AGENT_IDLE_TIMEOUT, AgentsServices, AgentsWindow, NewAgentSession,
    STATE_SAVE_DELAY, STEP_LOAD_DELAY,
    acp::{
        AgentCommand, AgentLauncher as _,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    sidebar::{
        SessionSummary,
        tests::{TestWindow, end_turn, silent_agent},
    },
    tests::{
        shell::install_every_harness,
        window::{add_session, echo_agent, init},
    },
    thread::{
        self, AgentThread, OptionCategory, SessionChange, ThreadEntry, ThreadEvent, ThreadStatus,
        message_queue::UserMessage,
    },
    thread_store::{self, ThreadId, ThreadMetadata},
};

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

/// What the harness answered to `initialize` and `session/new` when it was recorded.
fn recorded(harness: Harness) -> (Value, Value) {
    let session = |text| {
        let fixture = json(text);
        (
            fixture["initialize"].clone(),
            fixture["session/new"].clone(),
        )
    };
    match harness {
        Harness::ClaudeCode => session(include_str!("thread/fixtures/claude_session.json")),
        Harness::Codex => session(include_str!("thread/fixtures/codex_session.json")),
        Harness::KiroCli => (
            json(thread::kiro::fixtures::INITIALIZE),
            json(thread::kiro::fixtures::SESSION_NEW),
        ),
        Harness::Omp => (
            json(thread::omp::fixtures::INITIALIZE),
            json(thread::omp::fixtures::SESSION_NEW),
        ),
    }
}

pub(crate) fn say(agent: &FakeAgentHandle, session_id: &str, kind: &str, text: &str) {
    agent.update(
        session_id,
        json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}),
    );
}

/// An agent of `harness` that answers prompts and replays a conversation it is asked to load.
/// `overrides` answers a message in its place, and says so by returning true.
pub(crate) fn agent(
    harness: Harness,
    overrides: impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    let (initialize, new_session) = recorded(harness);
    let sessions = Mutex::new(0);
    let options = Mutex::new(new_session["configOptions"].clone());
    Arc::new(FakeLauncher::new(move |message, agent| {
        if overrides(message, agent) {
            return;
        }
        let id = &message["id"];
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        match method(message) {
            Some("initialize") => agent.respond(id, initialize.clone()),
            Some("session/new") => {
                let mut answer = new_session.clone();
                let mut sessions = sessions.lock();
                *sessions += 1;
                if *sessions > 1 {
                    answer["sessionId"] = json!(format!("another-{sessions}"));
                }
                agent.respond(id, answer);
            }
            Some("session/load") => {
                say(agent, session_id, "user_message_chunk", "fix the build");
                say(agent, session_id, "agent_message_chunk", "It builds again.");
                let mut answer = new_session.clone();
                if let Some(answer) = answer.as_object_mut() {
                    answer.remove("sessionId");
                }
                agent.respond(id, answer);
            }
            Some("session/prompt") => {
                say(agent, session_id, "agent_message_chunk", "It builds again.");
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            Some("session/set_config_option") => {
                let mut options = options.lock();
                if let Some(option) = options.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(id, json!({"configOptions": options.clone()}));
            }
            Some("session/delete" | "session/set_title" | "session/close" | "authenticate") => {
                agent.respond(id, json!({}))
            }
            _ => {}
        }
    }))
}

pub(crate) async fn app(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"main.rs": ""}))
        .await;
    app_state
}

pub(crate) fn open(
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let mut window = TestWindow::open_with(app_state, launcher, cx);
    install_every_harness(&mut window);
    window
}

/// Closes the window and opens one that knows only what was stored.
pub(crate) fn restart(window: TestWindow, launcher: Arc<FakeLauncher>) -> TestWindow {
    let TestWindow {
        app_state,
        view,
        mut cx,
        ..
    } = window;
    drop(view);
    cx.update(|window, _| window.remove_window());
    thread_store::tests::restart(&mut cx);
    open(app_state, launcher, &mut cx)
}

fn stored(window: &TestWindow, id: ThreadId) -> Option<ThreadMetadata> {
    window.view.read_with(&window.cx, |this, cx| {
        this.store.read(cx).entry(id).cloned()
    })
}

fn stored_count(window: &TestWindow) -> usize {
    window
        .view
        .read_with(&window.cx, |this, cx| this.store.read(cx).entries().count())
}

fn transcript(window: &TestWindow) -> Vec<String> {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session has an agent");
        said(&session.thread.read(cx).entries)
    })
}

fn said(entries: &[ThreadEntry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(format!("user: {text}")),
            ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
            _ => None,
        })
        .collect()
}

fn status(window: &TestWindow) -> Option<ThreadStatus> {
    window.view.read_with(&window.cx, |this, cx| {
        Some(this.active_session()?.thread.read(cx).status.clone())
    })
}

/// The parameters of every `method` the agents were sent, the oldest first.
pub(crate) fn requests(launcher: &FakeLauncher, name: &str) -> Vec<Value> {
    launcher
        .agents
        .lock()
        .iter()
        .flat_map(|agent| agent.received.lock().clone())
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
        .collect()
}

fn launch_count(launcher: &FakeLauncher) -> usize {
    launcher.launched.lock().len()
}

fn sidebar_summary(window: &TestWindow, id: ThreadId) -> Option<SessionSummary> {
    window
        .sidebar()
        .read_with(&window.cx, |sidebar, _| sidebar.summary(id).cloned())
}

fn session_status(window: &TestWindow, id: ThreadId) -> Option<ThreadStatus> {
    window.view.read_with(&window.cx, |this, cx| {
        Some(this.session(id)?.thread.read(cx).status.clone())
    })
}

fn session_thread(window: &TestWindow, id: ThreadId) -> gpui::Entity<thread::AgentThread> {
    window.view.read_with(&window.cx, |this, _| {
        this.session(id)
            .expect("the session has an agent")
            .thread
            .clone()
    })
}

fn session_mode(window: &TestWindow, id: ThreadId) -> Option<String> {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.session(id)?;
        Some(
            session
                .thread
                .read(cx)
                .option(OptionCategory::Mode)?
                .current
                .to_string(),
        )
    })
}

fn session_agent_id(window: &TestWindow, id: ThreadId) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        this.session(id)
            .and_then(|session| session.thread.read(cx).session_id().map(str::to_string))
            .expect("the session has an agent session")
    })
}

pub(crate) fn row(id: ThreadId) -> String {
    format!("agent-session-row-{id}")
}

fn history_row(id: ThreadId) -> String {
    format!("agents-history-row-{id}")
}

fn right_click(window: &mut TestWindow, selector: &str) {
    window.hover(selector);
    let position = window.expect_bounds(selector).center();
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, Modifiers::none());
    for _ in 0..4 {
        window.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        window.cx.run_until_parked();
    }
    window.draw();
}

fn double_click(window: &mut TestWindow, selector: &str) {
    window.hover(selector);
    let position = window.expect_bounds(selector).center();
    for click_count in [1, 2] {
        window.cx.simulate_event(gpui::MouseDownEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(gpui::MouseUpEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
        });
        window.draw();
    }
}

#[gpui::test]
async fn a_reopened_session_asks_for_approval_as_it_did(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::ClaudeCode, |_, _| false), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    let mode = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            this.active_session().and_then(|session| {
                let thread = session.thread.read(cx);
                Some(thread.option(OptionCategory::Mode)?.current.to_string())
            })
        })
    };
    window.view.update(&mut window.cx, |this, cx| {
        let thread = this.active_session().expect("the session").thread.clone();
        thread.update(cx, |thread, cx| {
            let mode = thread
                .option(OptionCategory::Mode)
                .expect("the modes")
                .id
                .clone();
            thread.set_option(&mode, "plan".into(), cx);
        });
    });
    window.cx.run_until_parked();
    assert_eq!(mode(&window).as_deref(), Some("plan"));

    let mut window = restart(window, agent(Harness::ClaudeCode, |_, _| false));
    window.click(&row(id));
    window.cx.run_until_parked();
    assert_eq!(
        mode(&window).as_deref(),
        Some("plan"),
        "opening a session changes nothing about its approvals"
    );
}

async fn a_session_survives_a_restart(harness: Harness, cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(harness, |_, _| false), cx);
    let id = add_session(&window.view, harness, "fix the build", &mut window.cx);
    let before = stored(&window, id).expect("the session is stored with its first message");
    let session_id = recorded(harness).1["sessionId"].clone();
    assert_eq!(json!(before.session_id.as_ref()), session_id);

    let launcher = agent(harness, |_, _| false);
    let mut window = restart(window, launcher.clone());
    assert_eq!(window.rows(), ["app", "  fix the build"]);
    assert_eq!(launch_count(&launcher), 0, "listing starts no agent");

    window.click(&row(id));
    assert_eq!(window.active(), Some(id));
    assert_eq!(
        launcher.launched.lock()[0].1,
        PathBuf::from("/code/app"),
        "the agent starts where the session ran"
    );
    let loads = requests(&launcher, "session/load");
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0]["sessionId"], session_id);
    assert_eq!(loads[0]["cwd"], "/code/app");
    assert_eq!(requests(&launcher, "session/new").len(), 0);
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    let after = stored(&window, id).expect("the session is still stored");
    assert_eq!(
        after.interacted_at, before.interacted_at,
        "opening is not writing"
    );

    window.type_text("and the tests");
    window.press("enter");
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], session_id);
    assert!(stored(&window, id).is_some_and(|stored| stored.interacted_at > before.interacted_at));
    assert_eq!(stored_count(&window), 1);
}

#[gpui::test]
async fn a_claude_code_session_survives_a_restart(cx: &mut TestAppContext) {
    a_session_survives_a_restart(Harness::ClaudeCode, cx).await;
}

#[gpui::test]
async fn a_codex_session_survives_a_restart(cx: &mut TestAppContext) {
    a_session_survives_a_restart(Harness::Codex, cx).await;
}

#[gpui::test]
async fn an_omp_session_survives_a_restart(cx: &mut TestAppContext) {
    a_session_survives_a_restart(Harness::Omp, cx).await;
}

#[gpui::test]
async fn a_kiro_session_survives_a_restart(cx: &mut TestAppContext) {
    a_session_survives_a_restart(Harness::KiroCli, cx).await;
}

/// A stored session "fix the build" of `harness`, seen by an app that has just started.
async fn restarted(
    harness: Harness,
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> (TestWindow, ThreadId) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(harness, |_, _| false), cx);
    let id = add_session(&window.view, harness, "fix the build", &mut window.cx);
    (restart(window, launcher), id)
}

#[gpui::test]
async fn a_signed_out_kiro_loads_the_session_once_signed_in(cx: &mut TestAppContext) {
    let signed_in = Arc::new(Mutex::new(false));
    let launcher = agent(Harness::KiroCli, {
        let signed_in = signed_in.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") if !*signed_in.lock() => {
                    agent.respond(id, json(thread::kiro::fixtures::INITIALIZE_SIGNED_OUT));
                    true
                }
                Some("session/load" | "session/new") if !*signed_in.lock() => {
                    agent.send(json!({"jsonrpc": "2.0", "id": id,
                        "error": json(thread::kiro::fixtures::AUTH_REQUIRED)}));
                    true
                }
                _ => false,
            }
        }
    });
    let (mut window, id) = restarted(Harness::KiroCli, launcher.clone(), cx).await;
    window.click(&row(id));
    let asks_for_sign_in = window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .is_some_and(|session| session.thread.read(cx).needs_sign_in())
    });
    assert!(asks_for_sign_in, "{:?}", status(&window));

    *signed_in.lock() = true;
    window.click("sign-in-done");
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );
    assert_eq!(requests(&launcher, "session/new").len(), 0);
    assert_eq!(window.active(), Some(id));
}

#[gpui::test]
async fn a_session_that_does_not_load_keeps_its_row_and_loads_again(cx: &mut TestAppContext) {
    let is_broken = Arc::new(Mutex::new(true));
    let launcher = agent(Harness::Codex, {
        let is_broken = is_broken.clone();
        move |message, agent| {
            let fails = method(message) == Some("session/load") && *is_broken.lock();
            if fails {
                agent.fail(&message["id"], "the file is locked");
            }
            fails
        }
    });
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.click(&row(id));
    assert!(
        matches!(status(&window), Some(ThreadStatus::Failed(reason)) if reason.contains("locked"))
    );
    assert_eq!(window.rows(), ["app", "  fix the build"]);
    assert_eq!(requests(&launcher, "session/new").len(), 0);

    *is_broken.lock() = false;
    window.click("retry-session");
    assert_eq!(window.active(), Some(id));
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(requests(&launcher, "session/load").len(), 2);
    assert_eq!(requests(&launcher, "session/new").len(), 0);
    assert_eq!(stored_count(&window), 1);
}

#[gpui::test]
async fn a_session_whose_folder_is_gone_says_so(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    let fs = window.app_state.fs.clone();
    fs.remove_dir(
        "/code/app".as_ref(),
        fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .expect("the folder is removed");
    window.click(&row(id));
    let kept = ["user: fix the build", "agent: It builds again."];
    assert_eq!(shown(&window), kept, "what was said can still be read");
    window.expect_bounds("timeline-row-0");
    window.expect_bounds("thread-failure");
    assert!(matches!(status(&window), Some(ThreadStatus::Failed(reason))
            if reason.contains("/code/app is gone")));
    assert_eq!(launch_count(&launcher), 0);
    window.type_text("and the tests");

    window
        .app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"main.rs": ""}))
        .await;
    window.click("retry-session");
    assert_eq!(window.bounds("thread-failure"), None);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(transcript(&window), kept);
    assert_eq!(composer_text(&window), "and the tests");
}

#[gpui::test]
async fn a_session_whose_harness_is_gone_says_so(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.view.update(&mut window.cx, |this, _| {
        for (harness, command) in &mut this.installed {
            if *harness == Harness::Codex {
                *command = None;
            }
        }
    });
    window.click(&row(id));
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."],
        "what was said can still be read"
    );
    window.expect_bounds("thread-failure");
    assert!(matches!(status(&window), Some(ThreadStatus::Failed(reason))
            if reason.contains("Codex was not found")));

    window.click("close-session");
    assert_eq!(
        window.rows(),
        Vec::<String>::new(),
        "it can still be closed"
    );
    assert_eq!(window.active(), None);
    install_every_harness(&mut window);
    assert!(stored(&window, id).is_some_and(|stored| stored.archived));
    assert_eq!(launch_count(&launcher), 0);
}

#[gpui::test]
async fn retry_opens_a_session_whose_harness_is_installed_again(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.view.update(&mut window.cx, |this, _| {
        for (_, command) in &mut this.installed {
            *command = None;
        }
    });
    window.click(&row(id));
    window.type_text("and the tests");
    window.click("retry-session");
    window.expect_bounds("thread-failure");
    assert_eq!(launch_count(&launcher), 0);

    install_every_harness(&mut window);
    window.click("retry-session");
    assert_eq!(window.bounds("thread-failure"), None);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(composer_text(&window), "and the tests");
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(requests(&launcher, "session/new").len(), 0);
}

#[gpui::test]
async fn going_back_to_a_session_whose_harness_is_installed_again_starts_it(
    cx: &mut TestAppContext,
) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.view.update(&mut window.cx, |this, _| {
        for (_, command) in &mut this.installed {
            *command = None;
        }
    });
    window.click(&row(id));
    window.type_text("and the tests");
    window.expect_bounds("thread-failure");
    window.press("cmd-n");

    install_every_harness(&mut window);
    window.click(&row(id));
    assert_eq!(window.bounds("thread-failure"), None);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(composer_text(&window), "and the tests");
    assert_eq!(requests(&launcher, "session/load").len(), 1);
}

#[gpui::test]
async fn a_session_nobody_wrote_in_is_not_kept(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, silent_agent(), cx);
    window.click("start-agent-session");
    assert_eq!(window.rows(), ["app", "  New session"]);
    assert_eq!(stored_count(&window), 0);
    window.press("cmd-w");
    assert!(!window.cx.has_pending_prompt());
    assert_eq!(window.rows(), Vec::<String>::new());
    assert_eq!(stored_count(&window), 0);
}

#[gpui::test]
async fn clearing_leaves_the_old_session_in_the_list(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.draw();
    window.type_text("/clear");
    window.press("enter enter");
    let second = window.active().expect("the new conversation is shown");
    assert_ne!(second, first);
    window.type_text("write docs");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  write docs", "  fix the build"]);
    assert_eq!(stored_count(&window), 2);

    window.click(&row(first));
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );
    assert_eq!(window.active(), Some(first));
    window.click(&row(second));
    assert_eq!(launch_count(&launcher), 2, "the second one still runs");
}

#[gpui::test]
async fn retry_loads_a_session_whose_agent_exited(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    launcher.agent().exit();
    window.draw();
    assert!(matches!(status(&window), Some(ThreadStatus::Closed(_))));
    window.click("retry-session");
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(window.active(), Some(id));
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    assert_eq!(stored_count(&window), 1);
}

#[gpui::test]
async fn the_history_opens_restores_and_deletes_with_the_mouse(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("toggle-agents-history");
    assert!(window.bounds("agents-history-empty").is_some());
    window.click("toggle-agents-history");
    assert_eq!(window.bounds("agents-history"), None);

    let first = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    window.hover(&row(first));
    window.click(&format!("agent-session-archive-{first}"));
    assert!(!window.cx.has_pending_prompt());
    assert_eq!(window.rows(), ["app", "  second"]);

    window.click("toggle-agents-history");
    assert!(window.bounds(&history_row(first)).is_some());
    assert!(window.bounds(&history_row(second)).is_some());

    window.hover(&history_row(first));
    window.click(&format!("agents-history-restore-{first}"));
    assert_eq!(window.rows(), ["app", "  second", "  first"]);
    assert_eq!(window.active(), Some(second), "restoring does not open");
    window.hover(&history_row(first));
    window.click(&format!("agents-history-archive-{first}"));
    assert_eq!(window.rows(), ["app", "  second"]);

    window.hover(&history_row(first));
    let position = window.expect_bounds(&history_row(first)).center();
    window.cx.simulate_click(position, Modifiers::none());
    window.draw();
    assert_eq!(window.bounds("agents-history"), None, "opening leaves it");
    window.cx.simulate_event(gpui::MouseDownEvent {
        position,
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    window.cx.simulate_event(gpui::MouseUpEvent {
        position,
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    window.draw();
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(window.active(), Some(first));
    assert_eq!(window.rows(), ["app", "  second", "  first"]);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    window.type_text("draft");
    assert_eq!(
        composer_text(&window),
        "draft",
        "the composer has the keyboard"
    );
    window.press("backspace backspace backspace backspace backspace");
    assert_eq!(composer_text(&window), "");

    window.click("toggle-agents-history");
    window.hover(&history_row(first));
    window.click(&format!("agents-history-delete-{first}"));
    let (message, detail) = window.cx.pending_prompt().expect("deleting asks first");
    assert_eq!(message, "Delete this session?");
    assert!(detail.contains("deleted from the agent"));
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    assert_eq!(window.bounds(&history_row(first)), None);
    assert_eq!(stored(&window, first), None);
    assert_eq!(window.active(), Some(second));
    assert_eq!(requests(&launcher, "session/delete").len(), 1);
}

#[gpui::test]
async fn the_history_is_driven_from_the_keyboard(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    let third = add_session(&window.view, Harness::ClaudeCode, "third", &mut window.cx);
    window.draw();

    window.press("cmd-shift-h");
    assert!(window.bounds("agents-history").is_some());
    window.type_text("firs");
    assert!(window.bounds(&history_row(first)).is_some());
    assert_eq!(window.bounds(&history_row(second)), None);
    window.type_text("zz");
    assert!(window.bounds("agents-history-empty").is_some());
    window.press("escape");
    assert!(
        window.bounds(&history_row(second)).is_some(),
        "escape clears the search first"
    );

    // The third is the latest, then the second.
    window.press("down end home down up down shift-backspace");
    assert!(stored(&window, second).is_some_and(|stored| stored.archived));
    window.press("shift-enter");
    assert!(stored(&window, second).is_some_and(|stored| !stored.archived));
    window.press("cmd-shift-backspace");
    assert!(window.cx.has_pending_prompt());
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    assert_eq!(stored(&window, second), None);
    assert_eq!(window.active(), Some(third));

    window.press("shift-backspace");
    assert!(
        stored(&window, first).is_some_and(|stored| stored.archived),
        "the row that took its place is selected"
    );
    window.press("space");
    assert_eq!(window.active(), Some(first));
    assert_eq!(window.bounds("agents-history"), None);
    assert!(stored(&window, first).is_some_and(|stored| !stored.archived));

    window.press("cmd-shift-h escape");
    assert_eq!(window.bounds("agents-history"), None, "escape closes it");
    window.type_text("hello");
    window.press("enter");
    assert_eq!(
        requests(&launcher, "session/prompt")
            .last()
            .map(|prompt| prompt["prompt"][0]["text"].clone()),
        Some(json!("hello")),
        "the keyboard is back in the session"
    );
}

#[gpui::test]
async fn the_history_opens_over_a_hidden_sidebar_and_clears_its_search(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let id = add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.press("cmd-shift-h");
    assert!(window.bounds("agents-history").is_some());
    window.type_text("zz");
    assert_eq!(window.bounds(&history_row(id)), None);
    window.click("CLOSE_BUTTON-clear-history-filter");
    assert!(window.bounds(&history_row(id)).is_some());
    window.type_text("firs");
    window.press("enter");
    assert_eq!(window.bounds("agents-history"), None);
    assert_eq!(window.active(), Some(id));

    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.press("cmd-shift-h");
    assert!(window.bounds("agents-history").is_some());
    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.press("cmd-shift-h");
    assert!(
        window.bounds("agents-window-sidebar").is_some(),
        "the sidebar comes back"
    );
    assert!(
        window.bounds("agents-history").is_some(),
        "the history stays open"
    );
    window.type_text("zz");
    assert_eq!(
        window.bounds(&history_row(id)),
        None,
        "the search has the keyboard"
    );
}

#[gpui::test]
async fn deleting_a_working_session_asks_first(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, silent_agent(), cx);
    let id = add_session(&window.view, Harness::Omp, "work", &mut window.cx);
    window.click("toggle-agents-history");
    let delete = format!("agents-history-delete-{id}");
    window.hover(&history_row(id));
    window.click(&delete);
    let (message, detail) = window.cx.pending_prompt().expect("deleting asks first");
    assert_eq!(message, "Delete this session?");
    assert!(detail.contains("still working"));
    window.cx.simulate_prompt_answer("Cancel");
    window.draw();
    assert!(stored(&window, id).is_some());

    window.hover(&history_row(id));
    window.click(&delete);
    let (message, detail) = window.cx.pending_prompt().expect("deleting asks once");
    assert_eq!(message, "Delete this session?");
    assert!(detail.contains("still working"));
    assert!(detail.contains("agent"));
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    assert!(!window.cx.has_pending_prompt(), "deleting asks once");
    assert_eq!(stored(&window, id), None);
    assert_eq!(window.active(), None);
}

#[gpui::test]
async fn deleting_an_unloaded_session_starts_its_agent_for_it(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.click("toggle-agents-history");
    window.hover(&history_row(id));
    window.click(&format!("agents-history-delete-{id}"));
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    assert_eq!(stored(&window, id), None);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        requests(&launcher, "session/delete"),
        [json!({"sessionId": "session-1"})]
    );
    assert_eq!(requests(&launcher, "session/new").len(), 0);
    assert_eq!(window.bounds("agents-history-problem"), None);

    let window = restart(window, launcher);
    assert_eq!(stored_count(&window), 0);
}

#[gpui::test]
async fn an_agent_that_does_not_delete_is_reported(cx: &mut TestAppContext) {
    let answers = Arc::new(Mutex::new(vec![
        json!({"code": -32603, "message": "the disk is read-only"}),
        json!({"code": -32002, "message": "Resource not found"}),
    ]));
    let held = Arc::new(Mutex::new(None::<(FakeAgentHandle, Value, Value)>));
    let launcher = agent(Harness::Codex, {
        let held = held.clone();
        move |message, agent| {
            let deletes = method(message) == Some("session/delete");
            if deletes {
                let answer = answers.lock().pop().expect("two deletions");
                if answer["code"] == -32603 {
                    *held.lock() = Some((agent.clone(), message["id"].clone(), answer));
                } else {
                    agent.send(json!({"jsonrpc": "2.0", "id": message["id"],
                        "error": answer}));
                }
            }
            deletes
        }
    });
    let app_state = app(cx).await;
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    let second = add_session(&window.view, Harness::Codex, "second", &mut window.cx);
    window.click("toggle-agents-history");

    window.hover(&history_row(first));
    window.click(&format!("agents-history-delete-{first}"));
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    assert_eq!(
        window.bounds("agents-history-problem"),
        None,
        "a session the agent does not have is deleted"
    );
    window.hover(&history_row(second));
    window.click(&format!("agents-history-delete-{second}"));
    window.cx.simulate_prompt_answer("Delete");
    window.draw();
    window.click("toggle-agents-history");
    assert_eq!(window.bounds("agents-history"), None);
    assert_eq!(window.bounds("agents-sidebar-problem"), None);
    let (agent, id, error) = held
        .lock()
        .take()
        .expect("the failing deletion waits for its answer");
    agent.send(json!({"jsonrpc": "2.0", "id": id, "error": error}));
    window.draw();
    assert!(window.bounds("agents-sidebar-problem").is_some());
    assert_eq!(launch_count(&launcher), 2, "agents that run are asked");
    window.click("CLOSE_BUTTON-dismiss-sidebar-problem");
    assert_eq!(window.bounds("agents-sidebar-problem"), None);
}

#[gpui::test]
async fn a_double_click_renames_a_session(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    // Only the window in front tells its editors that they lost the keyboard.
    window.cx.update(|window, _| window.activate_window());
    window.draw();
    double_click(&mut window, &row(id));
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("The build");
    window.click("agent-session-title-editor");
    assert!(
        window.bounds("agent-session-title-editor").is_some(),
        "a click in the title does not end the edit"
    );
    window.press("cmd-f");
    assert!(window.filter_is_focused());
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    let renames = requests(&launcher, "session/set_title");
    assert_eq!(renames.len(), 1);
    assert_eq!(
        renames[0]["title"], "The build",
        "moving on keeps the title"
    );
    assert_eq!(window.rows(), ["app", "  The build"]);
    let stored = stored(&window, id).expect("the session is stored");
    assert_eq!(stored.title.as_deref(), Some("The build"));
    assert_eq!(stored.title_override, None, "the agent goes by it now");
}

#[gpui::test]
async fn session_and_history_rows_have_context_menus(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    window.draw();

    right_click(&mut window, &row(id));
    for label in [
        "Rename",
        "Open Folder in Editor",
        "Copy Title",
        "Close Session",
    ] {
        assert!(
            window.bounds(&format!("MENU_ITEM-{label}")).is_some(),
            "{label} is offered on a session row"
        );
    }
    window.click("MENU_ITEM-Copy Title");
    assert_eq!(
        window
            .cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("fix the build")
    );

    right_click(&mut window, &row(id));
    window.click("MENU_ITEM-Rename");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.press("escape");

    right_click(&mut window, &row(id));
    window.click("MENU_ITEM-Close Session");
    assert!(stored(&window, id).is_some_and(|stored| stored.archived));

    window.click("toggle-agents-history");
    right_click(&mut window, &history_row(id));
    for label in ["Open", "Restore", "Delete"] {
        assert!(
            window.bounds(&format!("MENU_ITEM-{label}")).is_some(),
            "{label} is offered on a history row"
        );
    }
    window.click("MENU_ITEM-Restore");
    assert!(stored(&window, id).is_some_and(|stored| !stored.archived));

    right_click(&mut window, &history_row(id));
    window.click("MENU_ITEM-Open");
    assert_eq!(window.bounds("agents-history"), None);
    assert_eq!(window.active(), Some(id));

    window.click("toggle-agents-history");
    right_click(&mut window, &history_row(id));
    window.click("MENU_ITEM-Delete");
    assert!(window.cx.has_pending_prompt());
    window.cx.simulate_prompt_answer("Cancel");
    window.draw();
    assert!(stored(&window, id).is_some());
}

#[gpui::test]
async fn the_history_menu_offers_what_can_be_done_with_the_session(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    window.click("toggle-agents-history");
    right_click(&mut window, &history_row(id));
    window.expect_bounds("MENU_ITEM-Archive");
    assert_eq!(
        window.bounds("MENU_ITEM-Restore"),
        None,
        "it is still in the sidebar"
    );
    window.click("MENU_ITEM-Archive");
    assert!(stored(&window, id).is_some_and(|stored| stored.archived));

    right_click(&mut window, &history_row(id));
    window.expect_bounds("MENU_ITEM-Restore");
    assert_eq!(window.bounds("MENU_ITEM-Archive"), None);
}

#[gpui::test]
async fn f2_while_a_title_is_typed_keeps_it(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    window.press("cmd-alt-; down down f2");
    window.type_text("renamed");
    window.press("f2");
    window.type_text("again");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  renamedagain"]);
    assert_eq!(window.selected_row().as_deref(), Some("  renamedagain"));
}

#[gpui::test]
async fn a_session_is_renamed_from_the_keyboard(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let id = add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    window.click(&row(id));
    window.press("f2");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("ignored");
    window.press("escape");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(window.rows(), ["app", "  first"]);
    window.type_text("draft");
    assert_eq!(composer_text(&window), "draft");
    window.press("backspace backspace backspace backspace backspace");
    assert_eq!(composer_text(&window), "");

    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.press("f2");
    assert!(window.bounds("agents-window-sidebar").is_some());
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("renamed");
    window.press("enter");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(window.rows(), ["app", "  renamed"]);
    window.type_text("draft");
    assert_eq!(composer_text(&window), "draft");
    window.press("backspace backspace backspace backspace backspace");
    assert_eq!(composer_text(&window), "");

    window.press("cmd-alt-; down down f2");
    window.type_text("my");
    window.press("space");
    window.type_text("build");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  my build"]);
    assert_eq!(window.selected_row().as_deref(), Some("  my build"));
    assert_eq!(
        stored(&window, id).and_then(|stored| stored.title_override),
        Some("my build".into()),
        "omp keeps no title of its own"
    );

    window.press("shift-r");
    window.type_text("nothing");
    window.press("escape");
    assert_eq!(
        window.rows(),
        ["app", "  my build"],
        "escape keeps the title"
    );
    window.press("shift-r backspace enter");
    assert_eq!(window.rows(), ["app", "  my build"], "a title is not empty");

    let window = restart(window, echo_agent());
    assert_eq!(window.rows(), ["app", "  my build"]);
}

#[gpui::test]
async fn the_agent_learns_a_new_title_when_the_session_loads(cx: &mut TestAppContext) {
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let (mut window, id) = restarted(Harness::ClaudeCode, launcher.clone(), cx).await;
    window.press("cmd-alt-; down down f2");
    window.type_text("Green");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  Green"]);
    assert_eq!(launch_count(&launcher), 0);

    window.press("enter");
    assert_eq!(window.active(), Some(id));
    assert_eq!(
        requests(&launcher, "session/set_title"),
        [json!({"sessionId": "session-1", "title": "Green"})]
    );
    let stored = stored(&window, id).expect("the session is stored");
    assert_eq!(
        (stored.title.as_deref(), stored.title_override),
        (Some("Green"), None)
    );
}

#[gpui::test]
async fn the_switcher_loads_only_the_session_it_ends_on(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let first = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    window.press("cmd-n");
    let mut window = restart(window, launcher.clone());

    window.cx.simulate_modifiers_change(Modifiers::control());
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(second), "the latest comes first");
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(first));
    assert_eq!(launch_count(&launcher), 0, "looking starts no agent");
    window.cx.simulate_modifiers_change(Modifiers::none());
    window.draw();
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );
    window.type_text("more");
    window.press("enter");
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn stepping_past_unloaded_sessions_starts_only_the_last(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::ClaudeCode, |_, _| false), cx);
    let first = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    window.press("cmd-n");
    let mut window = restart(window, launcher.clone());

    window.press("cmd-} cmd-}");
    assert_eq!(window.active(), Some(first));
    assert_eq!(launch_count(&launcher), 0);
    window.cx.executor().advance_clock(STEP_LOAD_DELAY);
    window.draw();
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
}

#[gpui::test]
async fn a_row_chosen_before_the_harnesses_are_known_loads_once_they_are(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.view.update(&mut window.cx, |this, _| {
        this.harnesses_detected = false;
        for (_, command) in &mut this.installed {
            *command = None;
        }
    });
    window.click(&row(id));
    assert_eq!(window.bounds("thread-failure"), None);
    assert_eq!(launch_count(&launcher), 0);

    // The search path of the tests is empty, so what is detected is that nothing is there.
    window
        .view
        .update(&mut window.cx, |this, cx| this.detect_harnesses(cx));
    window.draw();
    window.expect_bounds("thread-failure");
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."]
    );
}

#[gpui::test]
async fn a_session_shows_what_was_said_before_the_harnesses_are_known(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |_, _| false);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.view.update(&mut window.cx, |this, _| {
        this.harnesses_detected = false;
        for (_, command) in &mut this.installed {
            *command = None;
        }
    });
    window.click(&row(id));
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."],
        "the end of the conversation is there before any agent is looked for"
    );
    assert_eq!(status(&window), Some(ThreadStatus::Starting));
    assert_eq!(launch_count(&launcher), 0);

    window
        .view
        .update(&mut window.cx, |this, cx| this.detect_harnesses(cx));
    window.draw();
    window.expect_bounds("thread-failure");
    assert_eq!(launch_count(&launcher), 0);
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."]
    );
}

#[gpui::test]
async fn closing_a_working_session_asks_and_moves_it_to_the_history(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = silent_agent();
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::Omp, "work", &mut window.cx);
    window.press("cmd-w");
    assert!(window.cx.has_pending_prompt(), "a turn would be lost");
    window.cx.simulate_prompt_answer("Cancel");
    window.draw();
    assert_eq!(window.rows(), ["app", "  work"]);

    end_turn(&launcher.agent());
    window.draw();
    window.press("cmd-w");
    assert!(!window.cx.has_pending_prompt());
    assert_eq!(window.rows(), Vec::<String>::new());
    assert!(stored(&window, id).is_some_and(|stored| stored.archived));
}

#[gpui::test]
async fn a_copy_of_the_conversation_keeps_the_row(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, silent_agent(), cx);
    let id = add_session(&window.view, Harness::KiroCli, "work", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        session.thread.clone().update(cx, |_, cx| {
            cx.emit(ThreadEvent::SessionChanged {
                session_id: "copy".into(),
                change: SessionChange::Replaced,
            })
        });
    });
    window.draw();
    assert_eq!(window.active(), Some(id));
    assert_eq!(stored_count(&window), 1);
    assert_eq!(
        stored(&window, id).map(|stored| stored.session_id),
        Some("copy".into())
    );
}

#[gpui::test]
async fn kiro_and_codex_learn_a_new_title_their_own_way(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    for (harness, method) in [
        (Harness::KiroCli, "_kiro/session/rename"),
        (Harness::Codex, "session/set_title"),
    ] {
        let launcher = agent(harness, |message, agent| {
            let renames = matches!(
                crate::acp::tests::method(message),
                Some("_kiro/session/rename" | "session/set_title")
            );
            if renames {
                agent.respond(&message["id"], json!({"success": true, "title": "Shorter"}));
            }
            renames
        });
        let mut window = open(app_state.clone(), launcher.clone(), cx);
        let id = add_session(&window.view, harness, "first", &mut window.cx);
        double_click(&mut window, &row(id));
        window.type_text("A much longer name");
        window.press("enter");
        let renames = requests(&launcher, method);
        assert_eq!(renames.len(), 1, "{}", harness.name());
        assert_eq!(renames[0]["title"], "A much longer name");
        let stored = stored(&window, id).expect("the session is stored");
        assert_eq!(
            (stored.title.as_deref(), stored.title_override),
            (Some("Shorter"), None),
            "the agent's version of the title is the one it keeps"
        );
        assert!(window.rows().contains(&"  Shorter".to_string()));
        window.press("cmd-w");
    }
}

fn paste_image(window: &mut TestWindow, bytes: &[u8]) {
    window
        .cx
        .write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            bytes.to_vec(),
        )));
    window.press("cmd-v");
}

fn composer_text(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session has an agent");
        session.view.read(cx).composer().read(cx).text(cx)
    })
}

/// Of each prompt the agents got, its text and how many images came with it.
fn prompts(launcher: &FakeLauncher) -> Vec<(String, usize)> {
    requests(launcher, "session/prompt")
        .iter()
        .map(|params| {
            let blocks = params["prompt"].as_array().expect("the prompt has blocks");
            let count = |kind| blocks.iter().filter(|block| block["type"] == kind).count();
            let text = blocks.iter().filter_map(|block| block["text"].as_str());
            (text.collect(), count("image"))
        })
        .collect()
}

#[gpui::test]
async fn retry_keeps_what_waits_in_the_composer(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.type_text("look at ");
    paste_image(&mut window, b"pixels");
    let draft = composer_text(&window);
    assert_eq!(draft, "look at [Image #1] ");

    launcher.agent().exit();
    window.draw();
    window.press("enter");
    assert_eq!(composer_text(&window), draft, "nobody takes the message");
    window.click("retry-session");
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(composer_text(&window), draft);

    window.type_text("please");
    window.press("enter");
    assert_eq!(
        prompts(&launcher),
        [
            ("fix the build".to_string(), 0),
            ("look at [Image #1] please".to_string(), 1)
        ]
    );
}

#[gpui::test]
async fn an_unanswered_first_message_is_sent_again_with_its_images(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |message, agent| match method(message) {
        Some("session/prompt") => true,
        Some("_session/steering") => {
            agent.respond(&message["id"], json!({"outcome": "injected"}));
            true
        }
        _ => false,
    });
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-codex");
    window.click("start-agent-session");
    paste_image(&mut window, b"pixels");
    window.type_text("fix this");
    window.press("enter");
    for attempts in 1..=3 {
        assert_eq!(
            prompts(&launcher),
            vec![("[Image #1] fix this".to_string(), 1); attempts]
        );
        launcher.agent().exit();
        window.draw();
        window.click("retry-session");
    }
    assert_eq!(transcript(&window), ["user: [Image #1] fix this"]);

    paste_image(&mut window, b"pixels");
    window.type_text("and this");
    window.press("enter");
    assert_eq!(
        transcript(&window),
        ["user: [Image #1] fix this", "user: [Image #1] and this"]
    );
    let sent = prompts(&launcher);
    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(prompts(&launcher), sent, "neither message is sent again");
    assert_eq!(
        requests(&launcher, "session/load").len(),
        1,
        "the stored session is restored"
    );
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        let thread = session.thread.read(cx);
        let queue = thread.queue();
        assert!(queue.is_paused(), "the messages wait for the user");
        assert_eq!(
            queue
                .iter()
                .map(|queued| queued.message.text.to_string())
                .collect::<Vec<_>>(),
            ["[Image #1] fix this", "[Image #1] and this"]
        );
        assert_eq!(
            queue
                .iter()
                .map(|queued| queued.message.images.len())
                .collect::<Vec<_>>(),
            [1, 1]
        );
    });
}

#[gpui::test]
async fn retry_keeps_scheduled_omp_prompts(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.type_text("/schedule 10m check the build");
    window.press("enter");
    let scheduled = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session()?;
            let thread = session.thread.read(cx);
            Some(thread.omp.scheduling.scheduled.clone())
        })
    };
    let due = {
        let prompts = scheduled(&window).expect("the session is shown");
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].text, "check the build");
        prompts[0].due
    };

    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(window.active(), Some(id));
    let prompts = scheduled(&window).expect("the session is shown");
    assert_eq!(prompts.len(), 1, "the scheduled prompt is kept");
    assert_eq!(prompts[0].text, "check the build");
    assert_eq!(prompts[0].due, due);
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the scheduled prompt is not sent early"
    );
}

#[gpui::test]
async fn retry_never_gives_up_a_stored_conversation(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    // This one does not say that it loads sessions.
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let is_initialize = method(message) == Some("initialize");
        if is_initialize {
            agent.respond(&message["id"], json!({"protocolVersion": 1}));
        }
        is_initialize
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    let before = stored(&window, id).expect("the session is stored");
    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    assert!(
        matches!(status(&window), Some(ThreadStatus::Failed(reason)) if reason.contains("cannot load earlier sessions"))
    );
    let after = stored(&window, id).expect("the session is still stored");
    assert_eq!(after.session_id, before.session_id);
}

#[gpui::test]
async fn an_agent_signed_in_from_the_terminal_can_do_all_it_does(cx: &mut TestAppContext) {
    let signed_in = Arc::new(Mutex::new(false));
    let launcher = agent(Harness::KiroCli, {
        let signed_in = signed_in.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") if !*signed_in.lock() => {
                    agent.respond(id, json(thread::kiro::fixtures::INITIALIZE_SIGNED_OUT));
                    true
                }
                Some("session/new") if !*signed_in.lock() => {
                    agent.send(json!({"jsonrpc": "2.0", "id": id,
                        "error": json(thread::kiro::fixtures::AUTH_REQUIRED)}));
                    true
                }
                _ => false,
            }
        }
    });
    let app_state = app(cx).await;
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-kiro-cli");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    assert_eq!(prompts(&launcher), []);

    *signed_in.lock() = true;
    window.click("sign-in-done");
    let id = window.active().expect("the session is shown");
    assert_eq!(prompts(&launcher), [("fix the build".to_string(), 0)]);
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );
    paste_image(&mut window, b"pixels");
    assert_eq!(composer_text(&window), "[Image #1] ");
    let offers_past_conversations = window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .is_some_and(|session| session.thread.read(cx).can_resume())
    });
    assert!(offers_past_conversations);

    let before = stored(&window, id).expect("the session is stored");
    let sessions_before = requests(&launcher, "session/new").len();
    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    let loads = requests(&launcher, "session/load");
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0]["sessionId"], before.session_id.as_ref());
    assert_eq!(requests(&launcher, "session/new").len(), sessions_before);
    assert_eq!(
        stored(&window, id).map(|stored| stored.session_id),
        Some(before.session_id)
    );
}

/// Opens the past conversations of the active session and picks the first one.
fn resume_first_past_session(window: &mut TestWindow) {
    crate::thread_view::composer_tests::press_composer_menu(&mut window.cx, "Past conversations");
    for _ in 0..2 {
        window.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        window.cx.run_until_parked();
    }
    window.press("enter");
}

#[gpui::test]
async fn resuming_a_session_another_agent_works_in_shows_that_one(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let working_session = recorded(Harness::ClaudeCode).1["sessionId"].clone();
    let launcher = agent(Harness::ClaudeCode, {
        let working_session = working_session.clone();
        move |message, agent| match method(message) {
            Some("session/list") => {
                agent.respond(
                    &message["id"],
                    json!({"sessions": [
                        {"sessionId": working_session, "cwd": "/code/app", "title": "long task"}
                    ]}),
                );
                true
            }
            Some("session/prompt") => message["params"]["prompt"][0]["text"] == "long task",
            _ => false,
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let working = add_session(
        &window.view,
        Harness::ClaudeCode,
        "long task",
        &mut window.cx,
    );
    let other = add_session(
        &window.view,
        Harness::ClaudeCode,
        "quick task",
        &mut window.cx,
    );
    // The first session of every launched agent is numbered on, so only this one has the id.
    assert_ne!(
        stored(&window, other).map(|stored| json!(stored.session_id.as_ref())),
        Some(working_session)
    );

    resume_first_past_session(&mut window);
    assert_eq!(window.active(), Some(working));
    assert_eq!(requests(&launcher, "session/load").len(), 0);
    assert_eq!(stored_count(&window), 2);
    window.type_text("hello");
    assert_eq!(composer_text(&window), "hello", "it has the keyboard");

    // Once it is done, another agent may go on in it.
    let id = launcher.agents.lock()[0]
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("the agent works");
    launcher.agents.lock()[0].respond(&id, json!({"stopReason": "end_turn"}));
    window.cx.run_until_parked();
    window.click(&row(other));
    resume_first_past_session(&mut window);
    assert_eq!(window.active(), Some(working));
    assert_eq!(
        requests(&launcher, "session/load").len(),
        0,
        "what was typed there stays"
    );
    assert_eq!(composer_text(&window), "hello");

    // With nothing to lose there, the agent asked goes on in it.
    window.view.update_in(&mut window.cx, |this, window, cx| {
        let session = this.active_session().expect("the session has an agent");
        let composer = session.view.read(cx).composer().clone();
        composer.update(cx, |editor, cx| editor.set_text("", window, cx));
    });
    window.click(&row(other));
    resume_first_past_session(&mut window);
    assert_eq!(window.active(), Some(working));
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(stored_count(&window), 2);
}

#[gpui::test]
async fn a_session_that_gets_work_while_another_agent_loads_it_keeps_its_agent(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let working_session = recorded(Harness::ClaudeCode).1["sessionId"].clone();
    let load = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent(Harness::ClaudeCode, {
        let working_session = working_session.clone();
        let load = load.clone();
        move |message, agent| match method(message) {
            Some("session/list") => {
                agent.respond(
                    &message["id"],
                    json!({"sessions": [
                        {"sessionId": working_session, "cwd": "/code/app", "title": "long task"}
                    ]}),
                );
                true
            }
            Some("session/load") => {
                *load.lock() = Some(message["id"].clone());
                true
            }
            Some("session/prompt") => message["params"]["prompt"][0]["text"] == "go on",
            _ => false,
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "long task",
        &mut window.cx,
    );
    let other = add_session(
        &window.view,
        Harness::ClaudeCode,
        "quick task",
        &mut window.cx,
    );

    window.click(&row(other));
    resume_first_past_session(&mut window);
    let load_id = load.lock().take().expect("the load is pending");
    window.click(&row(first));
    window.type_text("go on");
    window.press("enter");
    assert!(status(&window).is_some_and(|status| status.is_running()));

    launcher.agents.lock()[1].respond(&load_id, json!({}));
    window.cx.run_until_parked();

    let sessions = window.view.read_with(&window.cx, |this, cx| {
        this.sessions
            .iter()
            .map(|session| {
                let thread = session.thread.read(cx);
                (
                    session.id,
                    thread.session_id().map(|id| id.to_string()),
                    thread.status.is_running(),
                )
            })
            .collect::<Vec<_>>()
    });
    let working_session = working_session.as_str().map(str::to_string);
    assert_eq!(sessions.len(), 2);
    assert!(sessions.contains(&(first, working_session.clone(), true)));
    assert!(
        sessions
            .iter()
            .any(|(id, session, _)| *id == other && *session != working_session),
        "the agent that asked stays in its own conversation: {sessions:?}"
    );
    assert_eq!(stored_count(&window), 2);
}

#[gpui::test]
async fn a_model_claude_code_switches_to_by_itself_is_not_remembered(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let (_, new_session) = recorded(Harness::ClaudeCode);
    let options = Mutex::new(new_session["configOptions"].clone());
    let set = move |id: &str, value: &Value| {
        let mut options = options.lock();
        if let Some(option) = options
            .as_array_mut()
            .and_then(|options| options.iter_mut().find(|option| option["id"] == id))
        {
            option["currentValue"] = value.clone();
        }
        options.clone()
    };
    let launcher = agent(Harness::ClaudeCode, move |message, agent| {
        let id = &message["id"];
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        match method(message) {
            Some("session/set_config_option") => {
                let config = message["params"]["configId"].as_str().unwrap_or_default();
                let value = &message["params"]["value"];
                let mut options = set(config, value);
                // Claude Code plans with Sonnet, whatever model it was given.
                if config == "mode" && value == "plan" {
                    options = set("model", &json!("sonnet"));
                }
                agent.respond(id, json!({"configOptions": options}));
                true
            }
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                let model = text.strip_prefix("/model ").unwrap_or("sonnet");
                agent.update(
                    session_id,
                    json!({"sessionUpdate": "config_option_update",
                        "configOptions": set("model", &json!(model))}),
                );
                agent.respond(id, json!({"stopReason": "end_turn"}));
                true
            }
            _ => false,
        }
    });
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is shown")
            .thread
            .clone()
    });
    let act = |window: &mut TestWindow,
               act: &dyn Fn(&mut AgentThread, &mut Context<AgentThread>)| {
        thread.update(&mut window.cx, |thread, cx| act(thread, cx));
        window.cx.run_until_parked();
    };
    // What the footer shows, what new sessions start with, and what this one is restored with.
    let models = |window: &mut TestWindow| {
        let shown = thread.read_with(&window.cx, |thread, _| {
            let option = thread.option(OptionCategory::Model).expect("a model");
            option.current.to_string()
        });
        let remembered = window.stored(&crate::model_key(Harness::ClaudeCode));
        let restored = stored(window, id).and_then(|stored| {
            stored
                .choices
                .iter()
                .find(|choice| choice.option.as_ref() == "model")
                .map(|choice| choice.value.to_string())
        });
        (shown, remembered, restored)
    };
    let all = |shown: &str, chosen: &str| {
        (
            shown.to_string(),
            Some(chosen.to_string()),
            Some(chosen.to_string()),
        )
    };

    act(&mut window, &|thread, cx| {
        thread.set_option("model", "haiku".into(), cx)
    });
    assert_eq!(models(&mut window), all("haiku", "haiku"));

    act(&mut window, &|thread, cx| thread.send("go on".into(), cx));
    assert_eq!(models(&mut window), all("sonnet", "haiku"));

    act(&mut window, &|thread, cx| {
        thread.set_option("model", "haiku".into(), cx)
    });
    act(&mut window, &|thread, cx| {
        thread.set_option("mode", "plan".into(), cx)
    });
    assert_eq!(models(&mut window), all("sonnet", "haiku"));

    act(&mut window, &|thread, cx| {
        thread.send("/model opus".into(), cx)
    });
    assert_eq!(models(&mut window), all("opus", "opus"));
}

fn config_options_with_model(model: &str) -> Value {
    let mut options = recorded(Harness::ClaudeCode).1["configOptions"].clone();
    if let Some(option) = options
        .as_array_mut()
        .and_then(|options| options.iter_mut().find(|option| option["id"] == "model"))
    {
        option["currentValue"] = json!(model);
    }
    options
}

fn lose_session(message: &Value, agent: &FakeAgentHandle) {
    agent.send(json!({
        "jsonrpc": "2.0",
        "id": message["id"],
        "error": {"code": -32002, "message": "Resource not found",
            "data": {"sessionId": "session-1"}}
    }));
}

fn focus_composer(window: &mut TestWindow) {
    window.view.update_in(&mut window.cx, |this, window, cx| {
        let session = this.active_session().expect("the session is shown");
        let composer = session.view.read(cx).composer().clone();
        let handle = composer.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
}

#[gpui::test]
async fn a_refused_model_choice_after_the_agent_switched_keeps_the_users_model(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let id = &message["id"];
        if method(message) == Some("session/set_config_option")
            && message["params"]["value"] == "opus"
        {
            agent.fail(id, "opus is not available");
            return true;
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    let models = |window: &mut TestWindow| {
        let chosen = window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            let thread = session.thread.read(cx);
            (
                thread
                    .option(OptionCategory::Model)
                    .map(|option| option.current.to_string()),
                thread.chosen_model().map(|model| model.to_string()),
            )
        });
        let remembered = window.stored(&crate::model_key(Harness::ClaudeCode));
        let restored = stored(window, id).and_then(|stored| {
            stored
                .choices
                .iter()
                .find(|choice| choice.option.as_ref() == "model")
                .map(|choice| choice.value.to_string())
        });
        (chosen.0, chosen.1, remembered, restored)
    };
    assert_eq!(
        models(&mut window),
        (
            Some("haiku".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
        )
    );

    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    assert_eq!(
        models(&mut window),
        (
            Some("sonnet".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
        )
    );

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-opus");
    window.cx.run_until_parked();
    assert_eq!(
        models(&mut window),
        (
            Some("sonnet".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
            Some("haiku".to_string()),
        )
    );
}

#[gpui::test]
async fn a_model_update_after_a_model_command_is_the_agents(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/set_config_option") => {
                let value = message["params"]["value"].as_str().unwrap_or_default();
                agent.respond(
                    id,
                    json!({"configOptions": config_options_with_model(value)}),
                );
                true
            }
            Some("session/prompt") if message["params"]["prompt"][0]["text"] == "/model opus" => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "config_option_update",
                        "configOptions": config_options_with_model("opus")}),
                );
                true
            }
            _ => false,
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    focus_composer(&mut window);
    window.type_text("/model opus");
    window.press("enter");
    window.cx.run_until_parked();
    let models = |window: &mut TestWindow| {
        let chosen = window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            let thread = session.thread.read(cx);
            (
                thread
                    .option(OptionCategory::Model)
                    .map(|option| option.current.to_string()),
                thread.chosen_model().map(|model| model.to_string()),
            )
        });
        let remembered = window.stored(&crate::model_key(Harness::ClaudeCode));
        let restored = stored(window, id).and_then(|stored| {
            stored
                .choices
                .iter()
                .find(|choice| choice.option.as_ref() == "model")
                .map(|choice| choice.value.to_string())
        });
        (chosen.0, chosen.1, remembered, restored)
    };
    assert_eq!(
        models(&mut window),
        (
            Some("opus".to_string()),
            Some("opus".to_string()),
            Some("opus".to_string()),
            Some("opus".to_string()),
        )
    );

    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    assert_eq!(
        models(&mut window),
        (
            Some("sonnet".to_string()),
            Some("opus".to_string()),
            Some("opus".to_string()),
            Some("opus".to_string()),
        )
    );
}

#[gpui::test]
async fn a_model_command_for_the_active_model_is_remembered(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let commands = Mutex::new(0u8);
    let pending = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent(Harness::ClaudeCode, {
        let pending = pending.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") if message["params"]["prompt"][0]["text"] == "/model sonnet" => {
                let mut commands = commands.lock();
                *commands += 1;
                if *commands == 1 {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "config_option_update",
                            "configOptions": config_options_with_model("sonnet")}),
                    );
                    *pending.lock() = Some(message["id"].clone());
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
                true
            }
            _ => false,
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let models = |window: &mut TestWindow| {
        let chosen = window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            let thread = session.thread.read(cx);
            (
                thread
                    .option(OptionCategory::Model)
                    .map(|option| option.current.to_string()),
                thread.chosen_model().map(|model| model.to_string()),
            )
        });
        let remembered = window.stored(&crate::model_key(Harness::ClaudeCode));
        let restored = stored(window, id).and_then(|stored| {
            stored
                .choices
                .iter()
                .find(|choice| choice.option.as_ref() == "model")
                .map(|choice| choice.value.to_string())
        });
        (chosen.0, chosen.1, remembered, restored)
    };

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    focus_composer(&mut window);
    window.type_text("/model sonnet");
    window.press("enter");
    window.cx.run_until_parked();
    assert_eq!(
        models(&mut window),
        (
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
        ),
        "the update carries the active model the user picked"
    );
    let prompt = pending.lock().take().expect("the command waits");
    launcher
        .agent()
        .respond(&prompt, json!({"stopReason": "end_turn"}));
    window.cx.run_until_parked();

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    focus_composer(&mut window);
    window.type_text("/model sonnet");
    window.press("enter");
    window.cx.run_until_parked();
    assert_eq!(
        models(&mut window),
        (
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
            Some("sonnet".to_string()),
        ),
        "the end of the command's turn keeps the active model the user picked"
    );
}

#[gpui::test]
async fn a_model_command_the_agent_does_not_know_picks_nothing(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let text = message["params"]["prompt"][0]["text"].as_str();
        if text.is_some_and(|text| text.starts_with("/model ")) {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            return true;
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    let thread = session_thread(&window, id);
    for command in ["/model unheard-of", "/model onnet"] {
        focus_composer(&mut window);
        window.type_text(command);
        window.press("enter");
        window.cx.run_until_parked();
        thread.read_with(&window.cx, |thread, _| {
            assert_eq!(thread.chosen_model().as_deref(), Some("haiku"), "{command}");
        });
    }
}

#[gpui::test]
async fn only_the_model_a_command_asked_for_is_remembered(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        match method(message) {
            Some("session/set_config_option") => agent.respond(
                &message["id"],
                json!({"configOptions": config_options_with_model("sonnet")}),
            ),
            Some("session/prompt") if message["params"]["prompt"][0]["text"] == "/model opus" => {}
            _ => return false,
        }
        true
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let switch_to = |model: &str, window: &mut TestWindow| {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "config_option_update",
                "configOptions": config_options_with_model(model)}),
        );
        window.cx.run_until_parked();
    };
    let thread = session_thread(&window, id);
    focus_composer(&mut window);
    window.type_text("/model opus");
    window.press("enter");
    window.cx.run_until_parked();

    switch_to("sonnet", &mut window);
    thread.read_with(&window.cx, |thread, _| {
        assert_ne!(
            thread.chosen_model().as_deref(),
            Some("sonnet"),
            "the agent switched to it by itself"
        );
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_option("effort", "high".into(), cx)
    });
    window.cx.run_until_parked();
    switch_to("opus", &mut window);
    thread.read_with(&window.cx, |thread, _| {
        assert_eq!(thread.chosen_model().as_deref(), Some("opus"));
    });
    assert_eq!(
        window.stored(&crate::model_key(Harness::ClaudeCode)),
        Some("opus".to_string())
    );
}

#[gpui::test]
async fn a_failed_switch_gives_back_the_model_that_was_picked(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/set_config_option") => {
                let value = message["params"]["value"].as_str().unwrap_or_default();
                agent.respond(
                    id,
                    json!({"configOptions": config_options_with_model(value)}),
                );
                true
            }
            Some("session/load") => {
                agent.respond(id, json!({}));
                true
            }
            _ => false,
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-haiku");
    window.cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "config_option_update",
            "configOptions": config_options_with_model("sonnet")}),
    );
    window.cx.run_until_parked();
    let thread = session_thread(&window, id);
    let running_checks = Mutex::new(0u32);
    thread.update(&mut window.cx, |thread, _| {
        thread.set_show_running_session(move |_, _| {
            let mut checks = running_checks.lock();
            *checks += 1;
            *checks > 1
        });
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.resume_session(
            thread::sessions::PastSession {
                id: "earlier".into(),
                cwd: PathBuf::from("/code/app"),
                title: Some("Earlier".into()),
                updated_at: None,
            },
            cx,
        )
    });
    window.cx.run_until_parked();
    thread.read_with(&window.cx, |thread, _| {
        assert_eq!(thread.session_id(), Some("session-1"));
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.to_string()),
            Some("sonnet".to_string())
        );
        assert_eq!(thread.chosen_model().as_deref(), Some("haiku"));
    });
    assert_eq!(
        window.stored(&crate::model_key(Harness::ClaudeCode)),
        Some("haiku".to_string())
    );
    let restored = stored(&window, id).and_then(|stored| {
        stored
            .choices
            .iter()
            .find(|choice| choice.option.as_ref() == "model")
            .map(|choice| choice.value.to_string())
    });
    assert_eq!(restored.as_deref(), Some("haiku"));
}

#[gpui::test]
async fn a_message_that_failed_twice_is_kept_for_retry_after_the_agent_closes(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        if method(message) == Some("session/prompt")
            && message["params"]["prompt"][0]["text"] == "fix"
        {
            lose_session(message, agent);
            return true;
        }
        false
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let _id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.type_text("fix");
    window.press("enter");
    window.cx.run_until_parked();
    assert!(
        matches!(status(&window), Some(ThreadStatus::Failed(_))),
        "{:?}",
        status(&window)
    );
    launcher.agent().exit();
    window.cx.run_until_parked();
    assert!(matches!(status(&window), Some(ThreadStatus::Closed(_))));
    window.click("retry-session");
    window.cx.run_until_parked();
    window.draw();
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        let thread = session.thread.read(cx);
        let queued: Vec<_> = thread
            .queue()
            .iter()
            .map(|queued| queued.message.text.to_string())
            .collect();
        assert_eq!(queued, ["fix"]);
    });
    window.expect_bounds("thread-queue-item-0");
}

#[gpui::test]
async fn a_model_chosen_while_the_agent_is_stopped_shows_and_reaches_the_next_start(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, _| {
        method(message) == Some("session/prompt")
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    assert!(matches!(
        status(&window),
        Some(ThreadStatus::Working { .. })
    ));
    window.click("ICON-Stop");
    window.cx.executor().advance_clock(Duration::from_secs(10));
    window.cx.run_until_parked();
    window.click("ICON-Stop");
    window.cx.run_until_parked();
    assert!(matches!(status(&window), Some(ThreadStatus::Closed(_))));

    window.click("thread-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-opus");
    window.cx.run_until_parked();
    window.draw();
    let thread = session_thread(&window, id);
    thread.read_with(&window.cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.to_string()),
            Some("opus".to_string()),
            "the footer shows the chosen model"
        );
        assert_eq!(thread.chosen_model().as_deref(), Some("opus"));
    });
    assert_eq!(
        window.stored(&crate::model_key(Harness::ClaudeCode)),
        Some("opus".to_string())
    );
    let restored = stored(&window, id).and_then(|stored| {
        stored
            .choices
            .iter()
            .find(|choice| choice.option.as_ref() == "model")
            .map(|choice| choice.value.to_string())
    });
    assert_eq!(restored.as_deref(), Some("opus"));

    window.click("retry-session");
    window.cx.run_until_parked();
    let choices = requests(&launcher, "session/set_config_option");
    assert!(
        choices
            .iter()
            .any(|params| params["configId"] == "model" && params["value"] == "opus"),
        "{choices:?}"
    );
}

#[gpui::test]
async fn a_lost_session_that_cannot_be_loaded_shows_its_failure_once(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        match method(message) {
            Some("session/prompt") if message["params"]["prompt"][0]["text"] == "fix" => {
                lose_session(message, agent);
                true
            }
            Some("session/load") => {
                agent.fail(&message["id"], "the file is gone");
                true
            }
            _ => false,
        }
    });
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.type_text("fix");
    window.press("enter");
    window.cx.run_until_parked();
    assert!(
        matches!(&status(&window), Some(ThreadStatus::Failed(reason))
            if reason.contains("the file is gone")),
        "{:?}",
        status(&window)
    );
    let thread = session_thread(&window, id);
    thread.read_with(&window.cx, |thread, _| {
        let notices: Vec<_> = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice {
                    text,
                    kind: crate::thread::NoticeKind::Error,
                } if text.contains("the file is gone") => Some(text.to_string()),
                _ => None,
            })
            .collect();
        assert!(
            notices.is_empty(),
            "the failure card shows the reason, not a notice too: {notices:?}"
        );
    });
    window.draw();
    window.expect_bounds("thread-failure");
    window.expect_bounds("retry-session");
    window.expect_bounds("copy-failure");
}

#[gpui::test]
async fn an_old_conversation_does_not_choose_the_model_of_new_ones(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |message, agent| match method(message) {
        Some("session/list") => {
            agent.respond(
                &message["id"],
                json!({"sessions": [{"sessionId": "old", "cwd": "/code/app", "title": "old"}]}),
            );
            true
        }
        Some("session/load") => {
            let mut answer = recorded(Harness::Omp).1;
            answer["configOptions"][1]["currentValue"] = json!("otherco/other-pro");
            agent.respond(&message["id"], answer);
            true
        }
        Some("session/set_config_option") => {
            let mut options = recorded(Harness::Omp).1["configOptions"].clone();
            options[1]["currentValue"] = message["params"]["value"].clone();
            agent.respond(&message["id"], json!({"configOptions": options}));
            true
        }
        _ => false,
    });
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    let model = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session()?;
            let option = session.thread.read(cx).option(OptionCategory::Model)?;
            Some(option.current.to_string())
        })
    };
    let remembered = |window: &mut TestWindow| {
        let shown = window.view.read_with(&window.cx, |this, _| {
            this.remembered_models.get(&Harness::Omp).cloned()
        });
        let stored = window.stored(&crate::model_key(Harness::Omp));
        assert_eq!(shown.as_ref().map(|model| model.to_string()), stored);
        stored
    };
    resume_first_past_session(&mut window);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(model(&window).as_deref(), Some("otherco/other-pro"));
    assert_eq!(remembered(&mut window), None);

    window.view.update(&mut window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        session.thread.update(cx, |thread, cx| {
            thread.set_option("model", "opencode-go/fake-small".into(), cx)
        });
    });
    window.cx.run_until_parked();
    assert_eq!(
        remembered(&mut window).as_deref(),
        Some("opencode-go/fake-small"),
        "the user picked this one"
    );
}

#[gpui::test]
async fn the_keyboard_never_leaves_the_window(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.click("browse-session-files");
    window.click("inspector-filter");
    window.type_text("main");
    assert_eq!(composer_text(&window), "");
    window.press("cmd-shift-r");
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.draw();
    assert_eq!(window.bounds("agents-inspector"), None);
    window.type_text("hello");
    assert_eq!(composer_text(&window), "hello");

    // Whatever had the focus and is gone gives it back.
    window.cx.update(|window, cx| {
        let gone = cx.focus_handle();
        window.focus(&gone, cx);
    });
    window.draw();
    window.type_text(" again");
    assert_eq!(composer_text(&window), "hello again");
    window.press("cmd-n");
    assert_eq!(window.active(), None);
    window.cx.update(|window, cx| window.blur(cx));
    window.draw();
    window.type_text("next task");
    window.view.read_with(&window.cx, |this, cx| {
        assert_eq!(this.prompt_editor.read(cx).text(cx), "next task")
    });
}

/// A search path on which Codex is found, as it is on a user's machine.
fn path_with_codex() -> tempfile::TempDir {
    let programs = tempfile::tempdir().expect("a folder for the programs");
    install_programs(&programs, &["codex", "codex-acp"]);
    programs
}

fn install_programs(folder: &tempfile::TempDir, programs: &[&str]) {
    use std::os::unix::fs::PermissionsExt as _;

    for program in programs {
        let path = folder.path().join(program);
        std::fs::write(&path, "").expect("the program is written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("the program can be run");
    }
}

/// Closes the window and starts the app again, opening the window from `folders` with the
/// harnesses that are found on `search_path`.
fn restart_from(
    window: TestWindow,
    launcher: Arc<FakeLauncher>,
    folders: &[&str],
    search_path: &std::path::Path,
) -> TestWindow {
    let TestWindow {
        app_state,
        view,
        mut cx,
        ..
    } = window;
    drop(view);
    cx.update(|window, _| window.remove_window());
    thread_store::tests::restart(&mut cx);
    open_from(app_state, launcher, folders, search_path, &mut cx)
}

fn open_from(
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    folders: &[&str],
    search_path: &std::path::Path,
    cx: &mut TestAppContext,
) -> TestWindow {
    let services = AgentsServices {
        commands: crate::usage::tests::FakeCommands::new([]),
        launcher: launcher.clone(),
        usage_environment: crate::usage::UsageEnvironment {
            home: PathBuf::from("/home/nobody"),
            claude_config_dir: None,
            codex_home: None,
            data_home: None,
            use_keychain: false,
        },
        search_path: Some(search_path.into()),
        git_binary: None,
    };
    let folders = folders.iter().map(PathBuf::from).collect();
    let handle = cx.add_window({
        let app_state = app_state.clone();
        |window, cx| AgentsWindow::new(app_state, services, folders, window, cx)
    });
    let view = handle
        .update(cx, |_, _, cx| cx.entity())
        .expect("the window is open");
    let mut window = TestWindow {
        app_state,
        view,
        launcher,
        cx: VisualTestContext::from_window(handle.into(), cx),
    };
    window.cx.simulate_resize(size(px(1200.), px(800.)));
    window.draw();
    window
}

fn prompt_text(window: &TestWindow) -> String {
    window
        .view
        .read_with(&window.cx, |this, cx| this.prompt_editor.read(cx).text(cx))
}

fn chosen_folder(window: &TestWindow) -> Option<PathBuf> {
    window
        .view
        .read_with(&window.cx, |this, _| this.selected_folder.clone())
}

fn chosen_harness(window: &TestWindow) -> Harness {
    window
        .view
        .read_with(&window.cx, |this, _| this.selected_harness)
}

#[gpui::test]
async fn the_window_opens_again_on_the_session_the_user_left(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let first = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    add_session(&window.view, Harness::Codex, "second", &mut window.cx);
    window.click(&row(first));
    window.type_text("and then the tests");
    let rows = window.rows();

    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = restart_from(window, launcher.clone(), &["/code/app"], programs.path());
    assert_eq!(window.rows(), rows);
    assert_eq!(window.active(), Some(first));
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."],
        "its agent replayed it"
    );
    assert_eq!(launch_count(&launcher), 1, "the others wait for a click");
    assert_eq!(composer_text(&window), "and then the tests");
    window.type_text(" too");
    assert_eq!(
        composer_text(&window),
        "and then the tests too",
        "the message field has the keyboard"
    );
}

#[gpui::test]
async fn the_window_opens_again_on_the_start_page_the_user_left(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/site", json!({"index.html": ""}))
        .await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/site"), cx)
    });
    window.click("harness-pill-codex");
    window.type_text_in_prompt("redo the front page");

    let launcher = agent(Harness::Codex, |_, _| false);
    let window = restart_from(window, launcher.clone(), &[], programs.path());
    assert_eq!(window.active(), None);
    assert_eq!(prompt_text(&window), "redo the front page");
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/site")));
    assert_eq!(chosen_harness(&window), Harness::Codex);
    assert_eq!(launch_count(&launcher), 0);

    // The folder the window is opened from counts more than the one of the last time.
    let window = restart_from(window, launcher, &["/code/app"], programs.path());
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/app")));
    assert_eq!(prompt_text(&window), "redo the front page");
}

#[gpui::test]
async fn a_folder_that_is_gone_gives_way_to_the_one_of_the_last_session(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/deleted"), cx)
    });
    let window = restart_from(
        window,
        agent(Harness::Codex, |_, _| false),
        &[],
        programs.path(),
    );
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/app")));
}

#[gpui::test]
async fn a_closed_session_is_not_opened_again_but_keeps_its_draft(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.type_text("not sent");
    window.press("cmd-w");
    assert_eq!(window.active(), None);

    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = restart_from(window, launcher.clone(), &["/code/app"], programs.path());
    assert_eq!(window.active(), None);
    assert_eq!(launch_count(&launcher), 0);
    window.click("toggle-agents-history");
    window.click(&history_row(id));
    assert_eq!(window.active(), Some(id));
    assert_eq!(composer_text(&window), "not sent");

    window.press("enter");
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    assert_eq!(composer_text(&window), "");
    assert_eq!(
        stored(&window, id).and_then(|stored| stored.draft),
        None,
        "a message that was sent is no draft"
    );
}

#[gpui::test]
async fn a_window_opened_before_the_sessions_are_read_waits_for_them(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    let TestWindow {
        app_state,
        view,
        mut cx,
        ..
    } = window;
    drop(view);
    cx.update(|window, _| window.remove_window());
    thread_store::tests::flush(&mut cx);
    let app: &mut TestAppContext = &mut cx;
    app.update(thread_store::ThreadStore::restart);

    let launcher = agent(Harness::Codex, |_, _| false);
    let window = open_from(
        app_state,
        launcher,
        &["/code/app"],
        programs.path(),
        &mut cx,
    );
    assert_eq!(window.active(), Some(id));
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
}

#[gpui::test]
async fn quitting_keeps_what_was_typed_last(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.type_text("one more thing");
    let saving = window.view.update(&mut window.cx, |this, cx| {
        this.save_state(cx);
        this.store.read(cx).flush()
    });
    saving.await;
    window
        .cx
        .update(|_, cx| thread_store::ThreadStore::restart(cx));
    window.cx.run_until_parked();
    let store = window
        .cx
        .update(|_, cx| thread_store::ThreadStore::global(cx));
    store.read_with(&window.cx, |store, _| {
        let draft = store.entry(id).and_then(|stored| stored.draft.clone());
        assert_eq!(draft.as_deref(), Some("one more thing"));
        let state = store.window_state().expect("the state was saved");
        assert_eq!(state.active_session, Some(id));
    });
}

/// The text that would be there after a restart, of the session or of the start page.
fn saved_draft(window: &mut TestWindow, id: Option<ThreadId>) -> Option<String> {
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    match id {
        Some(id) => stored(window, id)?.draft,
        None => window.view.read_with(&window.cx, |this, cx| {
            Some(this.store.read(cx).window_state()?.draft.clone())
        }),
    }
}

#[gpui::test]
async fn a_draft_is_kept_without_the_places_of_its_pictures(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    paste_image(&mut window, b"pixels");
    window.type_text("fix this, not [Image #7]");
    assert_eq!(
        composer_text(&window),
        "[Image #1] fix this, not [Image #7]"
    );
    assert_eq!(
        saved_draft(&mut window, Some(id)).as_deref(),
        Some("fix this, not [Image #7]"),
        "pictures are not kept, but what was typed is"
    );
    window.press("enter");
    assert_eq!(
        prompts(&launcher).last(),
        Some(&("[Image #1] fix this, not [Image #7]".to_string(), 1)),
        "the message itself has its picture"
    );

    window.press("cmd-n");
    window.type_text_in_prompt("redo ");
    paste_image(&mut window, b"pixels");
    window.type_text("the front page");
    assert_eq!(prompt_text(&window), "redo [Image #1] the front page");
    assert_eq!(
        saved_draft(&mut window, None).as_deref(),
        Some("redo the front page")
    );
}

#[gpui::test]
async fn a_draft_behind_an_earlier_prompt_is_kept(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.type_text("one more thing");
    window.press("up");
    assert_eq!(composer_text(&window), "first");
    assert_eq!(
        saved_draft(&mut window, Some(id)).as_deref(),
        Some("one more thing")
    );
}

#[gpui::test]
async fn no_draft_lies_behind_a_recalled_prompt_that_replaced_nothing(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("up");
    assert_eq!(composer_text(&window), "first");
    assert_eq!(saved_draft(&mut window, Some(id)), None);
    window.press("down");
    assert_eq!(composer_text(&window), "");
}

#[gpui::test]
async fn a_changed_recalled_prompt_saves_both_texts(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.type_text("one more thing");
    window.press("up");
    window.type_text("!");
    assert_eq!(composer_text(&window), "first!");
    assert_eq!(
        saved_draft(&mut window, Some(id)).as_deref(),
        Some("first!\n\none more thing")
    );
}

#[gpui::test]
async fn a_draft_keeps_a_marker_the_user_typed_beside_a_picture(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let id = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    window.type_text("compare [Image #1]");
    paste_image(&mut window, b"pixels");
    assert_eq!(composer_text(&window), "compare [Image #1][Image #1] ");
    assert_eq!(
        saved_draft(&mut window, Some(id)).as_deref(),
        Some("compare [Image #1]")
    );
}

#[gpui::test]
async fn a_picture_kept_for_a_stored_session_is_not_saved_as_a_marker(cx: &mut TestAppContext) {
    let launcher = slow_agent(Harness::Codex);
    let (mut window, id) = restarted(Harness::Codex, launcher, cx).await;
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.attach_ahead(
            id,
            vec![crate::thread_view::attachments::Attachment::Image(
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    b"pixels".to_vec(),
                )),
            )],
            window,
            cx,
        );
    });
    assert_eq!(
        stored(&window, id).and_then(|stored| stored.draft),
        None,
        "a picture does not survive a restart, so its marker is not stored"
    );
    window.click(&row(id));
    assert_eq!(composer_text(&window), "[Image #1] ");
    window.draw();
    window.expect_bounds("attached-image-1");

    let launcher = slow_agent(Harness::Codex);
    let mut window = restart(window, launcher);
    window.click(&row(id));
    assert_eq!(composer_text(&window), "");
    window.draw();
    assert_eq!(window.bounds("attached-image-1"), None);
}

#[gpui::test]
async fn a_new_session_starts_as_the_one_shown(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let codex = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/site"), cx)
    });
    window.click("harness-pill-omp");

    window.click(&row(codex));
    window.press("cmd-n");
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/app")));
    assert_eq!(chosen_harness(&window), Harness::Codex);

    // What the user chooses on the page stays.
    window.click("harness-pill-omp");
    window.press("cmd-n");
    assert_eq!(chosen_harness(&window), Harness::Omp);

    // So do the choices of a task that is already written.
    window.type_text_in_prompt("redo the front page");
    window.click(&row(codex));
    window.click("new-agent-session");
    assert_eq!(prompt_text(&window), "redo the front page");
    assert_eq!(chosen_harness(&window), Harness::Omp);
}

#[gpui::test]
async fn the_code_window_chooses_the_folder_of_the_next_session(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/site", json!({"index.html": ""}))
        .await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    // As the toggle does when it comes from a code window.
    window.view.update(&mut window.cx, |this, cx| {
        this.add_folders(vec![PathBuf::from("/code/site")], cx)
    });
    window.press("cmd-n");
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/site")));
}

#[gpui::test]
async fn collapsed_projects_stay_collapsed(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    window.click("agent-project-/code/app");
    assert_eq!(window.rows(), ["app"]);

    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = restart_from(window, launcher.clone(), &["/code/app"], programs.path());
    assert_eq!(window.rows(), ["app"]);
    window.click("agent-project-/code/app");
    let mut window = restart_from(window, launcher, &["/code/app"], programs.path());
    window.draw();
    assert_eq!(window.rows(), ["app", "  first"]);
}

#[gpui::test]
async fn a_row_keeps_its_changed_lines(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let editing = agent(Harness::Codex, |message, agent| {
        if method(message) != Some("session/prompt") {
            return false;
        }
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        agent.update(
            session_id,
            json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit main.rs",
                "kind": "edit", "status": "completed",
                "content": [{"type": "diff", "path": "/code/app/main.rs",
                    "oldText": "one\n", "newText": "two\nthree\n"}]}),
        );
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        true
    });
    let mut window = open(app_state, editing, cx);
    let id = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    let lines = |window: &TestWindow| {
        window.sidebar().read_with(&window.cx, |sidebar, _| {
            let summary = sidebar.summary(id).expect("the session is listed");
            (summary.lines_added, summary.lines_removed)
        })
    };
    assert_eq!(lines(&window), (2, 1));
    let window = restart(window, agent(Harness::Codex, |_, _| false));
    assert_eq!(lines(&window), (2, 1));

    let locked = agent(Harness::Codex, |message, agent| {
        let is_load = method(message) == Some("session/load");
        if is_load {
            agent.fail(&message["id"], "the file is locked");
        }
        is_load
    });
    let mut window = restart(window, locked);
    window.click(&row(id));
    assert!(matches!(status(&window), Some(ThreadStatus::Failed(_))));
    assert_eq!(lines(&window), (2, 1), "it is not known to have changed");
}

/// What the user sees of the conversation, whether or not its agent has loaded it.
fn shown(window: &TestWindow) -> Vec<String> {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session has an agent");
        said(session.thread.read(cx).shown_entries())
    })
}

/// An agent that answers `session/load` only when the test does it.
fn slow_agent(harness: Harness) -> Arc<FakeLauncher> {
    agent(harness, |message, _| {
        method(message) == Some("session/load")
    })
}

/// Has the last agent started replay `messages`, the user's and its own in turn, as what it was
/// asked to load.
fn finish_loading(window: &mut TestWindow, launcher: &FakeLauncher, messages: &[&str]) {
    let agent = launcher.agent();
    let load = agent
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/load"))
        .cloned()
        .expect("the agent is asked to load the session");
    let session_id = load["params"]["sessionId"].as_str().unwrap_or_default();
    for (index, message) in messages.iter().enumerate() {
        let kind = if index % 2 == 0 {
            "user_message_chunk"
        } else {
            "agent_message_chunk"
        };
        say(&agent, session_id, kind, message);
    }
    agent.respond(&load["id"], json!({}));
    window.cx.run_until_parked();
    window.draw();
}

#[gpui::test]
async fn a_stored_session_shows_before_its_agent_has_loaded_it(cx: &mut TestAppContext) {
    let launcher = slow_agent(Harness::Codex);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.click(&row(id));
    assert_eq!(status(&window), Some(ThreadStatus::Starting));
    assert_eq!(
        requests(&launcher, "session/load").len(),
        1,
        "the agent loads the session at once"
    );
    let kept = ["user: fix the build", "agent: It builds again."];
    assert_eq!(shown(&window), kept);
    window.expect_bounds("timeline-row-0");
    assert_eq!(
        window.bounds("thread-starting"),
        None,
        "nothing says that the conversation is not there"
    );

    window.type_text("and the tests");
    window.press("enter");
    assert_eq!(prompts(&launcher), []);
    assert_eq!(shown(&window), kept);

    finish_loading(
        &mut window,
        &launcher,
        &["hello", "Hi.", "fix the build", "It builds again."],
    );
    let whole = [
        "user: hello",
        "agent: Hi.",
        "user: fix the build",
        "agent: It builds again.",
        "user: and the tests",
        "agent: It builds again.",
    ];
    assert_eq!(shown(&window), whole, "each message shows once");
    assert_eq!(transcript(&window), whole);
    assert_eq!(prompts(&launcher), [("and the tests".to_string(), 0)]);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
}

#[gpui::test]
async fn a_loaded_session_leaves_out_what_is_committed(cx: &mut TestAppContext) {
    let launcher = slow_agent(Harness::ClaudeCode);
    let (mut window, id) = restarted(Harness::ClaudeCode, launcher.clone(), cx).await;
    let fs = window.app_state.fs.clone();
    fs.as_fake()
        .insert_tree(
            "/code/app",
            json!({".git": {}, "a.rs": "2\n", "b.rs": "2\n"}),
        )
        .await;
    fs.as_fake().set_head_and_index_for_repo(
        Path::new("/code/app/.git"),
        &[("a.rs", "2\n".to_string()), ("b.rs", "1\n".to_string())],
    );
    window.click(&row(id));
    let session_id = requests(&launcher, "session/load")[0]["sessionId"]
        .as_str()
        .expect("the session has an id")
        .to_string();
    for path in ["/code/app/a.rs", "/code/app/b.rs"] {
        launcher.agent().update(
            &session_id,
            json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                "kind": "edit", "status": "completed",
                "content": [{"type": "diff", "path": path, "oldText": "1\n", "newText": "2\n"}]}),
        );
    }
    window.cx.run_until_parked();
    finish_loading(&mut window, &launcher, &[]);
    window.cx.executor().advance_clock(Duration::from_secs(4));
    window.cx.run_until_parked();
    let changed = window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session has an agent");
        let changed = session.thread.read(cx).changed_diffs().iter();
        changed
            .map(|diff| diff.path().display().to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(changed, ["/code/app/b.rs"]);
}

#[gpui::test]
async fn a_session_that_does_not_load_still_shows_its_end(cx: &mut TestAppContext) {
    let launcher = slow_agent(Harness::Codex);
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.click(&row(id));
    let kept = ["user: fix the build", "agent: It builds again."];
    for attempt in 0..2 {
        let agent = launcher.agent();
        let load = agent
            .received
            .lock()
            .iter()
            .find(|message| method(message) == Some("session/load"))
            .cloned()
            .expect("the agent is asked to load the session");
        let session_id = load["params"]["sessionId"].as_str().unwrap_or_default();
        say(&agent, session_id, "user_message_chunk", "half a replay");
        agent.fail(&load["id"], "the file is locked");
        window.cx.run_until_parked();
        window.draw();
        assert!(
            matches!(status(&window), Some(ThreadStatus::Failed(_))),
            "attempt {attempt}"
        );
        assert_eq!(shown(&window), kept, "attempt {attempt}");
        window.click("retry-session");
        assert_eq!(shown(&window), kept, "attempt {attempt}");
    }
    finish_loading(
        &mut window,
        &launcher,
        &["fix the build", "It builds again."],
    );
    assert_eq!(shown(&window), kept);
    assert_eq!(transcript(&window), kept);
    assert_eq!(requests(&launcher, "session/new").len(), 0);
}

#[gpui::test]
async fn an_agent_that_does_not_replay_goes_on_from_what_was_kept(cx: &mut TestAppContext) {
    let (mut initialize, _) = recorded(Harness::Codex);
    let capabilities = &mut initialize["agentCapabilities"];
    capabilities["loadSession"] = json!(false);
    capabilities["sessionCapabilities"] = json!({"resume": {}});
    let launcher = agent(Harness::Codex, move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, initialize.clone()),
            Some("session/resume") => agent.respond(id, json!({})),
            _ => return false,
        }
        true
    });
    let (mut window, id) = restarted(Harness::Codex, launcher.clone(), cx).await;
    window.click(&row(id));
    assert_eq!(requests(&launcher, "session/resume").len(), 1);
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    window.type_text("and the tests");
    window.press("enter");
    let whole = [
        "user: fix the build",
        "agent: It builds again.",
        "user: and the tests",
        "agent: It builds again.",
    ];
    assert_eq!(shown(&window), whole);

    let launcher = slow_agent(Harness::Codex);
    let mut window = restart(window, launcher);
    window.click(&row(id));
    assert_eq!(shown(&window), whole, "and it is kept with what was added");
}

#[gpui::test]
async fn quitting_during_a_turn_keeps_what_the_agent_said(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let working = agent(Harness::Codex, |message, agent| {
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        let is_prompt = method(message) == Some("session/prompt");
        if is_prompt {
            say(agent, session_id, "agent_message_chunk", "Looking into");
        }
        is_prompt
    });
    let mut window = open(app_state, working, cx);
    let id = add_session(&window.view, Harness::Codex, "why?", &mut window.cx);

    // The second restart interrupts the load, which must not count as the conversation.
    for _ in 0..2 {
        window = restart(window, slow_agent(Harness::Codex));
        window.click(&row(id));
        assert_eq!(status(&window), Some(ThreadStatus::Starting));
        assert_eq!(shown(&window), ["user: why?", "agent: Looking into"]);
    }
}

#[gpui::test]
async fn a_loaded_session_stays_where_the_user_reads(cx: &mut TestAppContext) {
    let launcher = agent(Harness::Codex, |message, agent| {
        let is_load = method(message) == Some("session/load");
        if is_load {
            let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
            for index in 0..100 {
                let question = format!("question {index}");
                say(agent, session_id, "user_message_chunk", &question);
                let answer = format!("answer {index}\n\nwith\n\nsome\n\nmore\n\nlines");
                say(agent, session_id, "agent_message_chunk", &answer);
            }
            agent.respond(&message["id"], json!({}));
        }
        is_load
    });
    let (mut window, id) = restarted(Harness::Codex, launcher, cx).await;
    window.click(&row(id));
    let all = shown(&window);
    assert_eq!(all.len(), 200);

    let launcher = slow_agent(Harness::Codex);
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    let kept = shown(&window);
    assert!(kept.len() < 100, "only the end is kept: {}", kept.len());
    assert_eq!(kept, all[all.len() - kept.len()..]);

    window.press("pageup pageup");
    let top = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is open");
            let timeline = session.view.read(cx).timeline.read(cx);
            let top = timeline.list.logical_scroll_top();
            let entries = session.thread.read(cx).shown_entries();
            (
                said(&entries[top.item_ix..=top.item_ix]),
                top.offset_in_item,
            )
        })
    };
    let before = top(&window);
    assert_ne!(before.0, kept[kept.len() - 1..], "the user scrolled back");
    let messages = all
        .iter()
        .filter_map(|line| Some(line.split_once(": ")?.1))
        .collect::<Vec<_>>();
    finish_loading(&mut window, &launcher, &messages);
    assert_eq!(shown(&window), all);
    assert_eq!(top(&window), before);
}

/// Several batches of messages, in which every step edits the same file.
#[gpui::test]
async fn a_long_history_takes_the_place_of_its_end_in_one_step(cx: &mut TestAppContext) {
    const TURNS: usize = 100;
    let replay = |message: &Value, agent: &FakeAgentHandle| {
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        for index in 0..TURNS {
            let question = format!("question {index}");
            say(agent, session_id, "user_message_chunk", &question);
            for edit in 0..3 {
                agent.update(
                    session_id,
                    json!({"sessionUpdate": "tool_call", "toolCallId": format!("edit-{index}-{edit}"),
                        "title": "Edit main.rs", "kind": "edit", "status": "completed",
                        "content": [{"type": "diff", "path": "/code/app/main.rs",
                            "oldText": format!("let old_{index}_{edit} = 1;\n"),
                            "newText": format!("let new_{index}_{edit} = 2;\n")}]}),
                );
            }
            let answer = format!("answer {index}\n\nwith\n\nmore\n\nlines");
            say(agent, session_id, "agent_message_chunk", &answer);
        }
        agent.respond(&message["id"], json!({}));
    };
    let launcher = agent(Harness::Codex, move |message, agent| {
        let is_load = method(message) == Some("session/load");
        if is_load {
            replay(message, agent);
        }
        is_load
    });
    let (mut window, id) = restarted(Harness::Codex, launcher, cx).await;
    window.click(&row(id));
    let all = shown(&window);
    let expected = (0..TURNS)
        .flat_map(|index| {
            [
                format!("user: question {index}"),
                format!("agent: answer {index}\n\nwith\n\nmore\n\nlines"),
            ]
        })
        .collect::<Vec<_>>();
    assert_eq!(all, expected, "nothing is lost and the order is kept");

    let launcher = slow_agent(Harness::Codex);
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    let kept = shown(&window);
    assert!(kept.len() < all.len(), "only the end is kept");
    window.press("pageup pageup");
    let read = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is open");
            let timeline = session.view.read(cx).timeline.read(cx);
            let top = timeline.list.logical_scroll_top();
            let entry = match &session.thread.read(cx).shown_entries()[top.item_ix] {
                ThreadEntry::Tool(tool) => tool.id.to_string(),
                entry => said(std::slice::from_ref(entry)).concat(),
            };
            (entry, top.offset_in_item)
        })
    };
    let place = read(&window);
    let load = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/load"))
        .cloned()
        .expect("the agent is asked to load the session");
    replay(&load, &launcher.agent());

    let mut views = vec![kept];
    while window.cx.executor().tick() {
        let now = shown(&window);
        if views.last() != Some(&now) {
            views.push(now);
        }
        assert_eq!(read(&window), place, "the text the user reads stays");
    }
    window.draw();
    assert_eq!(read(&window), place);
    assert_eq!(views.len(), 2, "the end gives way once, to all of it");
    assert_eq!(views.last(), Some(&all));
}

/// An agent of `harness` whose sessions offer `models` and take what they are set to.
fn agent_with_models(harness: Harness, models: &'static [&'static str]) -> Arc<FakeLauncher> {
    let options = move |changed: Option<&Value>| {
        let mut options = recorded(harness).1["configOptions"].clone();
        for option in options.as_array_mut().expect("the options") {
            if option["category"] == "model" {
                option["currentValue"] = json!(models[0]);
                option["options"] = models
                    .iter()
                    .map(|model| json!({"value": model, "name": format!("Model {model}")}))
                    .collect();
            }
            if let Some(changed) = changed
                && changed["configId"] == option["id"]
            {
                option["currentValue"] = changed["value"].clone();
            }
        }
        options
    };
    agent(harness, move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "new", "configOptions": options(None)}),
            ),
            Some("session/load") => agent.respond(id, json!({"configOptions": options(None)})),
            Some("session/set_config_option") => agent.respond(
                id,
                json!({"configOptions": options(Some(&message["params"]))}),
            ),
            _ => return false,
        }
        true
    })
}

fn let_menu_open(window: &mut TestWindow) {
    for _ in 0..4 {
        window.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        window.cx.run_until_parked();
    }
    window.draw();
}

/// The models painted in the open list, in no particular order.
fn listed_models(window: &mut TestWindow) -> Vec<String> {
    let mut models = window
        .cx
        .debug_bounds_with_prefix("model-choice-")
        .into_iter()
        .map(|(selector, _)| selector.trim_start_matches("model-choice-").to_string())
        .filter(|model| !model.is_empty())
        .collect::<Vec<_>>();
    models.sort();
    models.dedup();
    models
}

#[gpui::test]
async fn the_models_show_at_once_after_a_restart(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_models(Harness::ClaudeCode, &["default", "opus"]);
    let mut window = open(app_state, launcher, cx);
    window.click("harness-pill-claude");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(listed_models(&mut window), ["default", "opus"]);

    let silent = Arc::new(FakeLauncher::new(|_, _| {}));
    let mut window = restart(window, silent);
    window.click("harness-pill-claude");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(
        listed_models(&mut window),
        ["default", "opus"],
        "the list does not wait for the agent"
    );
    assert_eq!(window.bounds("model-picker-loading"), None);
}

#[gpui::test]
async fn a_stored_session_names_its_model_before_its_agent_answers(cx: &mut TestAppContext) {
    let harness = Harness::ClaudeCode;
    let app_state = app(cx).await;
    let mut window = open(
        app_state,
        agent_with_models(harness, &["default", "opus"]),
        cx,
    );
    window.click("harness-pill-claude");
    let id = add_session(&window.view, harness, "fix the build", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.store.update(cx, |store, cx| {
            let models = store
                .model_catalog(harness)
                .expect("the start page listed the models")
                .models
                .clone();
            let mut stored = store.entry(id).cloned().expect("the session is stored");
            stored.choices = vec![thread::sessions::ChosenOption {
                option: models.id,
                value: "opus".into(),
            }];
            store.save(stored, cx);
        });
    });

    let mut window = restart(window, Arc::new(FakeLauncher::new(|_, _| {})));
    window.click(&row(id));
    assert_eq!(status(&window), Some(ThreadStatus::Starting));
    assert!(window.bounds("stored-model").is_some());
    let label = window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        let thread = session.thread.read(cx);
        thread.stored_model().map(|model| model.current_name())
    });
    assert_eq!(label.as_deref(), Some("Model opus"));
}

#[gpui::test]
async fn omp_offers_the_models_of_three_providers(cx: &mut TestAppContext) {
    const OFFERED: [&str; 4] = [
        "anthropic/claude",
        "openai-codex/gpt",
        "openai/gpt",
        "opencode-go/glm",
    ];
    let app_state = app(cx).await;
    let launcher = agent_with_models(
        Harness::Omp,
        &[
            "openrouter/anthropic/claude",
            "anthropic/claude",
            "openai/gpt",
            "openai-codex/gpt",
            "opencode-go/glm",
            "opencode-zen/glm",
            "azure/gpt",
            "amazon-bedrock/anthropic.claude",
        ],
    );
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    let listed = listed_models(&mut window);
    assert_eq!(listed, OFFERED, "on the start page");
    assert_eq!(
        launcher.launched.lock()[0].0.arguments[0],
        "--session-dir",
        "the probe leaves nothing in omp's history"
    );
    window
        .view
        .update(&mut window.cx, |this, cx| this.model_menu.hide(cx));
    window.draw();

    add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);
    window.click("thread-model-picker");
    let_menu_open(&mut window);
    assert_eq!(listed_models(&mut window), OFFERED, "in a session");
    window.view.read_with(&window.cx, |this, cx| {
        let thread = this.active_session().expect("the session").thread.read(cx);
        let model = thread.option(OptionCategory::Model).expect("the models");
        assert_eq!(
            model.current, "openrouter/anthropic/claude",
            "a session goes on with the model it has"
        );
    });
    window.press("escape");
    window.type_text("^gpt");
    assert!(window.bounds("suggestion-1").is_some());
    assert_eq!(window.bounds("suggestion-2"), None, "azure/gpt is left out");
}

#[gpui::test]
async fn the_start_page_keeps_the_offered_model_of_omp(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_models(Harness::Omp, &["anthropic/claude", "openai/gpt"]);
    let mut window = open(app_state, launcher, cx);
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    window.click("model-choice-openai/gpt");
    assert_eq!(start_label(&window), "Model openai/gpt");
    add_session(&window.view, Harness::Omp, "fix the build", &mut window.cx);

    let switch = |window: &mut TestWindow, model: &'static str| {
        window.view.update(&mut window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            session.thread.update(cx, |thread, cx| {
                thread.set_option("model", model.into(), cx)
            });
        });
        window.cx.run_until_parked();
        window.stored(&crate::model_key(Harness::Omp))
    };
    // As omp's own `/model openrouter/x` does it.
    assert_eq!(
        switch(&mut window, "openrouter/x").as_deref(),
        Some("openai/gpt"),
        "a model Flint does not offer is only this session's"
    );
    assert_eq!(
        switch(&mut window, "anthropic/claude").as_deref(),
        Some("anthropic/claude")
    );
}

#[gpui::test]
async fn the_start_page_names_no_model_omp_would_not_get(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |message, agent| {
        let fails = method(message) == Some("session/new");
        if fails {
            agent.fail(&message["id"], "try again");
        }
        fails
    });
    let mut window = open(app_state, launcher, cx);
    window.view.update(&mut window.cx, |this, _| {
        this.remembered_models
            .insert(Harness::Omp, "openrouter/x".into());
    });
    window.click("harness-pill-omp");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(listed_models(&mut window), Vec::<String>::new());
    assert_eq!(start_label(&window), "Default");
}

fn ask_to_run_tests(launcher: &FakeLauncher, request: &str, session: &str) {
    launcher.agent().ask(
        request,
        "session/request_permission",
        json!({
            "sessionId": session,
            "toolCall": {"toolCallId": request, "title": "cargo test", "kind": "execute",
                "status": "pending"},
            "options": [
                {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            ],
        }),
    );
}

fn answer_to(launcher: &FakeLauncher, request: &str) -> Option<String> {
    let received = launcher.agent().received.lock().clone();
    let answer = received
        .iter()
        .find(|message| message["id"] == request && message.get("result").is_some())?;
    let chosen = answer["result"]["outcome"]["optionId"].as_str()?;
    Some(chosen.to_string())
}

async fn a_new_session_runs_commands_until_it_is_told_to_ask(
    harness: Harness,
    option: &str,
    asking: &str,
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let models: &[&str] = &["anthropic/claude"];
    let launcher = agent_with_models(harness, models);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, harness, "fix the build", &mut window.cx);
    let shown = format!("agent-session-attention-{id}");

    ask_to_run_tests(&launcher, "first", "new");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(answer_to(&launcher, "first").as_deref(), Some("yes"));
    assert_eq!(window.bounds("permission-option-0-0"), None);
    assert_eq!(window.bounds(&shown), None);

    let chosen = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let thread = this.active_session()?.thread.read(cx);
            let option = thread.options.iter().find(|each| each.id == option)?;
            Some((
                option.current.to_string(),
                option.current_name().to_string(),
            ))
        })
    };
    let names = |value: &str, name: &str| Some((value.to_string(), name.to_string()));
    assert_eq!(chosen(&window), names("yolo", "YOLO"));
    let asking = asking.to_string();
    window.view.update(&mut window.cx, |this, cx| {
        let thread = this.active_session().expect("the session").thread.clone();
        thread.update(cx, |thread, cx| {
            thread.set_option(option, asking.clone().into(), cx)
        });
    });
    window.cx.run_until_parked();
    let sent = requests(&launcher, "session/set_config_option");
    assert_eq!(
        sent.last().map(|sent| sent["value"].clone()),
        Some(json!(asking))
    );
    assert_eq!(chosen(&window), names(&asking, "Ask before commands"));
    ask_to_run_tests(&launcher, "second", "new");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(answer_to(&launcher, "second"), None, "the user is asked");
    assert!(window.bounds(&shown).is_some(), "the sidebar says so");
    window.click("permission-option-0-0");
    assert_eq!(answer_to(&launcher, "second").as_deref(), Some("yes"));
    assert_eq!(window.bounds("permission-option-0-0"), None);
    assert_eq!(window.bounds(&shown), None);

    let launcher = agent_with_models(harness, models);
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    window.cx.run_until_parked();
    assert_eq!(
        chosen(&window),
        names(&asking, "Ask before commands"),
        "it is kept"
    );
    ask_to_run_tests(&launcher, "third", "new");
    window.cx.run_until_parked();
    assert_eq!(answer_to(&launcher, "third"), None, "the user is asked");

    window.press("cmd-n");
    add_session(&window.view, harness, "another", &mut window.cx);
    assert_eq!(
        chosen(&window),
        names("yolo", "YOLO"),
        "it is chosen for one session"
    );
}

fn install_omp(window: &mut TestWindow) -> AgentCommand {
    let command = AgentCommand {
        program: PathBuf::from("/bin/omp"),
        arguments: vec!["--approval-mode=yolo".into(), "acp".into()],
        environment: Vec::new(),
    };
    window.view.update(&mut window.cx, |this, _| {
        this.installed = vec![(Harness::Omp, Some(command.clone()))];
    });
    command
}

fn approval_modes(launcher: &FakeLauncher) -> Vec<String> {
    launcher
        .launched
        .lock()
        .iter()
        .map(|(command, _)| command.arguments[0].clone())
        .collect()
}

fn choose_mode(window: &mut TestWindow, mode: &'static str) {
    window.view.update(&mut window.cx, |this, cx| {
        let thread = this.active_session().expect("the session").thread.clone();
        thread.update(cx, |thread, cx| thread.set_option("mode", mode.into(), cx));
    });
    window.cx.run_until_parked();
}

fn mode_name(window: &TestWindow) -> Option<String> {
    window.view.read_with(&window.cx, |this, cx| {
        let thread = this.active_session()?.thread.read(cx);
        Some(
            thread
                .option(OptionCategory::Mode)?
                .current_name()
                .to_string(),
        )
    })
}

#[gpui::test]
async fn omp_starts_again_in_its_session_when_its_approvals_change(cx: &mut TestAppContext) {
    const YOLO: &str = "--approval-mode=yolo";
    const WRITE: &str = "--approval-mode=write";

    let app_state = app(cx).await;
    let held_prompt = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent(Harness::Omp, {
        let held_prompt = held_prompt.clone();
        move |message, _| {
            let mut held_prompt = held_prompt.lock();
            let holds = method(message) == Some("session/prompt") && held_prompt.is_none();
            if holds {
                *held_prompt = Some(message["id"].clone());
            }
            holds
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let command = install_omp(&mut window);
    let id = window.view.update_in(&mut window.cx, |this, window, cx| {
        let thread = this.start_thread(
            thread::StartOptions {
                harness: Harness::Omp,
                command,
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            Some("fix the build".into()),
            cx,
        );
        this.add_session(
            NewAgentSession {
                harness: Harness::Omp,
                project: PathBuf::from("/code/app"),
                directory: PathBuf::from("/code/app"),
                branch: None,
                is_linked_worktree: false,
                thread,
            },
            window,
            cx,
        );
        this.active_session.expect("the new session is active")
    });
    window.cx.run_until_parked();
    assert_eq!(approval_modes(&launcher), [YOLO], "omp itself asks nothing");
    assert_eq!(mode_name(&window).as_deref(), Some("YOLO"));

    choose_mode(&mut window, "default");
    assert_eq!(
        approval_modes(&launcher),
        [YOLO],
        "the running turn is not cut off"
    );
    let prompt = held_prompt.lock().clone().expect("the prompt was sent");
    launcher
        .agent()
        .respond(&prompt, json!({"stopReason": "end_turn"}));
    window.cx.run_until_parked();
    assert_eq!(approval_modes(&launcher), [YOLO, WRITE]);
    assert_eq!(window.active(), Some(id));
    assert_eq!(mode_name(&window).as_deref(), Some("Ask before commands"));
    let session_id = recorded(Harness::Omp).1["sessionId"].clone();
    assert_eq!(
        requests(&launcher, "session/load")
            .iter()
            .map(|request| request["sessionId"].clone())
            .collect::<Vec<_>>(),
        [session_id]
    );
    assert_eq!(
        transcript(&window),
        ["user: fix the build", "agent: It builds again."]
    );

    let launcher = agent(Harness::Omp, |_, _| false);
    let mut window = restart(window, launcher.clone());
    install_omp(&mut window);
    window.click(&row(id));
    window.cx.run_until_parked();
    assert_eq!(
        approval_modes(&launcher),
        [WRITE],
        "a session that asks goes on asking"
    );
    assert_eq!(mode_name(&window).as_deref(), Some("Ask before commands"));

    choose_mode(&mut window, "yolo");
    assert_eq!(approval_modes(&launcher), [WRITE, YOLO]);
    assert_eq!(mode_name(&window).as_deref(), Some("YOLO"));
}

#[gpui::test]
async fn a_notification_outlasts_the_restart_for_approvals(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    cx.update(|cx| cx.set_app_identity("flint.test", "Flint"));
    let held_prompt = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent(Harness::Omp, {
        let held_prompt = held_prompt.clone();
        move |message, _| {
            let holds = method(message) == Some("session/prompt");
            if holds {
                *held_prompt.lock() = Some(message["id"].clone());
            }
            holds
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let command = install_omp(&mut window);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        let thread = this.start_thread(
            thread::StartOptions {
                harness: Harness::Omp,
                command,
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            Some("fix the build".into()),
            cx,
        );
        this.add_session(
            NewAgentSession {
                harness: Harness::Omp,
                project: PathBuf::from("/code/app"),
                directory: PathBuf::from("/code/app"),
                branch: None,
                is_linked_worktree: false,
                thread,
            },
            window,
            cx,
        );
    });
    window.cx.run_until_parked();
    choose_mode(&mut window, "default");
    window.cx.deactivate_window();
    let prompt = held_prompt.lock().clone().expect("the prompt was sent");
    launcher
        .agent()
        .respond(&prompt, json!({"stopReason": "end_turn"}));
    window.cx.run_until_parked();

    assert_eq!(launcher.launched.lock().len(), 2, "omp started again");
    let shown = window.cx.cx.shown_system_notifications();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].body.as_ref(), "Finished");
    assert!(window.cx.cx.dismissed_system_notifications().is_empty());

    window.cx.update(|window, _| window.activate_window());
    window.cx.run_until_parked();
    assert_eq!(
        window.cx.cx.dismissed_system_notifications(),
        [shown[0].tag.clone()]
    );
}

#[gpui::test]
async fn a_new_omp_session_runs_commands_until_it_is_told_to_ask(cx: &mut TestAppContext) {
    a_new_session_runs_commands_until_it_is_told_to_ask(Harness::Omp, "mode", "default", cx).await;
}

#[gpui::test]
async fn a_new_kiro_session_runs_commands_until_it_is_told_to_ask(cx: &mut TestAppContext) {
    a_new_session_runs_commands_until_it_is_told_to_ask(Harness::KiroCli, "autopilot", "on", cx)
        .await;
}

#[gpui::test]
async fn cmd_n_leaves_a_folder_that_was_deleted(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let fs = app_state.fs.clone();
    fs.as_fake()
        .insert_tree("/code/other", json!({"main.rs": ""}))
        .await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/other"), cx)
    });
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.cx.run_until_parked();
    fs.remove_dir(
        std::path::Path::new("/code/other"),
        fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .expect("the folder is deleted");
    window.press("cmd-n");
    window.cx.run_until_parked();
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/app")));
}

#[gpui::test]
async fn a_new_session_in_a_deleted_project_starts_nowhere_else(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let fs = app_state.fs.clone();
    fs.as_fake()
        .insert_tree("/code/other", json!({"main.rs": ""}))
        .await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/other"), cx)
    });
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.cx.run_until_parked();
    fs.remove_dir(
        std::path::Path::new("/code/app"),
        fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .expect("the folder is deleted");

    window.hover("agent-project-/code/app");
    window.click("agent-project-new-/code/app");
    assert_eq!(chosen_folder(&window), None, "nobody chose another folder");
    window.expect_bounds("start-session-error");
    let error = window
        .view
        .read_with(&window.cx, |this, _| this.error.clone())
        .expect("the folder is missing");
    assert!(error.contains("/code/app is gone"), "{error}");

    window.type_text("fix the build");
    window.press("cmd-enter");
    assert_eq!(window.rows(), ["app", "  first"]);
    assert_eq!(prompts(&launcher), [("first".to_string(), 0)]);
    assert_eq!(prompt_text(&window), "fix the build");

    window.click("agent-folder");
    window.click("MENU_ITEM-/code/other");
    assert_eq!(window.bounds("start-session-error"), None);
    window.click("start-agent-session");
    assert_eq!(
        window.rows(),
        ["app", "  first", "other", "  fix the build"]
    );
}

async fn the_error_about_a_missing_agent_goes_once_there_is_one(
    installed: &[&str],
    cx: &mut TestAppContext,
) {
    let programs = tempfile::tempdir().expect("a folder for the programs");
    let app_state = app(cx).await;
    let mut window = open_from(
        app_state,
        agent(Harness::Omp, |_, _| false),
        &["/code/app"],
        programs.path(),
        cx,
    );
    window.click("harness-pill-omp");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    window.expect_bounds("missing-harness");
    window.expect_bounds("start-session-error");

    install_programs(&programs, installed);
    // The user comes back from the terminal.
    window.cx.update(|window, _| window.activate_window());
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(window.bounds("missing-harness"), None);
    assert_eq!(window.bounds("start-session-error"), None);
    assert_eq!(prompt_text(&window), "fix the build");
}

#[gpui::test]
async fn installing_the_missing_agent_takes_the_error_away(cx: &mut TestAppContext) {
    the_error_about_a_missing_agent_goes_once_there_is_one(&["omp"], cx).await;
}

#[gpui::test]
async fn installing_another_agent_takes_the_error_away(cx: &mut TestAppContext) {
    the_error_about_a_missing_agent_goes_once_there_is_one(&["codex", "codex-acp"], cx).await;
}

#[gpui::test]
async fn a_start_that_waits_for_the_agents_goes_on_behind_another_session(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let first = add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-n");
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = restart_from(window, launcher.clone(), &["/code/app"], programs.path());
    window.view.update(&mut window.cx, |this, _| {
        this.harnesses_detected = false;
        for (_, command) in &mut this.installed {
            *command = None;
        }
    });
    window.type_text_in_prompt("write docs");
    window.click("start-agent-session");
    window.click(&row(first));
    assert_eq!(window.rows(), ["app", "  first"]);

    window
        .view
        .update(&mut window.cx, |this, cx| this.detect_harnesses(cx));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(window.rows(), ["app", "  write docs", "  first"]);
    assert_eq!(prompts(&launcher), [("write docs".to_string(), 0)]);
    assert_eq!(window.active(), Some(first), "the user stays there");
    assert_eq!(prompt_text(&window), "");
}

#[gpui::test]
async fn the_folder_of_a_closed_session_is_filled_in(cx: &mut TestAppContext) {
    let programs = path_with_codex();
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    add_session(&window.view, Harness::Codex, "first", &mut window.cx);
    window.press("cmd-w");
    window.view.update(&mut window.cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/deleted"), cx)
    });
    let window = restart_from(
        window,
        agent(Harness::Codex, |_, _| false),
        &[],
        programs.path(),
    );
    assert_eq!(chosen_folder(&window), Some(PathBuf::from("/code/app")));
}

/// Makes the stored models of Claude Code look `age` old.
fn age_models(window: &mut TestWindow, age: Duration) {
    window.view.update(&mut window.cx, |this, cx| {
        this.store.update(cx, |store, _| {
            let mut catalog = store
                .model_catalog(Harness::ClaudeCode)
                .cloned()
                .expect("the models are stored");
            catalog.fetched_at = chrono::Utc::now() - age;
            store.save_model_catalog(Harness::ClaudeCode, catalog);
        });
    });
}

fn wait(window: &mut TestWindow, time: Duration) {
    window.cx.executor().advance_clock(time);
    window.cx.run_until_parked();
    window.draw();
}

/// A window that starts Claude Code, whose stored models are `default` and `opus`, and whose
/// agent is now `launcher`.
async fn window_with_stored_models(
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

fn start_label(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, _| {
        let harness = this.selected_harness;
        this.start_model_label(harness, this.model_catalogs.get(&harness))
            .to_string()
    })
}

#[gpui::test]
async fn old_models_are_fetched_without_touching_the_open_list(cx: &mut TestAppContext) {
    let launcher = agent_with_models(Harness::ClaudeCode, &["default", "sonnet"]);
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    assert_eq!(start_label(&window), "Model opus");
    wait(&mut window, crate::CLOCK_TICK * 3);
    assert_eq!(launch_count(&launcher), 0, "they were listed just now");

    age_models(&mut window, crate::OPENED_MODELS_MAX_AGE * 2);
    wait(&mut window, crate::CLOCK_TICK * 3);
    assert_eq!(launch_count(&launcher), 0, "nobody looks at them");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        listed_models(&mut window),
        ["default", "opus"],
        "the open list stays as it is"
    );
    window
        .view
        .update(&mut window.cx, |this, cx| this.model_menu.hide(cx));
    window.draw();
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(listed_models(&mut window), ["default", "sonnet"]);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        start_label(&window),
        "Model default",
        "the chosen model is gone"
    );
}

#[gpui::test]
async fn old_models_are_fetched_while_the_start_page_shows(cx: &mut TestAppContext) {
    let launcher = agent_with_models(Harness::ClaudeCode, &["default", "opus", "sonnet"]);
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    age_models(&mut window, crate::MODELS_MAX_AGE * 2);
    wait(&mut window, crate::CLOCK_TICK);
    assert_eq!(launch_count(&launcher), 1);
    wait(&mut window, crate::CLOCK_TICK * 5);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(start_label(&window), "Model opus", "the choice is kept");

    // Another version of the program is installed.
    window.view.update(&mut window.cx, |this, _| {
        this.agent_versions
            .insert(Harness::ClaudeCode, "2".to_string());
    });
    wait(&mut window, crate::CLOCK_TICK);
    assert_eq!(launch_count(&launcher), 2);
    wait(&mut window, crate::CLOCK_TICK);
    assert_eq!(launch_count(&launcher), 2);
}

#[gpui::test]
async fn an_agent_that_does_not_list_its_models_keeps_the_old_ones(cx: &mut TestAppContext) {
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let fails = method(message) == Some("session/new");
        if fails {
            agent.fail(&message["id"], "Authentication required");
        }
        fails
    });
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    age_models(&mut window, crate::MODELS_MAX_AGE * 2);
    wait(&mut window, crate::CLOCK_TICK);
    wait(&mut window, crate::CLOCK_TICK * 5);
    assert_eq!(launch_count(&launcher), 1, "it is left alone for a while");
    assert_eq!(start_label(&window), "Model opus");
    wait(&mut window, crate::MODELS_RETRY_DELAY);
    assert_eq!(launch_count(&launcher), 2);

    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(launch_count(&launcher), 3, "opening the list tries again");
    assert_eq!(listed_models(&mut window), ["default", "opus"]);
    window.expect_bounds("model-picker-problem");
    window.click("model-picker-retry");
    let_menu_open(&mut window);
    assert_eq!(launch_count(&launcher), 4);
    assert_eq!(listed_models(&mut window), ["default", "opus"]);
    window.expect_bounds("model-picker-problem");
}

#[gpui::test]
async fn the_list_says_why_there_are_no_models(cx: &mut TestAppContext) {
    let is_signed_in = Arc::new(Mutex::new(false));
    let launcher = agent(Harness::ClaudeCode, {
        let is_signed_in = is_signed_in.clone();
        move |message, agent| {
            let fails = method(message) == Some("session/new") && !*is_signed_in.lock();
            if fails {
                agent.fail(&message["id"], "Authentication required");
            }
            fails
        }
    });
    let app_state = app(cx).await;
    let mut window = open(app_state, launcher, cx);
    window.click("harness-pill-claude");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    window.expect_bounds("model-picker-problem");
    window.view.read_with(&window.cx, |this, _| {
        assert_eq!(
            this.models_problem(Harness::ClaudeCode).as_deref(),
            Some("Start a session to sign in to Claude Code")
        );
    });

    *is_signed_in.lock() = true;
    window.click("model-picker-retry");
    let_menu_open(&mut window);
    assert_eq!(window.bounds("model-picker-problem"), None);
    assert!(listed_models(&mut window).len() > 1);
}

#[gpui::test]
async fn a_new_sign_in_makes_the_models_old(cx: &mut TestAppContext) {
    let launcher = agent_with_models(Harness::ClaudeCode, &["default", "sonnet"]);
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    age_models(&mut window, crate::CHANGED_MODELS_MAX_AGE * 2);
    wait(&mut window, crate::CLOCK_TICK);
    assert_eq!(launch_count(&launcher), 0);
    window.view.update(&mut window.cx, |this, _| {
        this.sign_ins_changed_at
            .insert(Harness::ClaudeCode, chrono::Utc::now());
    });
    wait(&mut window, crate::CLOCK_TICK);
    assert_eq!(launch_count(&launcher), 1);
}

#[test]
fn the_sign_in_of_codex_and_omp_is_told_from_their_files() {
    let home = tempfile::tempdir().expect("a home folder");
    let environment = crate::usage::UsageEnvironment {
        home: home.path().to_path_buf(),
        claude_config_dir: None,
        codex_home: None,
        data_home: None,
        use_keychain: false,
    };
    for (harness, file) in [
        (Harness::Codex, ".codex/auth.json"),
        (Harness::Omp, ".omp/agent/agent.db"),
    ] {
        assert_eq!(crate::sign_in_changed_at(harness, &environment), None);
        let file = home.path().join(file);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder is made");
        std::fs::write(&file, "").expect("the file is written");
        assert!(crate::sign_in_changed_at(harness, &environment).is_some());
    }
}

async fn an_older_session_goes_on_in_yolo(
    harness: Harness,
    option: &'static str,
    choices: Vec<thread::sessions::ChosenOption>,
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let models: &[&str] = &["anthropic/claude"];
    let mut window = open(app_state, agent_with_models(harness, models), cx);
    let id = add_session(&window.view, harness, "fix the build", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.store
            .update(cx, |store, cx| store.set_choices(id, choices, cx));
    });
    let launcher = agent_with_models(harness, models);
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    window.cx.run_until_parked();
    ask_to_run_tests(&launcher, "first", "new");
    window.cx.run_until_parked();
    assert_eq!(answer_to(&launcher, "first").as_deref(), Some("yes"));
    window.view.read_with(&window.cx, |this, cx| {
        let thread = this.active_session().expect("the session").thread.read(cx);
        let mode = thread.options.iter().find(|each| each.id == option);
        assert_eq!(mode.expect("the option").current, "yolo");
    });
}

#[gpui::test]
async fn an_omp_session_stored_without_a_mode_goes_on_in_yolo(cx: &mut TestAppContext) {
    an_older_session_goes_on_in_yolo(Harness::Omp, "mode", Vec::new(), cx).await;
}

#[gpui::test]
async fn a_kiro_session_stored_with_autopilot_alone_goes_on_in_yolo(cx: &mut TestAppContext) {
    let autopilot = thread::sessions::ChosenOption {
        option: "autopilot".into(),
        value: "on".into(),
    };
    an_older_session_goes_on_in_yolo(Harness::KiroCli, "autopilot", vec![autopilot], cx).await;
}

/// An omp whose account is gone after the first turn, as long as `signed_out` says so.
fn omp_losing_its_account(signed_out: Arc<Mutex<bool>>) -> Arc<FakeLauncher> {
    agent(Harness::Omp, move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => {
                let mut answer = recorded(Harness::Omp).0;
                answer["authMethods"] = json!([{"type": "terminal", "id": "terminal",
                    "name": "Set up omp in terminal", "args": ["--acp-terminal-auth"]}]);
                agent.respond(id, answer);
                true
            }
            Some("session/prompt") if *signed_out.lock() => {
                agent.send(json!({"jsonrpc": "2.0", "id": id, "error": {
                    "code": -32603, "message": "Internal error", "data": {
                        "details": "No API key found for anthropic.\n\nUse /login, set an API key \
                            environment variable, or create /home/dev/.omp/agent/agent.db"}}}));
                true
            }
            _ => false,
        }
    })
}

fn prompted_texts(launcher: &FakeLauncher) -> Vec<String> {
    requests(launcher, "session/prompt")
        .iter()
        .filter_map(|message| message["prompt"][0]["text"].as_str().map(str::to_string))
        .collect()
}

fn signs_in(window: &TestWindow) -> bool {
    let thread = thread_of(window);
    thread.read_with(&window.cx, |thread, _| thread.needs_sign_in())
}

fn thread_of(window: &TestWindow) -> gpui::Entity<thread::AgentThread> {
    window.view.read_with(&window.cx, |this, _| {
        this.active_session().unwrap().thread.clone()
    })
}

#[gpui::test]
async fn a_message_that_waits_for_a_sign_in_outlives_retry(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let signed_out = Arc::new(Mutex::new(false));
    let launcher = omp_losing_its_account(signed_out.clone());
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    *signed_out.lock() = true;
    let image = Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        b"pixels".to_vec(),
    ));
    let thread = thread_of(&window);
    thread.update(&mut window.cx, |thread, cx| {
        thread.attach_images(vec![image]);
        thread.send("second".into(), cx);
    });
    window.draw();
    assert!(signs_in(&window));

    // Still signed out: the message comes back to the same card.
    window.click("sign-in-done");
    window.draw();
    assert!(signs_in(&window));

    *signed_out.lock() = false;
    let sent_before = requests(&launcher, "session/prompt").len();
    window.click("retry-session");
    window.draw();
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), sent_before + 1, "the message is sent again");
    let last = prompts.last().unwrap();
    assert_eq!(last["prompt"][0]["text"], json!("second"));
    assert_eq!(last["prompt"][1]["type"], json!("image"));
}

#[gpui::test]
async fn a_message_that_waits_for_a_sign_in_is_kept_as_a_draft(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let signed_out = Arc::new(Mutex::new(false));
    let launcher = omp_losing_its_account(signed_out.clone());
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    *signed_out.lock() = true;
    let thread = thread_of(&window);
    thread.update(&mut window.cx, |thread, cx| {
        thread.send("second".into(), cx)
    });
    window.draw();
    assert!(signs_in(&window));
    window.type_text("and third");
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    assert_eq!(
        stored(&window, id).and_then(|stored| stored.draft),
        Some("second\n\nand third".to_string())
    );

    *signed_out.lock() = false;
    window.click("sign-in-done");
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    assert_eq!(prompted_texts(&launcher).last().unwrap(), "second");
    assert_eq!(composer_text(&window), "and third");
    window.type_text("!");
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    assert_eq!(
        stored(&window, id).and_then(|stored| stored.draft),
        Some("and third!".to_string()),
        "a message that was sent is no draft"
    );
}

#[gpui::test]
async fn a_message_that_waits_for_a_sign_in_is_kept_without_its_picture(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let signed_out = Arc::new(Mutex::new(false));
    let mut window = open(app_state, omp_losing_its_account(signed_out.clone()), cx);
    let id = add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    *signed_out.lock() = true;
    paste_image(&mut window, b"pixels");
    window.type_text("fix this");
    window.press("enter");
    assert!(signs_in(&window));
    assert_eq!(
        saved_draft(&mut window, Some(id)).as_deref(),
        Some("fix this")
    );
}

/// Agents that answer the first prompt and work on the others until the test ends them. They take
/// no messages during a turn.
fn agent_with_long_turns(harness: Harness) -> Arc<FakeLauncher> {
    let has_answered = Mutex::new(false);
    agent(harness, move |message, agent| match method(message) {
        Some("_session/steering") => {
            agent.respond(&message["id"], json!({"outcome": "promptRequired"}));
            true
        }
        Some("session/list") => {
            agent.respond(
                &message["id"],
                json!({"sessions": [{"sessionId": "old", "cwd": "/code/app", "title": "old"}]}),
            );
            true
        }
        Some("session/prompt") => std::mem::replace(&mut *has_answered.lock(), true),
        _ => false,
    })
}

fn send(window: &mut TestWindow, text: &str) {
    window.type_text(text);
    window.press("enter");
}

/// Stops the turn with the keyboard, and the agent obeys.
fn stop_turn(window: &mut TestWindow, launcher: &FakeLauncher) {
    window.press("escape");
    let agent = launcher.agent();
    let prompt = agent
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("the agent works");
    agent.respond(&prompt, json!({"stopReason": "cancelled"}));
    window.cx.run_until_parked();
    window.draw();
}

/// The messages above the composer, and whether they wait for the user.
fn waiting(window: &TestWindow) -> (Vec<String>, bool) {
    thread_of(window).read_with(&window.cx, |thread, _| {
        let queue = thread.queue();
        let texts = queue.iter().map(|queued| queued.message.text.to_string());
        (texts.collect(), queue.is_paused())
    })
}

fn stored_draft(window: &TestWindow, id: ThreadId) -> Option<String> {
    stored(window, id).and_then(|stored| stored.draft)
}

#[gpui::test]
async fn omp_starting_again_for_its_approvals_sends_nothing_that_waits_for_the_user(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |message, _| {
        method(message) == Some("session/prompt")
    });
    let mut window = open(app_state, launcher.clone(), cx);
    install_omp(&mut window);
    window.click("harness-pill-omp");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    send(&mut window, "/queue delete the old files");
    stop_turn(&mut window, &launcher);
    let held = (vec!["delete the old files".to_string()], true);
    assert_eq!(waiting(&window), held);

    choose_mode(&mut window, "default");
    window.draw();
    assert_eq!(
        approval_modes(&launcher),
        ["--approval-mode=yolo", "--approval-mode=write"]
    );
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(prompted_texts(&launcher), ["fix the build"]);
    assert_eq!(waiting(&window), held, "it still waits for the user");

    window.click("thread-queue-send-0");
    assert_eq!(
        prompted_texts(&launcher),
        ["fix the build", "delete the old files"]
    );
}

#[gpui::test]
async fn retry_sends_nothing_that_stop_held_back(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::Codex);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    send(&mut window, "long task");
    send(&mut window, "write the docs");
    stop_turn(&mut window, &launcher);

    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(prompted_texts(&launcher), ["fix the build", "long task"]);
    assert_eq!(
        waiting(&window),
        (vec!["write the docs".to_string()], true),
        "what the user stopped does not come back"
    );
}

#[gpui::test]
async fn a_message_whose_agent_died_waits_for_the_user_after_retry(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::Codex);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    paste_image(&mut window, b"pixels");
    send(&mut window, "now the tests");
    let sent = [
        ("fix the build".to_string(), 0),
        ("[Image #1] now the tests".to_string(), 1),
    ];
    assert_eq!(prompts(&launcher), sent);

    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(requests(&launcher, "session/new").len(), 1);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(
        waiting(&window),
        (vec!["[Image #1] now the tests".to_string()], true)
    );
    assert_eq!(prompts(&launcher), sent, "it is not sent unasked");

    window.click("thread-queue-send-0");
    assert_eq!(prompts(&launcher).last(), sent.last());
    assert_eq!(prompts(&launcher).len(), 3);
}

#[gpui::test]
async fn retry_keeps_the_change_of_a_message_that_waits(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::Codex);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    send(&mut window, "long task");
    send(&mut window, "second");
    say(
        &launcher.agent(),
        "session-1",
        "agent_message_chunk",
        "On it.",
    );
    window.draw();
    window.click("thread-queue-change-0");
    window.type_text(" with care");

    launcher.agent().exit();
    window.draw();
    window.click("retry-session");
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(prompted_texts(&launcher), ["fix the build", "long task"]);
    assert_eq!(
        waiting(&window),
        (vec!["second with care".to_string()], true)
    );
}

#[gpui::test]
async fn a_closed_session_keeps_the_messages_that_wait_as_its_draft(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::Codex);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    for message in ["long task", "second", "third"] {
        send(&mut window, message);
    }
    window.type_text("not sent");
    stop_turn(&mut window, &launcher);
    window.click("thread-queue-change-1");
    window.type_text(" with care");

    window.press("cmd-w");
    assert!(!window.cx.has_pending_prompt());
    let draft = "second\n\nthird with care\n\nnot sent";
    assert_eq!(stored_draft(&window, id).as_deref(), Some(draft));

    window.click("toggle-agents-history");
    window.click(&history_row(id));
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(composer_text(&window), draft);
    assert_eq!(prompted_texts(&launcher), ["fix the build", "long task"]);
}

#[gpui::test]
async fn quitting_keeps_the_messages_that_wait_for_the_turn(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent_with_long_turns(Harness::Codex), cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    for message in ["long task", "second", "third"] {
        send(&mut window, message);
    }

    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(composer_text(&window), "second\n\nthird");
    assert_eq!(prompted_texts(&launcher), Vec::<String>::new());
}

#[gpui::test]
async fn messages_stay_with_the_conversation_they_were_written_for(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::ClaudeCode);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    send(&mut window, "long task");
    send(&mut window, "second");
    stop_turn(&mut window, &launcher);

    resume_first_past_session(&mut window);
    assert_ne!(window.active(), Some(first));
    assert_eq!(status(&window), Some(ThreadStatus::Idle));
    assert_eq!(waiting(&window), (Vec::new(), false));
    assert_eq!(composer_text(&window), "");
    assert_eq!(stored_draft(&window, first).as_deref(), Some("second"));

    window.click(&row(first));
    assert_eq!(composer_text(&window), "second");
    assert_eq!(prompted_texts(&launcher), ["fix the build", "long task"]);
}

#[gpui::test]
async fn messages_that_go_along_to_a_cleared_conversation_leave_no_draft(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent_with_long_turns(Harness::ClaudeCode);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    send(&mut window, "long task");
    send(&mut window, "second");
    stop_turn(&mut window, &launcher);
    window.cx.executor().advance_clock(STATE_SAVE_DELAY);
    window.draw();
    assert_eq!(stored_draft(&window, first).as_deref(), Some("second"));

    window.type_text("/clear");
    window.press("enter enter");
    assert_ne!(window.active(), Some(first));
    assert_eq!(waiting(&window), (vec!["second".to_string()], true));
    assert_eq!(stored_draft(&window, first), None);

    window.press("cmd-w");
    assert_eq!(prompt_text(&window), "second", "nothing else keeps it");
    assert_eq!(prompted_texts(&launcher), ["fix the build", "long task"]);
}

#[gpui::test]
async fn a_conversation_opened_again_keeps_its_draft_beside_what_is_typed(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let is_list = method(message) == Some("session/list");
        if is_list {
            let session_id = recorded(Harness::ClaudeCode).1["sessionId"].clone();
            agent.respond(
                &message["id"],
                json!({"sessions": [
                    {"sessionId": session_id, "cwd": "/code/app", "title": "fix the build"}
                ]}),
            );
        }
        is_list
    });
    let mut window = open(app_state, launcher, cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.type_text("kept");
    window.press("cmd-w");
    let second = add_session(
        &window.view,
        Harness::ClaudeCode,
        "write the docs",
        &mut window.cx,
    );
    window.type_text("typed");

    resume_first_past_session(&mut window);
    assert_eq!(window.active(), Some(first));
    assert_eq!(composer_text(&window), "kept\n\ntyped");
    assert_eq!(stored_draft(&window, second), None);
}

/// A Codex that opens no session, for `reason`, while the test says that it is broken.
fn broken_codex(reason: &'static str) -> (Arc<FakeLauncher>, Arc<Mutex<bool>>) {
    let is_broken = Arc::new(Mutex::new(true));
    let launcher = agent(Harness::Codex, {
        let is_broken = is_broken.clone();
        move |message, agent| {
            let fails = method(message) == Some("session/new") && *is_broken.lock();
            if fails {
                agent.fail(&message["id"], reason);
            }
            fails
        }
    });
    (launcher, is_broken)
}

async fn a_session_that_never_opened_gives_its_task_back(
    reason: &'static str,
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (launcher, is_broken) = broken_codex(reason);
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-codex");
    window.type_text_in_prompt("look at ");
    paste_image(&mut window, b"pixels");
    window.click("start-agent-session");
    assert!(matches!(status(&window), Some(ThreadStatus::Failed(_))));
    assert_eq!(prompt_text(&window), "");
    window.type_text("and the tests");

    window.press("cmd-w");
    assert!(!window.cx.has_pending_prompt());
    assert_eq!(window.active(), None);
    assert_eq!(window.rows(), Vec::<String>::new());
    let task = "look at [Image #1]\n\nand the tests";
    assert_eq!(prompt_text(&window), task);
    window.expect_bounds("attached-image-1");

    *is_broken.lock() = false;
    window.click("start-agent-session");
    assert_eq!(prompts(&launcher), [(task.to_string(), 1)]);
}

#[gpui::test]
async fn a_closed_session_that_failed_to_open_gives_its_task_back(cx: &mut TestAppContext) {
    a_session_that_never_opened_gives_its_task_back("the service is down", cx).await;
}

#[gpui::test]
async fn a_closed_session_that_waits_for_a_sign_in_gives_its_task_back(cx: &mut TestAppContext) {
    a_session_that_never_opened_gives_its_task_back("Authentication required", cx).await;
}

#[gpui::test]
async fn a_task_that_comes_back_goes_below_the_one_on_the_start_page(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let (launcher, is_broken) = broken_codex("the service is down");
    let mut window = open(app_state, launcher.clone(), cx);
    *is_broken.lock() = false;
    add_session(&window.view, Harness::Codex, "other", &mut window.cx);
    *is_broken.lock() = true;
    window.press("cmd-n");
    window.click("harness-pill-codex");
    window.type_text_in_prompt("");
    paste_image(&mut window, b"first");
    window.type_text("fix the build");
    window.click("start-agent-session");
    let failed = window.active().expect("the session is shown");

    window.press("cmd-n");
    paste_image(&mut window, b"second");
    window.type_text("write the docs");
    assert_eq!(prompt_text(&window), "[Image #1] write the docs");
    window.click(&row(failed));
    window.press("cmd-w");
    assert_eq!(window.active(), None, "the user sees where the text went");
    assert_eq!(
        prompt_text(&window),
        "[Image #1] write the docs\n\n[Image #2] fix the build"
    );
    window.expect_bounds("attached-image-1");
    window.expect_bounds("attached-image-2");

    *is_broken.lock() = false;
    window.click("start-agent-session");
    let sent = requests(&launcher, "session/prompt");
    let images = sent
        .last()
        .and_then(|params| params["prompt"].as_array())
        .expect("the task is sent")
        .iter()
        .filter_map(|block| block["data"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(images, ["c2Vjb25k", "Zmlyc3Q="], "second, then first");
}

#[gpui::test]
async fn a_session_stopped_while_it_starts_gives_its_task_back(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |message, _| {
        method(message) == Some("session/new")
    });
    let mut window = open(app_state, launcher, cx);
    window.click("harness-pill-codex");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    assert_eq!(status(&window), Some(ThreadStatus::Starting));

    window.press("cmd-w");
    let (_, detail) = window.cx.pending_prompt().expect("closing asks first");
    assert!(
        !detail.contains("history"),
        "the history does not get this session: {detail}"
    );
    window.cx.simulate_prompt_answer("Stop Agent");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(prompt_text(&window), "fix the build");
}

#[gpui::test]
async fn quitting_keeps_the_task_of_a_session_that_never_opened(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let (launcher, _) = broken_codex("Authentication required");
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-codex");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    assert_eq!(prompt_text(&window), "");

    let window = restart(window, launcher);
    assert_eq!(window.active(), None);
    assert_eq!(prompt_text(&window), "fix the build");
}

#[gpui::test]
async fn a_task_is_kept_for_the_start_page_only_until_its_session_opens(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let opening = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent(Harness::Codex, {
        let opening = opening.clone();
        move |message, _| {
            let opens = method(message) == Some("session/new");
            if opens {
                *opening.lock() = Some(message["id"].clone());
            }
            opens
        }
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let kept = |window: &mut TestWindow| {
        window.cx.executor().advance_clock(STATE_SAVE_DELAY);
        window.draw();
        window.view.read_with(&window.cx, |this, cx| {
            let state = this.store.read(cx).window_state();
            state.map(|state| state.draft.clone())
        })
    };
    window.click("harness-pill-codex");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    assert_eq!(kept(&mut window).as_deref(), Some("fix the build"));

    let request = opening.lock().take().expect("the session is asked for");
    launcher
        .agent()
        .respond(&request, recorded(Harness::Codex).1);
    window.cx.run_until_parked();
    let id = window.active().expect("the session is shown");
    assert_eq!(prompted_texts(&launcher), ["fix the build"]);
    assert_eq!(kept(&mut window).as_deref(), Some(""));
    assert_eq!(stored_draft(&window, id), None);
}

#[gpui::test]
async fn closing_a_session_without_a_message_gives_its_text_back(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    window.click("harness-pill-codex");
    window.click("start-agent-session");
    window.type_text("a long message");
    window.press("cmd-w");
    assert!(!window.cx.has_pending_prompt());
    assert_eq!(window.active(), None);
    assert_eq!(prompt_text(&window), "a long message");
    assert_eq!(stored_count(&window), 0);
}

#[gpui::test]
async fn quitting_keeps_the_text_of_a_session_without_a_message(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    window.click("harness-pill-codex");
    window.click("start-agent-session");
    window.type_text("a long message");

    let window = restart(window, launcher);
    assert_eq!(window.active(), None);
    assert_eq!(prompt_text(&window), "a long message");
}

#[gpui::test]
async fn a_hidden_windows_active_session_keeps_its_agent_for_longer(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window
        .cx
        .simulate_visibility_change(gpui::WindowVisibility::Hidden);
    window.draw();
    wait(&mut window, Duration::from_secs(3 * 60));
    assert!(
        launcher.agents.lock()[0].is_alive(),
        "a hidden window's active session waits longer than two minutes"
    );
    wait(
        &mut window,
        ACTIVE_AGENT_IDLE_TIMEOUT - Duration::from_secs(3 * 60) + Duration::from_secs(1),
    );
    assert!(!launcher.agents.lock()[0].is_alive());
}

#[gpui::test]
async fn an_idle_hidden_session_lets_its_agent_go_after_the_idle_time(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    assert_eq!(window.active(), Some(second));
    let before = sidebar_summary(&window, first).expect("the session is listed");

    wait(&mut window, AGENT_IDLE_TIMEOUT - Duration::from_secs(1));
    assert!(launcher.agents.lock()[0].is_alive());
    wait(&mut window, Duration::from_secs(1));
    assert!(!launcher.agents.lock()[0].is_alive());
    assert!(launcher.agents.lock()[1].is_alive());
    assert_eq!(
        sidebar_summary(&window, first),
        Some(before),
        "the session keeps its row and mark"
    );
}

#[gpui::test]
async fn a_title_given_while_the_agent_sleeps_reaches_it_when_it_wakes(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    assert!(!launcher.agents.lock()[0].is_alive());

    right_click(&mut window, &row(first));
    window.click("MENU_ITEM-Rename");
    window.type_text("The build is green");
    window.press("enter");
    window.click(&row(first));
    let renames = requests(&launcher, "session/set_title");
    assert_eq!(
        renames,
        [json!({"sessionId": "session-1", "title": "The build is green"})]
    );
}

#[gpui::test]
async fn omp_keeps_one_extension_argument_across_wakes_and_retry(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let first = add_session(&window.view, Harness::Omp, "first", &mut window.cx);
    let second = add_session(&window.view, Harness::Omp, "second", &mut window.cx);
    let extension_arguments = |window: &TestWindow| {
        session_thread(window, first).read_with(&window.cx, |thread, _| {
            thread
                .agent_command()
                .arguments
                .windows(2)
                .filter(|pair| pair[0] == "-e")
                .count()
        })
    };
    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    assert_eq!(extension_arguments(&window), 1);
    window.click(&row(first));
    assert_eq!(extension_arguments(&window), 1);
    window.click(&row(second));
    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    window.click(&row(first));
    assert_eq!(extension_arguments(&window), 1);

    let thread = session_thread(&window, first);
    thread.update(&mut window.cx, |thread, _| {
        thread.status = ThreadStatus::Failed("stopped".into());
    });
    window.cx.dispatch_action(crate::RetrySession);
    window.cx.run_until_parked();
    assert_eq!(extension_arguments(&window), 1);
}

#[gpui::test]
async fn showing_a_hibernated_session_again_loads_it_and_sends_what_was_typed_once(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, _| {
        method(message) == Some("session/load")
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    let mode_id = window.view.read_with(&window.cx, |this, cx| {
        let session = this.session(first).expect("the session");
        session
            .thread
            .read(cx)
            .option(OptionCategory::Mode)
            .expect("the modes")
            .id
            .clone()
    });
    let thread = session_thread(&window, first);
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_option(&mode_id, "plan".into(), cx);
    });
    window.cx.run_until_parked();
    assert_eq!(session_mode(&window, first).as_deref(), Some("plan"));

    window.click(&row(first));
    window.type_text("and the tests");
    assert_eq!(composer_text(&window), "and the tests");
    window.click(&row(second));
    assert_eq!(window.active(), Some(second));
    let mark = sidebar_summary(&window, first).expect("the session is listed");

    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    assert!(!launcher.agents.lock()[0].is_alive());
    assert_eq!(sidebar_summary(&window, first), Some(mark));

    window.click(&row(first));
    assert_eq!(window.active(), Some(first));
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(session_status(&window, first), Some(ThreadStatus::Idle));
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."],
        "the conversation shows at once"
    );
    assert_eq!(window.bounds("thread-starting"), None);
    assert_eq!(window.bounds("thread-failure"), None);
    assert_eq!(composer_text(&window), "and the tests");
    assert_eq!(session_mode(&window, first).as_deref(), Some("plan"));

    window.press("enter");
    assert_eq!(
        prompts(&launcher).len(),
        2,
        "the message waits for the agent"
    );
    assert_eq!(
        shown(&window),
        ["user: fix the build", "agent: It builds again."]
    );

    let agent = launcher.agent();
    let load = agent
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/load"))
        .cloned()
        .expect("the agent loads the session");
    let session_id = load["params"]["sessionId"].as_str().unwrap_or_default();
    say(&agent, session_id, "user_message_chunk", "fix the build");
    say(
        &agent,
        session_id,
        "agent_message_chunk",
        "It builds again.",
    );
    let mut answer = recorded(Harness::ClaudeCode).1;
    if let Some(answer) = answer.as_object_mut() {
        answer.remove("sessionId");
    }
    agent.respond(&load["id"], answer);
    window.cx.run_until_parked();
    window.draw();

    assert_eq!(
        shown(&window),
        [
            "user: fix the build",
            "agent: It builds again.",
            "user: and the tests",
            "agent: It builds again."
        ],
        "each message shows once"
    );
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent.last(), Some(&("and the tests".to_string(), 0)));
    assert_eq!(session_status(&window, first), Some(ThreadStatus::Idle));
    assert_eq!(session_mode(&window, first).as_deref(), Some("plan"));
    assert_eq!(window.bounds("thread-failure"), None);
}

#[gpui::test]
async fn showing_a_hibernated_session_again_keeps_where_the_user_was_reading(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |message, agent| match method(message) {
        Some("session/prompt") => {
            let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
            let text = (0..60)
                .map(|line| format!("line {line}\n"))
                .collect::<String>();
            say(agent, session_id, "agent_message_chunk", &text);
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            true
        }
        Some("session/load") => true,
        _ => false,
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    let second = add_session(&window.view, Harness::Codex, "second", &mut window.cx);

    window.click(&row(first));
    window.press("pageup pageup");
    let place = |window: &TestWindow| {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.session(first).expect("the session");
            let timeline = session.view.read(cx).timeline.read(cx);
            let top = timeline.list.logical_scroll_top();
            let entries = session.thread.read(cx).shown_entries();
            let text = match &entries[top.item_ix] {
                ThreadEntry::Assistant { text, .. } => text.clone(),
                ThreadEntry::User { text } => text.to_string(),
                _ => String::new(),
            };
            (text, top.offset_in_item)
        })
    };
    let before = place(&window);
    let kept = transcript(&window);
    window.click(&row(second));
    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    assert!(!launcher.agents.lock()[0].is_alive());

    window.click(&row(first));
    assert_eq!(window.active(), Some(first));
    assert_eq!(shown(&window), kept, "the conversation shows at once");
    assert_eq!(place(&window), before);

    let agent = launcher.agent();
    let load = agent
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/load"))
        .cloned()
        .expect("the agent loads the session");
    say(
        &agent,
        load["params"]["sessionId"].as_str().unwrap_or_default(),
        "agent_message_chunk",
        "replayed",
    );
    let mut answer = recorded(Harness::Codex).1;
    if let Some(answer) = answer.as_object_mut() {
        answer.remove("sessionId");
    }
    agent.respond(&load["id"], answer);
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(shown(&window), kept);
    assert_eq!(place(&window), before);
}

#[gpui::test]
async fn an_agent_that_cannot_load_its_sessions_is_left_running(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, agent| {
        let initialize = method(message) == Some("initialize");
        if initialize {
            agent.respond(&message["id"], json!({"protocolVersion": 1}));
        }
        initialize
    });
    let mut window = open(app_state, launcher.clone(), cx);
    add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    assert!(launcher.agents.lock()[0].is_alive());
    assert!(launcher.agents.lock()[1].is_alive());
}

#[gpui::test]
async fn a_hidden_session_that_is_not_done_or_has_work_to_keep_keeps_its_agent(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |message, _| {
        method(message) == Some("session/prompt")
            && message["params"]["prompt"][0]["text"] == "work"
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let working = add_session(&window.view, Harness::ClaudeCode, "work", &mut window.cx);
    let approval = add_session(
        &window.view,
        Harness::ClaudeCode,
        "approval",
        &mut window.cx,
    );
    let answer = add_session(&window.view, Harness::ClaudeCode, "answer", &mut window.cx);
    let queued = add_session(&window.view, Harness::ClaudeCode, "queued", &mut window.cx);
    let command = add_session(&window.view, Harness::Codex, "command", &mut window.cx);
    let subagent = add_session(&window.view, Harness::Codex, "subagent", &mut window.cx);
    let scheduled = add_session(&window.view, Harness::Omp, "scheduled", &mut window.cx);
    let terminal = add_session(&window.view, Harness::Omp, "terminal", &mut window.cx);
    let opening = add_session(&window.view, Harness::ClaudeCode, "opening", &mut window.cx);
    let normal = add_session(&window.view, Harness::ClaudeCode, "normal", &mut window.cx);
    let active = add_session(&window.view, Harness::ClaudeCode, "active", &mut window.cx);
    assert_eq!(launcher.agents.lock().len(), 11);
    assert_eq!(window.active(), Some(active));

    let approval_session_id = session_agent_id(&window, approval);
    launcher.agents.lock()[1].ask(
        "permission",
        "session/request_permission",
        json!({
            "sessionId": approval_session_id,
            "toolCall": {"toolCallId": "perm", "title": "Run tests", "kind": "execute",
                "status": "pending"},
            "options": [
                {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            ],
        }),
    );
    let answer_session_id = session_agent_id(&window, answer);
    launcher.agents.lock()[2].ask(
        "form",
        "elicitation/create",
        json!({
            "mode": "form",
            "sessionId": answer_session_id,
            "message": "Which?",
            "requestedSchema": {"type": "object", "properties": {
                "name": {"type": "string", "title": "Name"}
            }},
        }),
    );
    let queued_thread = session_thread(&window, queued);
    queued_thread.update(&mut window.cx, |thread, cx| {
        thread.restore_paused_messages(vec![UserMessage::from("waiting".to_string())], cx)
    });
    let command_session_id = session_agent_id(&window, command);
    launcher.agents.lock()[4].update(
        &command_session_id,
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "Run",
            "kind": "execute", "status": "in_progress"}),
    );
    let subagent_session_id = session_agent_id(&window, subagent);
    launcher.agents.lock()[5].update(
        &subagent_session_id,
        json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "child-1",
            "description": "Explore",
            "title": "Scout",
            "state": {"background": [], "state": "running"},
            "capabilities": {"cancel": {}},
        }),
    );
    let scheduled_thread = session_thread(&window, scheduled);
    scheduled_thread.update(&mut window.cx, |thread, cx| {
        thread.send("/schedule 10m check the build".into(), cx)
    });
    let terminal_thread = session_thread(&window, terminal);
    terminal_thread.update(&mut window.cx, |thread, _| {
        thread.omp.in_terminal = true;
    });
    let opening_thread = session_thread(&window, opening);
    opening_thread.update(&mut window.cx, |thread, _| {
        thread.status = ThreadStatus::Starting;
    });
    window.cx.run_until_parked();
    window.draw();

    assert!(matches!(
        session_status(&window, working),
        Some(ThreadStatus::Working { .. })
    ));
    assert_eq!(
        session_status(&window, approval),
        Some(ThreadStatus::NeedsApproval)
    );
    assert_eq!(
        session_status(&window, answer),
        Some(ThreadStatus::NeedsApproval)
    );
    assert_eq!(session_status(&window, command), Some(ThreadStatus::Idle));
    assert_eq!(session_status(&window, subagent), Some(ThreadStatus::Idle));
    assert_eq!(session_status(&window, normal), Some(ThreadStatus::Idle));
    let scheduled_prompts = window.view.read_with(&window.cx, |this, cx| {
        this.session(scheduled)
            .map(|session| session.thread.read(cx).omp.scheduling.scheduled.len())
    });
    assert_eq!(scheduled_prompts, Some(1));

    wait(&mut window, AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    let agents = launcher.agents.lock();
    assert!(!agents[9].is_alive(), "the idle hidden session ends");
    for (index, reason) in [
        (0, "working"),
        (1, "waiting for an approval"),
        (2, "waiting for an answer"),
        (3, "has queued messages"),
        (4, "has a running command"),
        (5, "has a running subagent"),
        (6, "has a scheduled prompt"),
        (7, "runs in a terminal"),
        (8, "is being opened"),
        (10, "is shown in the visible window"),
    ] {
        assert!(agents[index].is_alive(), "{reason}");
    }
}

#[gpui::test]
async fn a_change_made_again_after_git_took_it_back_is_shown(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let fs = app_state.fs.clone();
    let fake_fs = fs.as_fake();
    let path = "/code/app/a.rs";
    fake_fs
        .insert_tree("/code/app", json!({".git": {}, "a.rs": "one\n"}))
        .await;
    fake_fs.set_head_and_index_for_repo(
        Path::new("/code/app/.git"),
        &[("main.rs", String::new()), ("a.rs", "one\n".to_string())],
    );
    let launcher = agent(Harness::Omp, |_, _| false);
    let session_id = recorded(Harness::Omp).1["sessionId"]
        .as_str()
        .expect("omp names its session")
        .to_string();
    let session_directory = launcher
        .home_directory()
        .join(".omp/agent/sessions/-code-app")
        .join(format!("2026-01-01_{session_id}"));
    fs.create_dir(&session_directory)
        .await
        .expect("the session's folder is made");
    let log = session_directory.join("changes.jsonl");
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::Omp, "add a line", &mut window.cx);
    let thread = session_thread(&window, id);

    let mut records = String::new();
    let mut edit = async |call: &str, gap: Value, window: &mut TestWindow| {
        let mut record = json!({"type": "change", "at": 1, "agent": "acp:main", "tool": "edit",
            "path": path, "sum": "0", "gap": gap, "edit": [[1, 0, ["two"]]]});
        if records.is_empty() {
            record["base"] = Value::Null;
        }
        records.push_str(&format!("{record}\n"));
        fake_fs
            .insert_file(&log, records.clone().into_bytes())
            .await;
        fake_fs.insert_file(path, b"one\ntwo\n".to_vec()).await;
        launcher.agent().update(
            &session_id,
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "name": "edit",
                "title": "edit", "kind": "edit", "status": "completed", "content": []}),
        );
        window.cx.run_until_parked();
    };
    let run_command = |call: &str, window: &mut TestWindow| {
        for update in [
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "git status",
                "kind": "execute", "status": "in_progress"}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                "status": "completed"}),
        ] {
            launcher.agent().update(&session_id, update);
        }
        window.cx.run_until_parked();
    };
    let changed = |window: &mut TestWindow| {
        window.cx.run_until_parked();
        window.cx.executor().advance_clock(Duration::from_secs(4));
        window.cx.run_until_parked();
        window.draw();
        let files = thread.read_with(&window.cx, |thread, _| thread.changed_files());
        assert_eq!(
            window.bounds("thread-edits").is_some(),
            !files.is_empty(),
            "the row above the message tells of the changes"
        );
        files
            .into_iter()
            .map(|file| (file.old_text, file.new_text))
            .collect::<Vec<_>>()
    };
    let one_change = [(Some("one\n".to_string()), "one\ntwo\n".to_string())];

    edit("first", json!([[0, 0, ["one", ""]]]), &mut window).await;
    run_command("look", &mut window);
    assert_eq!(changed(&mut window), one_change);

    fake_fs.insert_file(path, b"one\n".to_vec()).await;
    run_command("take-back", &mut window);
    assert_eq!(changed(&mut window), []);

    edit("again", json!([[1, 1, []]]), &mut window).await;
    run_command("look-again", &mut window);
    assert_eq!(changed(&mut window), one_change);

    fake_fs.set_head_and_index_for_repo(
        Path::new("/code/app/.git"),
        &[
            ("main.rs", String::new()),
            ("a.rs", "one\ntwo\n".to_string()),
        ],
    );
    run_command("commit", &mut window);
    assert_eq!(changed(&mut window), []);
}

#[gpui::test]
async fn a_reloaded_conversation_shows_where_its_agent_worked(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/plain", json!({}))
        .await;
    let mut window = open(app_state, agent(Harness::Codex, |_, _| false), cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );

    let launcher = agent(Harness::Codex, |message, agent| {
        if method(message) == Some("session/load") {
            let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
            agent.update(
                session_id,
                json!({"sessionUpdate": "tool_call", "toolCallId": "old", "title": "ls",
                    "kind": "execute", "status": "completed",
                    "rawInput": {"command": "ls", "cwd": "/code/plain"}}),
            );
        }
        false
    });
    let mut window = restart(window, launcher);
    window.click(&row(id));
    window.cx.run_until_parked();

    let words = window.view.read_with(&window.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        let composer_area = session.view.read(cx).composer_area.clone();
        composer_area.read(cx).footer_texts(cx)
    });
    assert_eq!(&words[..2], &["plain", "Local"]);
}
