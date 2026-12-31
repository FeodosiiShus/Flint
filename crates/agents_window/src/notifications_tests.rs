use std::{path::PathBuf, sync::Arc};

use gpui::{
    AnyWindowHandle, SystemNotification, SystemNotificationResponse, TestAppContext,
    VisualTestContext, WindowHandle,
};
use parking_lot::Mutex;
use project::Project;
use serde_json::{Value, json};
use settings::SettingsStore;
use workspace::{AppState, MultiWorkspace};

use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use crate::tests::TestServices;

struct Setup {
    launcher: Arc<FakeLauncher>,
    /// The id of the prompt that waits for its answer.
    turn: Arc<Mutex<Option<Value>>>,
    code_window: AnyWindowHandle,
    agents: WindowHandle<AgentsWindow>,
}

impl Setup {
    fn agent(&self) -> FakeAgentHandle {
        self.launcher.agent()
    }

    fn turn(&self) -> Value {
        self.turn.lock().take().expect("a turn runs")
    }

    fn leave(&self, cx: &mut TestAppContext) {
        self.code_window
            .update(cx, |_, window, _| window.activate_window())
            .expect("the code window is open");
        cx.run_until_parked();
    }

    fn finish(&self, cx: &mut TestAppContext) {
        self.agent()
            .respond(&self.turn(), json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
    }

    fn ask(&self, cx: &mut TestAppContext) {
        self.agent().ask(
            "approve",
            "session/request_permission",
            json!({"sessionId": "s",
                "toolCall": {"toolCallId": "run", "title": "cargo test"},
                "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}]}),
        );
        cx.run_until_parked();
    }

    fn title(&self, cx: &mut TestAppContext) -> SharedString {
        self.agents
            .read_with(cx, |this, cx| {
                this.sessions.first().expect("a session runs").title(cx)
            })
            .expect("the agents window is open")
    }
}

async fn setup(cx: &mut TestAppContext) -> Setup {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        cx.set_app_identity("flint.test", "Flint");
        crate::init(cx);
        AppState::set_global(app_state.clone(), cx);
        app_state
    });
    let turn = Arc::new(Mutex::new(None));
    let launcher = Arc::new(FakeLauncher::new({
        let turn = turn.clone();
        move |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
                Some("session/prompt") => *turn.lock() = Some(id.clone()),
                Some("session/cancel") => {
                    if let Some(turn) = turn.lock().take() {
                        agent.respond(&turn, json!({"stopReason": "cancelled"}));
                    }
                }
                _ => {}
            }
        }
    }));
    cx.update(|cx| {
        let launcher = launcher.clone();
        cx.set_global(TestServices(Arc::new(move || AgentsServices {
            commands: crate::usage::tests::FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: None,
        })));
    });
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "a\n"}))
        .await;
    let project = Project::test(app_state.fs.clone(), [Path::new("/code/app")], cx).await;
    let code_window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    cx.update(|cx| open_agents_window(Vec::new(), Some(code_window.into()), cx));
    cx.run_until_parked();
    let agents = cx.update(|cx| agents_window_handle(cx).expect("the agents window is open"));
    agents
        .update(cx, |this, _, cx| {
            this.installed = vec![(
                Harness::KiroCli,
                Some(AgentCommand {
                    program: PathBuf::from("/bin/kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                }),
            )];
            this.selected_harness = Harness::KiroCli;
            this.select_folder(PathBuf::from("/code/app"), cx);
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    let mut window = VisualTestContext::from_window(agents.into(), cx);
    window.simulate_input("fix it");
    window.dispatch_action(StartSession);
    cx.run_until_parked();
    assert!(turn.lock().is_some(), "the first message reached the agent");
    Setup {
        launcher,
        turn,
        code_window: code_window.into(),
        agents,
    }
}

fn shown(cx: &mut TestAppContext) -> Vec<(SharedString, SharedString)> {
    cx.shown_system_notifications()
        .into_iter()
        .map(|SystemNotification { title, body, .. }| (title, body))
        .collect()
}

#[gpui::test]
async fn a_finished_turn_is_told_and_a_click_opens_the_session(cx: &mut TestAppContext) {
    let setup = setup(cx).await;
    setup.leave(cx);
    setup.finish(cx);
    let title = setup.title(cx);
    assert_eq!(shown(cx), [(title, "Finished".into())]);

    setup
        .agents
        .update(cx, |this, window, cx| {
            this.new_session(&NewSession, window, cx)
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    let tag = cx.shown_system_notifications()[0].tag.clone();
    assert_eq!(
        cx.dismissed_system_notifications(),
        Vec::<SharedString>::new()
    );
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: tag.clone(),
        action_id: None,
    });
    cx.run_until_parked();

    assert_eq!(
        cx.update(|cx| cx.active_window()),
        Some(setup.agents.into())
    );
    let is_shown = setup
        .agents
        .read_with(cx, |this, _| {
            this.active_session == this.sessions.first().map(|session| session.id)
        })
        .expect("the agents window is open");
    assert!(is_shown);
    assert_eq!(cx.dismissed_system_notifications(), [tag]);
}

#[gpui::test]
async fn nothing_is_told_about_the_session_on_screen(cx: &mut TestAppContext) {
    let setup = setup(cx).await;
    setup.ask(cx);
    assert_eq!(shown(cx), []);
}

#[gpui::test]
async fn a_question_is_told_until_it_is_answered(cx: &mut TestAppContext) {
    let setup = setup(cx).await;
    setup.leave(cx);
    setup.ask(cx);
    let title = setup.title(cx);
    assert_eq!(shown(cx), [(title, "Needs an answer: cargo test".into())]);

    let tag = cx.shown_system_notifications()[0].tag.clone();
    setup
        .agents
        .update(cx, |this, _, cx| {
            let session = this.sessions.first().expect("a session runs");
            session.thread.clone().update(cx, |thread, cx| {
                thread.cancel(cx);
            });
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_eq!(cx.dismissed_system_notifications(), [tag]);
    assert_eq!(shown(cx).len(), 1, "a stopped turn is not told");
}

#[gpui::test]
async fn a_failed_turn_is_told_with_its_reason(cx: &mut TestAppContext) {
    let setup = setup(cx).await;
    setup.leave(cx);
    setup.agent().fail(&setup.turn(), "boom");
    cx.run_until_parked();
    let shown = shown(cx);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        shown[0].1.starts_with("Failed: ") && shown[0].1.contains("boom"),
        "{shown:?}"
    );
}

#[gpui::test]
async fn the_setting_turns_notifications_off(cx: &mut TestAppContext) {
    let setup = setup(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.workspace.agents_window_notifications = Some(false);
        });
    });
    setup.leave(cx);
    setup.ask(cx);
    setup.finish(cx);
    assert_eq!(shown(cx), []);
}
