use super::*;

/// Services for windows the code under test opens itself.
pub(crate) struct TestServices(pub(crate) Arc<dyn Fn() -> AgentsServices>);

impl Global for TestServices {}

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

/// Drives the window with the shortcuts of the shipped keymap, so a binding
/// that another one shadows fails here.
mod keyboard {
    use super::super::*;
    use super::TestServices;
    use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
    use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};
    use project::Project;
    use serde_json::{Value, json};
    use settings::KeymapFileLoadResult;

    /// An agent that finishes "quick" prompts at once and keeps working on
    /// others until it is cancelled, so a turn can be watched while it runs.
    fn slow_agent() -> Arc<FakeLauncher> {
        let running_turn = Arc::new(parking_lot::Mutex::new(None::<Value>));
        Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
                    Some("session/prompt") => {
                        let text = message["params"]["prompt"][0]["text"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string();
                        if text.contains("quick") {
                            agent.update(
                                "s",
                                json!({"sessionUpdate": "tool_call", "toolCallId": "edit",
                                "title": "Edit a.rs", "kind": "edit", "status": "completed",
                                "content": [{"type": "diff", "path": "/code/app/a.rs",
                                    "oldText": "a\n", "newText": "b\n"}]}),
                            );
                            agent.respond(id, json!({"stopReason": "end_turn"}));
                        } else {
                            *running_turn.lock() = Some(id.clone());
                        }
                    }
                    Some("session/cancel") => {
                        if let Some(turn) = running_turn.lock().take() {
                            agent.respond(&turn, json!({"stopReason": "cancelled"}));
                        }
                    }
                    _ => {}
                }
            },
        ))
    }

    struct Setup {
        launcher: Arc<FakeLauncher>,
        code_window: AnyWindowHandle,
    }

    async fn setup(cx: &mut TestAppContext) -> Setup {
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            release_channel::init(semver::Version::new(0, 0, 0), cx);
            editor::init(cx);
            workspace::init(app_state.clone(), cx);
            crate::init(cx);
            AppState::set_global(app_state.clone(), cx);
            let bindings = match settings::KeymapFile::load(
                include_str!("../../../assets/keymaps/default-macos.json"),
                cx,
            ) {
                KeymapFileLoadResult::Success { key_bindings }
                | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
                KeymapFileLoadResult::JsonParseFailure { error } => {
                    panic!("the default keymap does not parse: {error}")
                }
            };
            cx.bind_keys(bindings);
            app_state
        });
        let launcher = slow_agent();
        cx.update(|cx| {
            let launcher = launcher.clone();
            cx.set_global(TestServices(Arc::new(move || AgentsServices {
                commands: crate::usage::tests::FakeCommands::new([]),
                launcher: launcher.clone(),
                usage_environment: crate::usage::UsageEnvironment {
                    home: PathBuf::from("/home/nobody"),
                    claude_config_dir: None,
                    codex_home: None,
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
        code_window
            .update(cx, |multi_workspace, window, cx| {
                let workspace = multi_workspace.workspace().clone();
                let pane = workspace.read(cx).active_pane().clone();
                window.focus(&pane.focus_handle(cx), cx);
                window.activate_window();
            })
            .expect("the code window is open");
        cx.run_until_parked();
        Setup {
            launcher,
            code_window: code_window.into(),
        }
    }

    fn agents_window(cx: &mut TestAppContext) -> WindowHandle<AgentsWindow> {
        cx.update(|cx| {
            cx.try_global::<GlobalAgentsWindow>()
                .map(|GlobalAgentsWindow(handle)| *handle)
                .expect("the agents window is open")
        })
    }

    fn active_window(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
        cx.update(|cx| cx.active_window())
    }

    fn press(window: AnyWindowHandle, keystrokes: &str, cx: &mut TestAppContext) {
        VisualTestContext::from_window(window, cx).simulate_keystrokes(keystrokes);
        cx.run_until_parked();
    }

    fn type_text(window: AnyWindowHandle, text: &str, cx: &mut TestAppContext) {
        VisualTestContext::from_window(window, cx).simulate_input(text);
        cx.run_until_parked();
    }

    fn read<R>(
        handle: WindowHandle<AgentsWindow>,
        cx: &mut TestAppContext,
        read: impl FnOnce(&AgentsWindow, &App) -> R,
    ) -> R {
        handle
            .read_with(cx, |this, cx| read(this, cx))
            .expect("the agents window is open")
    }

    fn composer_text(handle: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> String {
        read(handle, cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .view
                .read(cx)
                .composer()
                .read(cx)
                .text(cx)
        })
    }

    fn user_messages(handle: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> Vec<String> {
        read(handle, cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .thread
                .read(cx)
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    thread::ThreadEntry::User { text } => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        })
    }

    fn install_kiro(handle: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) {
        handle
            .update(cx, |this, _, _| {
                this.installed = vec![(
                    Harness::KiroCli,
                    Some(AgentCommand {
                        program: PathBuf::from("/bin/kiro-cli"),
                        arguments: vec!["acp".to_string()],
                        environment: Vec::new(),
                    }),
                )];
                this.selected_harness = Harness::KiroCli;
            })
            .expect("the agents window is open");
    }

    #[gpui::test]
    async fn cmd_i_flips_between_the_code_and_the_agents(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        assert_eq!(active_window(cx), Some(code_window));

        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        assert_eq!(active_window(cx), Some(agents.into()));
        read(agents, cx, |this, _| {
            assert_eq!(this.folders, [PathBuf::from("/code/app")]);
            assert_eq!(this.selected_folder, Some(PathBuf::from("/code/app")));
        });

        press(agents.into(), "cmd-i", cx);
        assert_eq!(active_window(cx), Some(code_window));

        press(code_window, "cmd-i", cx);
        assert_eq!(
            agents_window(cx),
            agents,
            "the open agents window is reused"
        );
        assert_eq!(active_window(cx), Some(agents.into()));
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn cmd_i_reopens_the_code_when_its_window_is_gone(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        code_window
            .update(cx, |_, window, _| window.remove_window())
            .expect("the code window is open");
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);

        press(agents.into(), "cmd-i", cx);
        let code_windows = cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter_map(|handle| handle.downcast::<MultiWorkspace>())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            code_windows.len(),
            1,
            "the folder opens in a new code window"
        );
        let folders = code_windows[0]
            .read_with(cx, |multi_workspace, cx| {
                multi_workspace
                    .workspace()
                    .read(cx)
                    .visible_worktrees(cx)
                    .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                    .collect::<Vec<_>>()
            })
            .expect("the new code window is open");
        assert_eq!(folders, [PathBuf::from("/code/app")]);
    }

    #[gpui::test]
    async fn the_editor_does_not_take_cmd_i(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        let bindings = cx.update(|cx| {
            cx.all_bindings_for_input(&[gpui::Keystroke::parse("cmd-i").expect("a keystroke")])
                .into_iter()
                .map(|binding| binding.action().name().to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(bindings, ["agents_window::ToggleAgentsWindow"]);
        press(code_window, "cmd-i", cx);
        assert_eq!(active_window(cx), Some(agents_window(cx).into()));
    }

    #[gpui::test]
    async fn sessions_are_driven_from_the_keyboard(cx: &mut TestAppContext) {
        let Setup {
            code_window,
            launcher,
        } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);

        type_text(window, "first task", cx);
        press(window, "cmd-enter", cx);
        assert_eq!(user_messages(agents, cx), ["first task"]);
        assert_eq!(launcher.launched.lock().len(), 1);

        press(window, "cmd-n", cx);
        read(agents, cx, |this, _| assert_eq!(this.active_session, None));
        type_text(window, "second task", cx);
        press(window, "cmd-enter", cx);
        assert_eq!(user_messages(agents, cx), ["second task"]);

        let active = |cx: &mut TestAppContext| read(agents, cx, |this, _| this.active_session);
        let ids = read(agents, cx, |this, _| {
            this.sessions
                .iter()
                .map(|session| session.id)
                .collect::<Vec<_>>()
        });
        assert_eq!(active(cx), Some(ids[0]));
        press(window, "cmd-shift-]", cx);
        assert_eq!(active(cx), Some(ids[1]));
        press(window, "cmd-shift-]", cx);
        assert_eq!(active(cx), Some(ids[0]));
        press(window, "cmd-shift-[", cx);
        assert_eq!(active(cx), Some(ids[1]));
        assert_eq!(user_messages(agents, cx), ["first task"]);

        press(window, "cmd-w", cx);
        let visual = VisualTestContext::from_window(window, cx);
        assert!(
            visual.has_pending_prompt(),
            "a working agent is not stopped silently"
        );
        visual.simulate_prompt_answer("Stop Agent");
        cx.run_until_parked();
        read(agents, cx, |this, _| {
            assert_eq!(this.sessions.len(), 1);
            assert_eq!(this.active_session, Some(ids[0]));
        });
    }

    #[gpui::test]
    async fn the_composer_sends_with_enter_and_stops_with_escape(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        type_text(window, "quick fix", cx);
        press(window, "cmd-enter", cx);

        type_text(window, "line one", cx);
        press(window, "shift-enter", cx);
        type_text(window, "line two", cx);
        assert_eq!(composer_text(agents, cx), "line one\nline two");
        press(window, "enter", cx);
        assert_eq!(composer_text(agents, cx), "");
        assert_eq!(
            user_messages(agents, cx),
            ["quick fix", "line one\nline two"]
        );
        let status = |cx: &mut TestAppContext| {
            read(agents, cx, |this, cx| {
                this.active_session()
                    .expect("a session is active")
                    .thread
                    .read(cx)
                    .status
                    .clone()
            })
        };
        assert!(matches!(status(cx), ThreadStatus::Working { .. }));

        press(window, "escape", cx);
        assert_eq!(status(cx), ThreadStatus::Idle, "escape stops the turn");

        press(window, "enter", cx);
        assert_eq!(
            user_messages(agents, cx).len(),
            2,
            "an empty composer sends nothing"
        );

        let review_open = |cx: &mut TestAppContext| {
            read(agents, cx, |this, cx| {
                this.active_session()
                    .expect("a session is active")
                    .view
                    .read(cx)
                    .review_open
            })
        };
        assert!(!review_open(cx));
        press(window, "cmd-shift-r", cx);
        assert!(review_open(cx));
        press(window, "cmd-shift-r", cx);
        assert!(!review_open(cx));
    }

    #[gpui::test]
    async fn slash_commands_are_offered_while_typing(cx: &mut TestAppContext) {
        let Setup {
            code_window,
            launcher,
        } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        press(window, "cmd-enter", cx);
        launcher.agent().update(
            "s",
            json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                {"name": "compact", "description": "Summarize the conversation"},
                {"name": "clear", "description": "Start over"},
                {"name": "model", "description": "Pick a model"},
            ]}),
        );
        cx.run_until_parked();

        let offered = |cx: &mut TestAppContext| {
            read(agents, cx, |this, cx| {
                this.active_session()
                    .expect("a session is active")
                    .view
                    .read(cx)
                    .matching_commands(cx)
                    .into_iter()
                    .map(|command| command.name.to_string())
                    .collect::<Vec<_>>()
            })
        };
        type_text(window, "/", cx);
        assert_eq!(offered(cx), ["compact", "clear", "model"]);
        type_text(window, "c", cx);
        assert_eq!(offered(cx), ["compact", "clear"]);
        type_text(window, "l", cx);
        assert_eq!(offered(cx), ["clear"]);
        type_text(window, " now", cx);
        assert!(
            offered(cx).is_empty(),
            "the menu closes once arguments start"
        );
        press(window, "enter", cx);
        assert_eq!(user_messages(agents, cx), ["/cl now"]);
    }
}
