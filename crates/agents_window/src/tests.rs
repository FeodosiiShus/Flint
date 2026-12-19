use super::*;

#[test]
fn sessions_show_whether_the_agent_is_working_waiting_or_gone() {
    let signals =
        |since_output_ms: u64, since_start_ms: u64, running: bool, saw: bool| ActivitySignals {
            since_output: Duration::from_millis(since_output_ms),
            since_start: Duration::from_millis(since_start_ms),
            harness_running: running,
            saw_harness: saw,
        };
    use SessionActivity::*;

    assert_eq!(
        next_activity(Starting, signals(0, 100, false, false)),
        Starting
    );
    assert_eq!(
        next_activity(Starting, signals(100, 900, true, true)),
        Working
    );
    assert_eq!(
        next_activity(Working, signals(2_000, 9_000, true, true)),
        Waiting
    );
    assert_eq!(
        next_activity(Waiting, signals(10, 9_000, true, true)),
        Working
    );
    assert_eq!(
        next_activity(Working, signals(10, 9_000, false, true)),
        Exited
    );
    assert_eq!(
        next_activity(Starting, signals(10, 9_000, false, false)),
        Starting,
        "a slow shell still has time to start the harness"
    );
    assert_eq!(
        next_activity(Starting, signals(10, 16_000, false, false)),
        Exited
    );
}

#[test]
fn reset_times_read_as_time_remaining() {
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-19T10:00:00Z")
        .unwrap()
        .to_utc();
    let at = |offset_minutes: i64| now + chrono::Duration::minutes(offset_minutes);
    assert_eq!(format_reset_from(at(-5), now), "now");
    assert_eq!(format_reset_from(at(42), now), "in 42m");
    assert_eq!(format_reset_from(at(185), now), "in 3h 5m");
    assert_eq!(format_reset_from(at(3 * 24 * 60 + 120), now), "in 3d 2h");
}

#[test]
fn elapsed_times_are_compact() {
    assert_eq!(format_elapsed(Duration::from_secs(5)), "now");
    assert_eq!(format_elapsed(Duration::from_secs(5 * 60)), "5m");
    assert_eq!(format_elapsed(Duration::from_secs(2 * 3600)), "2h");
    assert_eq!(format_elapsed(Duration::from_secs(3 * 86400)), "3d");
}

mod window {
    use super::super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use serde_json::json;
    use terminal::terminal_settings::AlternateScroll;
    use util::paths::PathStyle;

    fn init(cx: &mut TestAppContext) -> Arc<AppState> {
        cx.update(|cx| {
            let app_state = AppState::test(cx);
            editor::init(cx);
            terminal_view::init(cx);
            app_state
        })
    }

    fn open(
        app_state: Arc<AppState>,
        folders: Vec<PathBuf>,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let services = AgentsServices {
            commands: crate::usage::tests::FakeCommands::new([]),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: None,
        };
        let handle =
            cx.add_window(|window, cx| AgentsWindow::new(app_state, services, folders, window, cx));
        let view = handle
            .update(cx, |_, _, cx| cx.entity())
            .expect("the window is open");
        let cx = VisualTestContext::from_window(handle.into(), cx);
        (view, cx)
    }

    fn display_only_terminal(cx: &mut VisualTestContext) -> Entity<Terminal> {
        cx.update(|_, cx| {
            cx.new(|cx| {
                terminal::TerminalBuilder::new_display_only(
                    Default::default(),
                    AlternateScroll::On,
                    None,
                    0,
                    cx.background_executor(),
                    PathStyle::local(),
                )
                .subscribe(cx)
            })
        })
    }

    fn add_session(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        title: &str,
        cx: &mut VisualTestContext,
    ) -> SessionId {
        let terminal = display_only_terminal(cx);
        view.update_in(cx, |this, window, cx| {
            this.add_session(
                NewAgentSession {
                    harness,
                    model: None,
                    title: title.to_string().into(),
                    directory: PathBuf::from("/code/app"),
                    branch: None,
                    is_linked_worktree: false,
                    terminal,
                },
                window,
                cx,
            );
            this.active_session.expect("the new session is active")
        })
    }

    #[gpui::test]
    async fn the_composer_offers_the_folders_worktrees(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "src": {"main.rs": ""}}))
            .await;
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app"), PathBuf::from("/notes")],
            cx,
        );
        cx.run_until_parked();

        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.folders,
                [PathBuf::from("/code/app"), PathBuf::from("/notes")]
            );
            assert_eq!(this.selected_folder, Some(PathBuf::from("/code/app")));
            assert!(this.checkouts.is_repository);
            assert_eq!(
                this.checkouts
                    .worktrees
                    .iter()
                    .map(|worktree| worktree.path.clone())
                    .collect::<Vec<_>>(),
                [PathBuf::from("/code/app")]
            );
        });

        view.update_in(&mut cx, |this, window, cx| {
            this.checkout_mode = CheckoutMode::NewWorktree;
            this.start_session(&StartSession, window, cx);
        });
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.error.as_deref(),
                Some("Name the branch for the new worktree.")
            );
            assert!(!this.starting);
        });

        view.update_in(&mut cx, |this, _, cx| {
            this.select_folder(PathBuf::from("/notes"), cx)
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert!(!this.checkouts.is_repository);
            assert_eq!(this.checkout_mode, CheckoutMode::Local);
        });
    }

    #[gpui::test]
    async fn opening_again_adds_the_workspace_folders_first(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/a")], cx);
        view.update(&mut cx, |this, cx| {
            this.add_folders(vec![PathBuf::from("/b"), PathBuf::from("/a")], cx)
        });
        view.read_with(&cx, |this, _| {
            assert_eq!(this.folders, [PathBuf::from("/b"), PathBuf::from("/a")]);
            assert_eq!(this.selected_folder, Some(PathBuf::from("/b")));
        });
    }

    #[gpui::test]
    async fn sessions_can_be_switched_and_closed(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), &mut *cx);
        let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
        let second = add_session(&view, Harness::Codex, "second", &mut cx);
        cx.run_until_parked();

        let titles = |view: &Entity<AgentsWindow>, cx: &mut VisualTestContext| {
            view.read_with(cx, |this, _| {
                this.sessions
                    .iter()
                    .map(|session| session.title.to_string())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(titles(&view, &mut cx), ["second", "first"]);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));

        cx.dispatch_action(NextSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(first)));
        cx.dispatch_action(NextSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));
        cx.dispatch_action(PreviousSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(first)));

        cx.dispatch_action(CloseSession);
        assert!(
            cx.has_pending_prompt(),
            "a running agent is not stopped silently"
        );
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(titles(&view, &mut cx), ["second", "first"]);

        cx.dispatch_action(CloseSession);
        cx.simulate_prompt_answer("Stop Agent");
        cx.run_until_parked();
        assert_eq!(titles(&view, &mut cx), ["second"]);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));

        cx.dispatch_action(NewSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, None));
        cx.dispatch_action(NextSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));
    }

    #[gpui::test]
    async fn a_session_without_its_harness_reads_as_exited(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), &mut *cx);
        add_session(&view, Harness::Omp, "idle shell", &mut cx);
        let started = view.read_with(&cx, |this, _| this.sessions[0].started_at);

        view.update(&mut cx, |this, cx| {
            this.update_activity(started + Duration::from_secs(1), cx)
        });
        view.read_with(&cx, |this, _| {
            assert_eq!(this.sessions[0].activity, SessionActivity::Starting)
        });
        view.update(&mut cx, |this, cx| {
            this.update_activity(started + HARNESS_START_GRACE, cx)
        });
        view.read_with(&cx, |this, _| {
            assert_eq!(this.sessions[0].activity, SessionActivity::Exited)
        });
    }

    #[gpui::test]
    async fn a_finished_shell_keeps_its_session(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), &mut *cx);
        let id = add_session(&view, Harness::Codex, "build", &mut cx);
        let terminal = view.read_with(&cx, |this, _| this.sessions[0].terminal.clone());

        terminal.update(&mut cx, |_, cx| cx.emit(terminal::Event::CloseTerminal));
        cx.run_until_parked();

        view.read_with(&cx, |this, _| {
            assert_eq!(this.active_session, Some(id));
            assert_eq!(this.sessions[0].activity, SessionActivity::Exited);
        });
        cx.dispatch_action(CloseSession);
        assert!(
            !cx.has_pending_prompt(),
            "a finished session closes without asking"
        );
        view.read_with(&cx, |this, _| assert!(this.sessions.is_empty()));
    }

    #[gpui::test]
    async fn closing_the_window_asks_while_agents_run(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), &mut *cx);
        assert!(cx.simulate_close(), "an empty window closes at once");

        add_session(&view, Harness::ClaudeCode, "refactor", &mut cx);
        assert!(!cx.simulate_close());
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        view.read_with(&cx, |this, _| assert_eq!(this.sessions.len(), 1));

        view.update(&mut cx, |this, _| {
            this.sessions[0].activity = SessionActivity::Exited
        });
        assert!(cx.simulate_close(), "nothing runs, so nothing is asked");
    }
}
