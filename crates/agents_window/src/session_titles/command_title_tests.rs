use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::Result;
use gpui::{TestAppContext, VisualTestContext, px, size};
use parking_lot::Mutex;
use serde_json::json;
use workspace::AppState;

use crate::{
    AgentsServices, AgentsWindow,
    acp::tests::{FakeLauncher, method},
    harness::Harness,
    saved_sessions_tests::{agent, app, open as open_saved_window, restart, row, say},
    sidebar::tests::TestWindow,
    tests::{shell::install_every_harness, window::add_session},
    usage::{CommandRunner, UsageEnvironment},
};

struct SessionNameCommands {
    output: String,
    requests: Mutex<Vec<String>>,
}

impl SessionNameCommands {
    fn new(output: &str) -> Arc<Self> {
        Arc::new(Self {
            output: output.to_string(),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn title_requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .iter()
            .filter(|request| request.starts_with("Request:\n"))
            .cloned()
            .collect()
    }
}

#[async_trait::async_trait]
impl CommandRunner for SessionNameCommands {
    async fn run(&self, _program: &str, arguments: &[&str], _timeout: Duration) -> Result<String> {
        self.requests
            .lock()
            .push(arguments.last().copied().unwrap_or_default().to_string());
        Ok(self.output.clone())
    }
}

fn open_with_command_services(
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    commands: Arc<SessionNameCommands>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let services = AgentsServices {
        commands,
        launcher: launcher.clone(),
        usage_environment: UsageEnvironment {
            home: PathBuf::from("/home/nobody"),
            claude_config_dir: None,
            codex_home: None,
            data_home: None,
            use_keychain: false,
        },
        search_path: Some(std::ffi::OsString::new()),
        git_binary: None,
    };
    let window_app_state = app_state.clone();
    let handle = cx.add_window(move |window, cx| {
        AgentsWindow::new(
            window_app_state,
            services,
            vec![PathBuf::from("/code/app")],
            window,
            cx,
        )
    });
    let view = handle
        .update(cx, |_, _, cx| cx.entity())
        .expect("the window is open");
    let cx = VisualTestContext::from_window(handle.into(), cx);
    let mut window = TestWindow {
        app_state,
        view,
        launcher,
        cx,
    };
    window.cx.simulate_resize(size(px(1200.), px(800.)));
    window.draw();
    install_every_harness(&mut window);
    window
}

fn open_command_title_window(
    app_state: Arc<AppState>,
    output: &str,
    cx: &mut TestAppContext,
) -> (TestWindow, Arc<SessionNameCommands>) {
    let launcher = agent(Harness::Omp, |_, _| false);
    let commands = SessionNameCommands::new(output);
    let window = open_with_command_services(app_state, launcher, commands.clone(), cx);
    (window, commands)
}

fn restart_command_title_window(
    window: TestWindow,
    launcher: Arc<FakeLauncher>,
    commands: Arc<SessionNameCommands>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let TestWindow {
        app_state,
        view,
        mut cx,
        ..
    } = window;
    drop(view);
    cx.update(|window, _| window.remove_window());
    crate::thread_store::tests::restart(&mut cx);
    open_with_command_services(app_state, launcher, commands, &mut cx)
}

fn command_session_agent() -> Arc<FakeLauncher> {
    agent(Harness::Omp, |message, agent| {
        if method(message) != Some("session/load") {
            return false;
        }
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        say(agent, session_id, "user_message_chunk", "/memory stats");
        say(agent, session_id, "agent_message_chunk", "It builds again.");
        agent.respond(&message["id"], json!({}));
        true
    })
}

fn start_command_first_session(window: &mut TestWindow, message: &str) {
    window.click("harness-pill-omp");
    window.type_text_in_prompt(message);
    window.click("start-agent-session");
    window.draw();
}

fn send_composer_message(window: &mut TestWindow, message: &str) {
    window.type_text(message);
    window.press("enter");
    window.draw();
}

fn shown_session_title(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .expect("a session is active")
            .title(cx)
            .to_string()
    })
}

#[gpui::test]
async fn a_session_starting_with_a_command_is_named_from_the_first_ordinary_message(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_command_title_window(app_state, "Memory leak fixed", cx);
    start_command_first_session(&mut window, "/memory stats");
    assert!(
        commands.title_requests().is_empty(),
        "a command does not name the session: {:?}",
        commands.title_requests()
    );

    send_composer_message(&mut window, "fix the memory leak");
    let requests = commands.title_requests();
    assert_eq!(requests, ["Request:\nfix the memory leak"]);
    assert_eq!(window.rows(), ["app", "  Memory leak fixed"]);
    assert_eq!(shown_session_title(&window), "Memory leak fixed");

    send_composer_message(&mut window, "and add a test");
    assert_eq!(
        commands.title_requests(),
        requests,
        "the title is asked for once"
    );
    assert_eq!(window.rows(), ["app", "  Memory leak fixed"]);
}

#[gpui::test]
async fn a_command_first_session_falls_back_to_the_first_ordinary_message(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Omp, |_, _| false);
    let mut window = open_saved_window(app_state, launcher, cx);
    start_command_first_session(&mut window, "/memory stats");

    send_composer_message(&mut window, "fix the memory leak");
    assert_eq!(window.rows(), ["app", "  fix the memory leak"]);
    assert_eq!(shown_session_title(&window), "fix the memory leak");
}

#[gpui::test]
async fn commands_before_the_first_ordinary_message_do_not_name_the_session(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_command_title_window(app_state, "Memory leak fixed", cx);
    start_command_first_session(&mut window, "/memory stats");
    send_composer_message(&mut window, "/memory bogus");
    send_composer_message(&mut window, "fix the memory leak");

    let requests = commands.title_requests();
    assert_eq!(requests, ["Request:\nfix the memory leak"]);
    assert_eq!(window.rows(), ["app", "  Memory leak fixed"]);
    assert_eq!(shown_session_title(&window), "Memory leak fixed");
}

#[gpui::test]
async fn a_stored_session_without_a_title_skips_commands_when_it_loads(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open_saved_window(app_state, agent(Harness::Omp, |_, _| false), cx);
    let id = add_session(&window.view, Harness::Omp, "initial", &mut window.cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.store.update(cx, |store, cx| {
            let mut stored = store.entry(id).cloned().expect("the session is stored");
            stored.title = None;
            store.save(stored, cx);
        });
    });

    let launcher = agent(Harness::Omp, |message, agent| {
        if method(message) != Some("session/load") {
            return false;
        }
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        say(agent, session_id, "user_message_chunk", "/memory stats");
        say(agent, session_id, "agent_message_chunk", "It builds again.");
        say(
            agent,
            session_id,
            "user_message_chunk",
            "fix the memory leak",
        );
        say(agent, session_id, "agent_message_chunk", "It builds again.");
        agent.respond(&message["id"], json!({}));
        true
    });
    let mut window = restart(window, launcher);
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();

    assert_eq!(window.rows(), ["app", "  fix the memory leak"]);
    assert_eq!(shown_session_title(&window), "fix the memory leak");
}

#[gpui::test]
async fn a_restored_command_first_session_is_named_after_its_first_ordinary_message(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_command_title_window(app_state, "Memory leak fixed", cx);
    start_command_first_session(&mut window, "/memory stats");
    let id = window.active().expect("the session started");
    let mut window =
        restart_command_title_window(window, command_session_agent(), commands.clone(), cx);
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();

    send_composer_message(&mut window, "fix the memory leak");
    let requests = commands.title_requests();
    assert_eq!(requests, ["Request:\nfix the memory leak"]);
    assert_eq!(window.rows(), ["app", "  Memory leak fixed"]);
    assert_eq!(shown_session_title(&window), "Memory leak fixed");
}

#[gpui::test]
async fn a_restored_command_first_session_falls_back_to_the_first_ordinary_message(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let mut window = open_saved_window(app_state, agent(Harness::Omp, |_, _| false), cx);
    start_command_first_session(&mut window, "/memory stats");
    let id = window.active().expect("the session started");
    let mut window = restart(window, command_session_agent());
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();

    send_composer_message(&mut window, "fix the memory leak");
    assert_eq!(window.rows(), ["app", "  fix the memory leak"]);
    assert_eq!(shown_session_title(&window), "fix the memory leak");
}
