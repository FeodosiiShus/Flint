use super::*;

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

#[test]
fn tool_steps_read_like_a_log_of_what_happened() {
    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
    let tool = |kind, status, paths: &[&str]| thread::ToolEntry {
        id: "tool".into(),
        title: "pnpm test".into(),
        kind,
        status,
        paths: paths.iter().map(PathBuf::from).collect(),
        diffs: Vec::new(),
        output: None,
    };
    let label = |entry: thread::ToolEntry| thread_view::tool_label(&entry).to_string();
    assert_eq!(
        label(tool(
            ToolKind::Read,
            ToolCallStatus::Completed,
            &["/a/src/invoice.ts"]
        )),
        "Read invoice.ts"
    );
    assert_eq!(
        label(tool(
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/a/invoice.ts", "/a/currency.ts", "/b/invoice.ts"]
        )),
        "Edited invoice.ts, currency.ts"
    );
    assert_eq!(
        label(tool(ToolKind::Execute, ToolCallStatus::Completed, &[])),
        "Ran pnpm test"
    );
    assert_eq!(
        label(tool(ToolKind::Execute, ToolCallStatus::InProgress, &[])),
        "pnpm test"
    );
    assert_eq!(
        label(tool(ToolKind::Edit, ToolCallStatus::Failed, &["/a/x.rs"])),
        "pnpm test"
    );
}

#[test]
fn diffs_list_changed_lines_by_hunk() {
    let diff = thread::FileDiff {
        path: PathBuf::from("/a/x.txt"),
        old_text: Some("one\ntwo\nthree\n".to_string()),
        new_text: "one\n2\nthree\nfour\n".to_string(),
    };
    use thread::DiffLine::*;
    assert_eq!(
        diff.lines(),
        [
            Hunk("@@ -1,3 +1,4 @@".to_string()),
            Context("one".to_string()),
            Removed("two".to_string()),
            Added("2".to_string()),
            Context("three".to_string()),
            Added("four".to_string()),
        ]
    );
    assert_eq!(diff.line_counts(), (2, 1));
    let new_file = thread::FileDiff {
        path: PathBuf::from("/a/new.txt"),
        old_text: None,
        new_text: "hello\n".to_string(),
    };
    assert_eq!(new_file.line_counts(), (1, 0));
}

mod window {
    use super::super::*;
    use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
    use gpui::{TestAppContext, VisualTestContext};
    use serde_json::{Value, json};

    fn init(cx: &mut TestAppContext) -> Arc<AppState> {
        cx.update(|cx| {
            let app_state = AppState::test(cx);
            editor::init(cx);
            app_state
        })
    }

    /// An agent that replies to every prompt with what it was asked.
    fn echo_agent() -> Arc<FakeLauncher> {
        Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        agent.respond(id, json!({"sessionId": "session-1"}));
                        agent.update(
                        "session-1",
                        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                            {"name": "compact", "description": "Summarize the conversation"},
                            {"name": "context", "description": "Show what is in context"},
                            {"name": "model", "description": "Pick a model"},
                        ]}),
                    );
                    }
                    Some("session/prompt") => {
                        let text = message["params"]["prompt"][0]["text"].clone();
                        agent.update(
                        "session-1",
                        json!({"sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": format!("echo: {}", text.as_str().unwrap_or_default())}}),
                    );
                        agent.respond(id, json!({"stopReason": "end_turn"}));
                    }
                    _ => {}
                }
            },
        ))
    }

    fn open(
        app_state: Arc<AppState>,
        folders: Vec<PathBuf>,
        launcher: Arc<FakeLauncher>,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let services = AgentsServices {
            commands: crate::usage::tests::FakeCommands::new([]),
            launcher,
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

    fn kiro_command() -> AgentCommand {
        AgentCommand {
            program: PathBuf::from("/bin/kiro-cli"),
            arguments: vec!["acp".to_string()],
            environment: Vec::new(),
        }
    }

    fn add_session(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        prompt: &str,
        cx: &mut VisualTestContext,
    ) -> SessionId {
        let id = view.update_in(cx, |this, window, cx| {
            let thread = this.start_thread(
                StartOptions {
                    harness,
                    command: kiro_command(),
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    client_version: "0.0.0".to_string(),
                },
                Some(prompt.to_string()),
                cx,
            );
            this.add_session(
                NewAgentSession {
                    harness,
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
        cx.run_until_parked();
        id
    }

    fn titles(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, cx| {
            this.sessions
                .iter()
                .map(|session| session.thread.read(cx).title.to_string())
                .collect()
        })
    }

    fn transcript(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            session
                .thread
                .read(cx)
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    thread::ThreadEntry::User { text } => Some(format!("user: {text}")),
                    thread::ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
                    _ => None,
                })
                .collect()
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
            echo_agent(),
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
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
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
    async fn a_missing_harness_is_explained_instead_of_started(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = echo_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.selected_harness = Harness::Omp;
            this.start_session(&StartSession, window, cx);
        });
        view.read_with(&cx, |this, _| {
            let error = this.error.as_deref().unwrap_or_default();
            assert!(error.contains("omp was not found"), "{error}");
            assert!(this.sessions.is_empty());
        });
        assert!(launcher.launched.lock().is_empty());
    }

    #[gpui::test]
    async fn a_started_session_chats_with_the_agent(cx: &mut TestAppContext) {
        let app_state = init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": ""}}))
            .await;
        let launcher = echo_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();

        view.update_in(&mut cx, |this, window, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
            this.prompt_editor.update(cx, |editor, cx| {
                editor.set_text("fix the build", window, cx)
            });
        });
        cx.dispatch_action(StartSession);
        cx.run_until_parked();

        assert_eq!(titles(&view, &mut cx), ["fix the build"]);
        assert_eq!(
            transcript(&view, &mut cx),
            ["user: fix the build", "agent: echo: fix the build"]
        );
        let (command, directory) = launcher.launched.lock()[0].clone();
        assert_eq!(command, kiro_command());
        assert_eq!(directory, PathBuf::from("/code/app"));
        view.read_with(&cx, |this, cx| {
            assert!(this.prompt_editor.read(cx).text(cx).is_empty());
            assert!(this.error.is_none());
        });

        let thread_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        thread_view.update_in(&mut cx, |thread_view, window, cx| {
            thread_view
                .composer()
                .update(cx, |editor, cx| editor.set_text("/co", window, cx));
            let commands = thread_view
                .matching_commands(cx)
                .into_iter()
                .map(|command| command.name.to_string())
                .collect::<Vec<_>>();
            assert_eq!(commands, ["compact", "context"]);
            thread_view.composer().update(cx, |editor, cx| {
                editor.set_text("and add a test", window, cx)
            });
            assert!(thread_view.matching_commands(cx).is_empty());
        });
        cx.dispatch_action(SendMessage);
        cx.run_until_parked();
        assert_eq!(
            transcript(&view, &mut cx),
            [
                "user: fix the build",
                "agent: echo: fix the build",
                "user: and add a test",
                "agent: echo: and add a test",
            ]
        );
        thread_view.read_with(&cx, |thread_view, cx| {
            assert!(thread_view.composer().read(cx).text(cx).is_empty());
        });
    }

    #[gpui::test]
    async fn every_kind_of_step_renders(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "s", "configOptions": [{
                        "id": "model", "name": "Model", "category": "model", "type": "select",
                        "currentValue": "auto",
                        "options": [{"value": "auto", "name": "Auto"}, {"value": "opus", "name": "Opus"}],
                    }]}),
                ),
                Some("session/prompt") => {
                    for update in [
                        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Looking"}}),
                        json!({"sessionUpdate": "plan", "entries": [
                            {"content": "Edit", "priority": "high", "status": "in_progress"},
                            {"content": "Test", "priority": "high", "status": "pending"},
                        ]}),
                        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit a.rs",
                            "kind": "edit", "status": "completed",
                            "content": [{"type": "diff", "path": "/code/app/a.rs", "oldText": "a\n", "newText": "b\n"}]}),
                        json!({"sessionUpdate": "tool_call", "toolCallId": "run", "title": "cargo test",
                            "kind": "execute", "status": "in_progress",
                            "content": [{"type": "content", "content": {"type": "text", "text": "running 3 tests"}}]}),
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "# Done\n\n```rust\nfn main() {}\n```"}}),
                        json!({"sessionUpdate": "usage_update", "used": 9000, "size": 100000}),
                    ] {
                        agent.update("s", update);
                    }
                    agent.ask(
                        "approve",
                        "session/request_permission",
                        json!({"sessionId": "s",
                            "toolCall": {"toolCallId": "run", "title": "cargo test"},
                            "options": [
                                {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
                            ]}),
                    );
                }
                _ => {}
            }
            },
        ));
        let (view, mut cx) = open(app_state, Vec::new(), launcher, cx);
        add_session(&view, Harness::KiroCli, "change a.rs", &mut cx);
        let thread_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        thread_view.update(&mut cx, |thread_view, cx| {
            thread_view.review_open = true;
            for index in 0..8 {
                thread_view.expanded_entries.insert(index);
            }
            cx.notify();
        });
        cx.simulate_resize(gpui::size(px(1280.), px(820.)));
        cx.run_until_parked();
        view.read_with(&cx, |this, cx| {
            let thread = this.sessions[0].thread.read(cx);
            assert_eq!(thread.status, ThreadStatus::NeedsApproval);
            assert_eq!(thread.changed_files().len(), 1);
            assert_eq!(
                thread.context.as_ref().map(|context| context.percent()),
                Some(9)
            );
        });

        cx.dispatch_action(StopTurn);
        cx.run_until_parked();
        view.read_with(&cx, |this, cx| {
            assert!(this.sessions[0].thread.read(cx).permissions.is_empty());
        });
    }

    #[gpui::test]
    async fn opening_again_adds_the_workspace_folders_first(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/a")], echo_agent(), cx);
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
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
        let second = add_session(&view, Harness::Codex, "second", &mut cx);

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
    async fn a_stopped_agent_keeps_its_chat(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = echo_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::Codex, "build", &mut cx);

        launcher.agent().exit();
        cx.run_until_parked();

        view.read_with(&cx, |this, cx| {
            assert_eq!(this.active_session, Some(id));
            let thread = this.sessions[0].thread.read(cx);
            assert!(matches!(thread.status, ThreadStatus::Closed(_)));
            assert_eq!(thread.entries.len(), 2, "the chat stays readable");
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
        let launcher = echo_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        assert!(cx.simulate_close(), "an empty window closes at once");

        add_session(&view, Harness::ClaudeCode, "refactor", &mut cx);
        assert!(!cx.simulate_close());
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        view.read_with(&cx, |this, _| assert_eq!(this.sessions.len(), 1));

        launcher.agent().exit();
        cx.run_until_parked();
        assert!(cx.simulate_close(), "nothing runs, so nothing is asked");
    }
}
