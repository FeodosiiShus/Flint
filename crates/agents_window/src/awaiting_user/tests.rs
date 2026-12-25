//! The user starts sessions and answers them with the shipped shortcuts, while the agents finish,
//! ask and fail behind their back.

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{TestAppContext, VisualTestContext};
use parking_lot::Mutex;
use project::Project;
use serde_json::{Value, json};
use settings::{KeymapFileLoadResult, SettingsStore};

use super::*;
use crate::{
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    tests::TestServices,
    usage::tests::FakeCommands,
};

/// The prompts the agents work on, by their text.
type RunningPrompts = Arc<Mutex<HashMap<String, (FakeAgentHandle, String, Value)>>>;

struct Desk {
    prompts: RunningPrompts,
    editor: AnyWindowHandle,
    agents: WindowHandle<AgentsWindow>,
}

impl Desk {
    async fn new(cx: &mut TestAppContext) -> Self {
        let prompts = RunningPrompts::default();
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            cx.set_app_identity("dev.flint.test", "Flint");
            cx.set_global(db::AppDatabase::test_new());
            release_channel::init(semver::Version::new(0, 0, 0), cx);
            editor::init(cx);
            workspace::init(app_state.clone(), cx);
            crate::init(cx);
            AppState::set_global(app_state.clone(), cx);
            for keymap in [
                include_str!("../../../../assets/keymaps/default-macos.json"),
                include_str!("../../../../assets/keymaps/macos/jetbrains.json"),
                include_str!("../../../../assets/keymaps/specific-overrides-macos.json"),
            ] {
                match settings::KeymapFile::load(keymap, cx) {
                    KeymapFileLoadResult::Success { key_bindings }
                    | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
                        cx.bind_keys(key_bindings)
                    }
                    KeymapFileLoadResult::JsonParseFailure { error } => {
                        panic!("the keymap does not parse: {error}")
                    }
                }
            }
            let launcher = Arc::new(FakeLauncher::new(agent(prompts.clone())));
            cx.set_global(TestServices(Arc::new(move || AgentsServices {
                commands: FakeCommands::new([]),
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
            })));
            app_state
        });
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"a.rs": ""}))
            .await;
        let project = Project::test(app_state.fs.clone(), [Path::new("/code/app")], cx).await;
        let editor = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        editor
            .update(cx, |_, window, _| window.activate_window())
            .expect("the editor is open");
        cx.run_until_parked();
        let editor = AnyWindowHandle::from(editor);
        cx.dispatch_action(editor, ToggleAgentsWindow);
        cx.run_until_parked();
        let agents = cx
            .update(|cx| agents_window_handle(cx))
            .expect("the agents window is open");
        agents
            .update(cx, |this, _, _| {
                this.installed = vec![(
                    Harness::Omp,
                    Some(AgentCommand {
                        program: PathBuf::from("/bin/omp"),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    }),
                )];
                this.selected_harness = Harness::Omp;
            })
            .expect("the agents window is open");
        Self {
            prompts,
            editor,
            agents,
        }
    }

    fn press(&self, keystrokes: &str, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.agents.into(), cx).simulate_keystrokes(keystrokes);
        cx.run_until_parked();
    }

    /// Starts a session with `prompt`, which its agent works on until it is told otherwise.
    fn start(&self, prompt: &str, cx: &mut TestAppContext) -> ThreadId {
        self.press("cmd-n", cx);
        VisualTestContext::from_window(self.agents.into(), cx).simulate_input(prompt);
        self.press("cmd-enter", cx);
        self.active(cx).expect("the session started")
    }

    fn active(&self, cx: &mut TestAppContext) -> Option<ThreadId> {
        self.agents
            .read_with(cx, |this, _| this.active_session)
            .expect("the agents window is open")
    }

    fn running(&self, prompt: &str) -> (FakeAgentHandle, String, Value) {
        self.prompts
            .lock()
            .get(prompt)
            .cloned()
            .expect("the agent works on the prompt")
    }

    fn finish(&self, prompt: &str, cx: &mut TestAppContext) {
        let (agent, _, id) = self.running(prompt);
        agent.respond(&id, json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
    }

    fn fail(&self, prompt: &str, cx: &mut TestAppContext) {
        let (agent, _, id) = self.running(prompt);
        agent.fail(&id, "the model is overloaded");
        cx.run_until_parked();
    }

    fn ask(&self, prompt: &str, cx: &mut TestAppContext) {
        let (agent, session_id, _) = self.running(prompt);
        agent.ask(
            "approve",
            "session/request_permission",
            json!({"sessionId": session_id,
            "toolCall": {"toolCallId": "run", "title": "cargo test"},
            "options": [
                {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            ]}),
        );
        cx.run_until_parked();
    }

    /// Goes to another app, or back to the window that was active in this one.
    fn leave_flint(&self, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.agents.into(), cx).deactivate_window();
        cx.run_until_parked();
    }

    fn says_nobody_awaits(&self, cx: &mut TestAppContext) -> bool {
        let mut cx = VisualTestContext::from_window(self.agents.into(), cx);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.debug_bounds("nobody-awaits-you").is_some()
    }
}

/// Keeps every prompt running until the test ends it, or the user stops it.
fn agent(prompts: RunningPrompts) -> impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static {
    let sessions = AtomicUsize::new(0);
    move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                let session = sessions.fetch_add(1, Ordering::SeqCst);
                agent.respond(id, json!({"sessionId": format!("s{session}")}));
            }
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
                prompts.lock().insert(
                    text.to_string(),
                    (agent.clone(), session_id.to_string(), id.clone()),
                );
            }
            Some("session/cancel") => {
                let cancelled = prompts
                    .lock()
                    .values()
                    .filter(|(_, session_id, _)| {
                        message["params"]["sessionId"] == session_id.as_str()
                    })
                    .map(|(_, _, id)| id.clone())
                    .collect::<Vec<_>>();
                for id in cancelled {
                    agent.respond(&id, json!({"stopReason": "cancelled"}));
                }
            }
            _ => {}
        }
    }
}

fn delivered(cx: &mut TestAppContext) -> Vec<(String, String)> {
    cx.delivered_system_notifications()
        .into_iter()
        .map(|notification| {
            (
                notification.title.to_string(),
                notification.body.to_string(),
            )
        })
        .collect()
}

fn note(title: &str, body: &str) -> (String, String) {
    (title.to_string(), body.to_string())
}

fn click_notification(id: ThreadId, cx: &mut TestAppContext) {
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: notification_tag(id),
        action_id: None,
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn a_click_on_the_notification_opens_the_finished_session(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let first = desk.start("first", cx);
    let second = desk.start("second", cx);
    assert_eq!(delivered(cx), []);

    desk.finish("first", cx);
    assert_eq!(delivered(cx), [note("first", "Finished")]);
    assert_eq!(desk.active(cx), Some(second), "nothing changes by itself");

    // The agents are hidden behind the editor.
    desk.press("cmd-i", cx);
    assert!(!cx.is_window_on_screen(desk.agents.into()));
    click_notification(first, cx);
    assert!(cx.is_window_on_screen(desk.agents.into()));
    assert!(!cx.is_window_on_screen(desk.editor));
    assert_eq!(desk.active(cx), Some(first));
    assert_eq!(delivered(cx), [], "a seen session has nothing to report");
}

#[gpui::test]
async fn a_click_from_another_app_swaps_the_agents_back_in(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let first = desk.start("first", cx);
    desk.press("cmd-i", cx);
    VisualTestContext::from_window(desk.editor, cx).deactivate_window();
    cx.run_until_parked();
    desk.finish("first", cx);
    assert_eq!(delivered(cx), [note("first", "Finished")]);

    click_notification(first, cx);
    assert!(cx.is_window_on_screen(desk.agents.into()));
    assert!(!cx.is_window_on_screen(desk.editor));
    assert_eq!(delivered(cx), []);
}

#[gpui::test]
async fn the_session_on_screen_notifies_only_while_the_user_is_elsewhere(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    desk.start("watched", cx);
    desk.finish("watched", cx);
    assert_eq!(cx.shown_system_notifications(), []);

    desk.start("left alone", cx);
    desk.leave_flint(cx);
    desk.ask("left alone", cx);
    assert_eq!(delivered(cx), [note("left alone", "Waits for your answer")]);

    // Coming back is enough to see it.
    desk.agents
        .update(cx, |_, window, _| window.activate_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_eq!(delivered(cx), []);

    desk.press("cmd-y", cx);
    desk.leave_flint(cx);
    desk.fail("left alone", cx);
    assert_eq!(
        delivered(cx),
        [note("left alone", "Stopped because of an error")]
    );
}

#[gpui::test]
async fn later_news_of_a_session_replaces_earlier_ones(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let first = desk.start("first", cx);
    desk.start("second", cx);
    desk.ask("first", cx);
    assert_eq!(delivered(cx), [note("first", "Waits for your answer")]);

    let thread = desk
        .agents
        .read_with(cx, |this, _| {
            this.session(first).expect("it runs").thread.clone()
        })
        .expect("the agents window is open");
    let (agent, _, _) = desk.running("first");
    agent.exit();
    cx.run_until_parked();
    assert!(!is_alive(
        &thread.read_with(cx, |thread, _| thread.status.clone())
    ));
    assert_eq!(
        delivered(cx),
        [note("first", "Stopped because of an error")]
    );
}

#[gpui::test]
async fn a_turn_the_user_stops_is_no_news(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let first = desk.start("first", cx);
    desk.start("second", cx);
    // The first session has a turn that ends once the user is at the other one.
    let thread = desk
        .agents
        .read_with(cx, |this, _| {
            this.session(first).expect("it runs").thread.clone()
        })
        .expect("the agents window is open");
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
    assert_eq!(cx.shown_system_notifications(), []);
    desk.press("cmd-shift-j", cx);
    assert!(desk.says_nobody_awaits(cx));
}

#[gpui::test]
async fn a_message_that_waits_for_the_turn_keeps_its_end_quiet(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    desk.start("first", cx);
    VisualTestContext::from_window(desk.agents.into(), cx).simulate_input("/compact");
    desk.press("enter", cx);
    assert_eq!(desk.prompts.lock().len(), 1, "a command waits");
    desk.leave_flint(cx);
    desk.finish("first", cx);
    assert_eq!(
        cx.shown_system_notifications(),
        [],
        "the agent goes on with the next message"
    );
    desk.finish("/compact", cx);
    assert_eq!(delivered(cx), [note("first", "Finished")]);
}

#[gpui::test]
async fn closing_a_session_takes_its_notification_away(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let first = desk.start("first", cx);
    desk.start("second", cx);
    desk.finish("first", cx);
    assert_eq!(delivered(cx).len(), 1);
    desk.agents
        .update(cx, |this, window, cx| {
            this.archive_session(first, window, cx)
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_eq!(delivered(cx), []);

    desk.leave_flint(cx);
    desk.finish("second", cx);
    assert_eq!(delivered(cx).len(), 1);
    desk.agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_eq!(delivered(cx), []);
}

#[gpui::test]
async fn the_setting_turns_notifications_off_but_not_the_shortcut(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.agents_window.get_or_insert_default().notifications = Some(false);
        });
    });
    let first = desk.start("first", cx);
    desk.start("second", cx);
    desk.finish("first", cx);
    assert_eq!(cx.shown_system_notifications(), []);
    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(first));
}

#[gpui::test]
async fn the_shortcut_goes_to_questions_then_failures_then_results(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let finished = desk.start("finished", cx);
    let failed = desk.start("failed", cx);
    let asks = desk.start("asks", cx);
    let works = desk.start("works", cx);
    desk.finish("finished", cx);
    desk.fail("failed", cx);
    desk.ask("asks", cx);
    assert_eq!(desk.active(cx), Some(works));

    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(asks));
    desk.press("cmd-y", cx);
    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(failed));
    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(finished));
    assert!(!desk.says_nobody_awaits(cx));

    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(finished), "there is nowhere to go");
    assert!(desk.says_nobody_awaits(cx));
    cx.executor().advance_clock(NOBODY_AWAITS_DURATION);
    cx.run_until_parked();
    assert!(!desk.says_nobody_awaits(cx));
}

#[gpui::test]
async fn a_question_stays_next_until_it_is_answered(cx: &mut TestAppContext) {
    let desk = Desk::new(cx).await;
    let asks = desk.start("asks", cx);
    desk.ask("asks", cx);
    let works = desk.start("works", cx);
    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(asks));

    desk.press("cmd-}", cx);
    assert_eq!(desk.active(cx), Some(works));
    desk.press("cmd-shift-j", cx);
    assert_eq!(desk.active(cx), Some(asks), "it was seen, but not answered");
    assert_eq!(cx.shown_system_notifications(), []);
}
