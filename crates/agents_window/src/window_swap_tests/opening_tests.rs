//! What the shortcut may do before the agents window is on screen. It counts work and not time.

use super::*;
use crate::{opening, thread::ThreadEntry, thread_store};

struct LeftSession {
    editor: AnyWindowHandle,
    launcher: Arc<FakeLauncher>,
    session: ThreadId,
    program: PathBuf,
    programs: tempfile::TempDir,
}

/// The app after a restart, with a session shown when it was left. Its agent is installed.
async fn app_with_left_session(cx: &mut TestAppContext) -> LeftSession {
    let programs = tempfile::tempdir().expect("a temporary directory can be made");
    let program = programs.path().join(Harness::KiroCli.program());
    std::fs::write(&program, "").expect("a file can be written");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("a file can be made a program");
    }

    let Setup { editor, .. } = setup(cx).await;
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                // It went on in a terminal.
                for text in ["quick fix", "quick question from the terminal"] {
                    agent.update(
                        "s",
                        json!({"sessionUpdate": "user_message_chunk",
                            "content": {"type": "text", "text": text}}),
                    );
                    agent.update(
                        "s",
                        json!({"sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": "Done."}}),
                    );
                }
                agent.respond(id, json!({}))
            }
            _ => answer(message, agent),
        }
    }));
    cx.update(|cx| {
        let launcher = launcher.clone();
        let search_path = programs.path().as_os_str().to_owned();
        cx.set_global(TestServices(Arc::new(move || AgentsServices {
            commands: FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(search_path.clone()),
            git_binary: None,
        })));
    });
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    cx.executor().advance_clock(STATE_SAVE_DELAY);
    cx.run_until_parked();
    let session = agents
        .read_with(cx, |this, _| this.active_session)
        .expect("the agents window is open")
        .expect("a session is active");
    agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    thread_store::tests::restart(cx);
    launcher.launched.lock().clear();
    LeftSession {
        editor,
        launcher,
        session,
        program,
        programs,
    }
}

/// Presses the shortcut and runs nothing that it leaves for later, such as what waits for the
/// disk, a program or a clock.
fn press_and_stop(window: AnyWindowHandle, cx: &mut TestAppContext) {
    let keystroke = gpui::Keystroke::parse("cmd-i").expect("a keystroke");
    cx.dispatch_keystroke(window, keystroke);
}

fn shown_texts(agents: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> Vec<String> {
    active_thread(agents, cx).read_with(cx, |thread, _| {
        thread
            .shown_entries()
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::User { text } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    })
}

#[gpui::test]
async fn the_first_press_shows_the_last_session_without_waiting(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    assert!(
        left.launcher.launched.lock().is_empty(),
        "no agent runs before the user asks for it"
    );

    press_and_stop(left.editor, cx);
    let agents = agents_window(cx);
    assert!(
        cx.is_window_on_screen(agents.into()),
        "the window waits for nothing"
    );
    assert_eq!(
        agents
            .read_with(cx, |this, _| this.active_session)
            .expect("the agents window is open"),
        Some(left.session)
    );
    assert_eq!(shown_texts(agents, cx), ["quick fix"]);
    assert!(
        left.launcher.launched.lock().is_empty(),
        "the agent is started after the first frame"
    );

    cx.run_until_parked();
    let launched = left.launcher.launched.lock().clone();
    assert_eq!(launched.len(), 1, "the agent goes on in the session");
    assert_eq!(launched[0].0.program, left.program);
    assert_eq!(launched[0].1, PathBuf::from("/code/app"));
    assert_eq!(
        shown_texts(agents, cx),
        ["quick fix", "quick question from the terminal"],
        "what was read ahead gives way to what the agent has"
    );
}

#[gpui::test]
async fn a_message_sent_before_the_agent_runs_reaches_it(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    press_and_stop(left.editor, cx);
    let agents = agents_window(cx);
    for key in ["q", "u", "i", "c", "k", "cmd-enter"] {
        let keystroke = gpui::Keystroke::parse(key).expect("a keystroke");
        cx.dispatch_keystroke(agents.into(), keystroke);
    }
    assert!(left.launcher.launched.lock().is_empty());
    let queued = VisualTestContext::from_window(agents.into(), cx)
        .debug_bounds("thread-queue-item-0")
        .is_some();
    assert!(queued, "the user sees that the message waits");

    cx.run_until_parked();
    let received = left.launcher.agent().received.lock().clone();
    assert!(
        received.iter().any(|message| {
            method(message) == Some("session/prompt")
                && message["params"]["prompt"][0]["text"] == "quick"
        }),
        "{received:?}"
    );
}

#[gpui::test]
async fn an_agent_that_is_gone_is_named_under_the_conversation(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    std::fs::remove_file(&left.program).expect("the program can be deleted");

    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    assert_eq!(shown_texts(agents, cx), ["quick fix"]);
    let status = active_thread(agents, cx).read_with(cx, |thread, _| thread.status.clone());
    assert_eq!(
        status,
        ThreadStatus::Failed(missing_harness_message(Harness::KiroCli))
    );
}

#[gpui::test]
async fn a_session_deleted_after_it_was_read_does_not_come_back(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    cx.update(|cx| {
        ThreadStore::global(cx).update(cx, |store, cx| store.delete(left.session, cx));
    });

    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    let sessions = agents
        .read_with(cx, |this, _| (this.active_session, this.sessions.len()))
        .expect("the agents window is open");
    assert_eq!(sessions, (None, 0));
    assert!(left.launcher.launched.lock().is_empty());
}

#[gpui::test]
async fn the_first_frame_has_the_conversation_and_the_list_of_sessions(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();

    press_and_stop(left.editor, cx);
    let mut agents = VisualTestContext::from_window(agents_window(cx).into(), cx);
    for part in ["timeline-row-0", "thread-composer"] {
        assert!(agents.debug_bounds(part).is_some(), "{part} is there");
    }
    let row = crate::saved_sessions_tests::row(left.session);
    assert!(
        agents.debug_bounds(row.leak()).is_some(),
        "the list of sessions is there as well"
    );
}

/// The conversation went on after it was read ahead.
#[gpui::test]
async fn a_window_opened_again_shows_what_was_said_last(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    active_thread(agents, cx).update(cx, |thread, cx| {
        thread.send("quick question".to_string(), cx)
    });
    cx.run_until_parked();
    agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();

    press_and_stop(left.editor, cx);
    let agents = agents_window(cx);
    assert!(cx.is_window_on_screen(agents.into()));
    assert_eq!(
        shown_texts(agents, cx),
        [
            "quick fix",
            "quick question from the terminal",
            "quick question"
        ]
    );
}

#[gpui::test]
async fn a_session_whose_folder_is_gone_since_says_so(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(opening::prepare);
    cx.run_until_parked();
    let app_state = cx.update(|cx| AppState::global(cx));
    app_state
        .fs
        .remove_dir(
            Path::new("/code/app"),
            fs::RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the folder can be deleted");

    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    let status = active_thread(agents, cx).read_with(cx, |thread, _| thread.status.clone());
    let ThreadStatus::Failed(message) = status else {
        panic!("the agent has no folder to run in: {status:?}");
    };
    assert!(message.contains("is gone"), "{message}");
    assert!(left.launcher.launched.lock().is_empty());
}

#[gpui::test]
async fn pressing_the_shortcut_again_waits_for_nothing(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    press(agents.into(), "cmd-i", cx);
    assert!(!cx.is_window_on_screen(agents.into()));
    let launched = left.launcher.launched.lock().len();

    press_and_stop(left.editor, cx);
    assert!(cx.is_window_on_screen(agents.into()));
    press_and_stop(agents.into(), cx);
    assert!(cx.is_window_on_screen(left.editor));
    cx.run_until_parked();
    assert_eq!(left.launcher.launched.lock().len(), launched);
}

/// As when the app was started from the Dock and the shell reads a long `.zshrc`.
#[gpui::test]
async fn an_agent_waits_for_the_path_of_the_shell(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    let full_path = left.programs.path().as_os_str().to_owned();
    let search_path = Arc::new(parking_lot::Mutex::new(std::ffi::OsString::new()));
    let (shell_is_ready, shell_ready) = futures::channel::oneshot::channel::<()>();
    cx.update(|cx| {
        let launcher = left.launcher.clone();
        let search_path = search_path.clone();
        cx.set_global(TestServices(Arc::new(move || AgentsServices {
            commands: FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(search_path.lock().clone()),
            git_binary: None,
        })));
        crate::wait_for_shell_environment(
            async move {
                shell_ready.await.ok();
            },
            cx,
        );
        opening::prepare(cx);
    });
    cx.run_until_parked();
    press(left.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    let footer = agents
        .read_with(cx, |this, cx| {
            let session = this.active_session()?;
            let composer_area = session.view.read(cx).composer_area.read(cx);
            composer_area.footer_status(cx)
        })
        .expect("the agents window is open");
    assert_eq!(footer.as_deref(), Some("Waiting for your shell to start…"));
    let status = active_thread(agents, cx).read_with(cx, |thread, _| thread.status.clone());
    assert_eq!(status, ThreadStatus::Starting, "nothing is called missing");
    assert!(left.launcher.launched.lock().is_empty());

    *search_path.lock() = full_path;
    shell_is_ready
        .send(())
        .expect("the app waits for the shell");
    cx.run_until_parked();
    let launched = left.launcher.launched.lock().clone();
    assert_eq!(launched.len(), 1, "without opening the window again");
    assert_eq!(launched[0].0.program, left.program);
}

#[gpui::test]
async fn a_shell_that_hangs_does_not_keep_the_agents_from_starting(cx: &mut TestAppContext) {
    let left = app_with_left_session(cx).await;
    cx.update(|cx| {
        crate::wait_for_shell_environment(std::future::pending(), cx);
        opening::prepare(cx);
    });
    cx.run_until_parked();
    press(left.editor, "cmd-i", cx);
    assert!(left.launcher.launched.lock().is_empty());

    cx.executor().advance_clock(Duration::from_secs(11));
    cx.run_until_parked();
    assert_eq!(left.launcher.launched.lock().len(), 1);
}
