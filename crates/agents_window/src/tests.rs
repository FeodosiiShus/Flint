use super::*;

/// Services for windows the code under test opens itself.
pub(crate) struct TestServices(pub(crate) Arc<dyn Fn() -> AgentsServices>);

impl Global for TestServices {}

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
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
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

pub(crate) mod window {
    use super::super::*;
    use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
    use gpui::{TestAppContext, VisualTestContext};
    use serde_json::{Value, json};

    pub(crate) fn init(cx: &mut TestAppContext) -> Arc<AppState> {
        cx.update(|cx| {
            let app_state = AppState::test(cx);
            cx.set_global(db::AppDatabase::test_new());
            editor::init(cx);
            for keymap in [
                include_str!("../../../assets/keymaps/default-macos.json"),
                include_str!("../../../assets/keymaps/macos/jetbrains.json"),
                include_str!("../../../assets/keymaps/specific-overrides-macos.json"),
            ] {
                let bindings = match settings::KeymapFile::load(keymap, cx) {
                    settings::KeymapFileLoadResult::Success { key_bindings }
                    | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
                        key_bindings
                    }
                    settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                        panic!("the keymap does not parse: {error}")
                    }
                };
                cx.bind_keys(bindings);
            }
            app_state
        })
    }

    /// An agent that replies to every prompt with what it was asked.
    pub(crate) fn echo_agent() -> Arc<FakeLauncher> {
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

    pub(crate) fn open(
        app_state: Arc<AppState>,
        folders: Vec<PathBuf>,
        launcher: Arc<dyn crate::acp::AgentLauncher>,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let services = AgentsServices {
            commands: crate::usage::tests::FakeCommands::new([]),
            launcher,
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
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

    pub(crate) fn add_session(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        prompt: &str,
        cx: &mut VisualTestContext,
    ) -> ThreadId {
        let id = view.update_in(cx, |this, window, cx| {
            let thread = this.start_thread(
                StartOptions {
                    harness,
                    command: kiro_command(),
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".to_string(),
                },
                Some(prompt.to_string()),
                cx,
            );
            this.add_session(
                NewAgentSession {
                    harness,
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
    async fn no_harness_is_reported_missing_before_detection_ends(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        view.update_in(&mut cx, |this, window, cx| {
            this.harnesses_detected = false;
            this.start_session(&StartSession, window, cx);
            assert_eq!(this.error, None);
            assert!(this.start_when_detected);
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        assert_eq!(cx.debug_bounds("missing-harness"), None);

        view.update(&mut cx, |this, cx| this.detect_harnesses(cx));
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        assert!(cx.debug_bounds("missing-harness").is_some());
        view.read_with(&cx, |this, _| {
            assert!(this.harnesses_detected);
            assert!(!this.start_when_detected);
            assert_eq!(
                this.error,
                Some(missing_harness_message(this.selected_harness)),
                "the start that waited goes ahead and says why it cannot"
            );
        });
    }

    #[gpui::test]
    async fn tab_reaches_every_control_of_the_start_page(cx: &mut TestAppContext) {
        // A button is pressed when the key comes back up.
        fn press_enter(cx: &mut VisualTestContext) {
            cx.simulate_keystrokes("enter");
            cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("enter").expect("the key is known"),
            });
        }

        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            for (_, command) in &mut this.installed {
                *command = Some(kiro_command());
            }
            this.select_harness(Harness::KiroCli, cx);
            window.focus(&this.focus_handle(cx), cx);
        });
        draw_agents_window(&mut cx);

        for harness in Harness::ALL {
            cx.simulate_keystrokes("tab");
            draw_agents_window(&mut cx);
            press_enter(&mut cx);
            draw_agents_window(&mut cx);
            assert_eq!(
                view.read_with(&cx, |this, _| this.selected_harness),
                harness,
                "Enter chooses the focused harness"
            );
        }
        for _ in Harness::ALL {
            cx.simulate_keystrokes("shift-tab");
            draw_agents_window(&mut cx);
        }
        cx.simulate_input("typed");
        view.read_with(&cx, |this, cx| {
            assert_eq!(
                this.prompt_editor.read(cx).text(cx),
                "typed",
                "Shift+Tab goes back to the prompt, which Tab left untouched"
            );
        });

        for _ in Harness::ALL {
            cx.simulate_keystrokes("tab");
            draw_agents_window(&mut cx);
        }
        cx.simulate_keystrokes("tab");
        press_enter(&mut cx);
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.sessions.len(), 1, "Enter on Start starts the session");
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
    async fn a_new_session_is_there_before_its_checkout_is_read(cx: &mut TestAppContext) {
        let app_state = init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": ""}}))
            .await;
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
            this.prompt_editor.update(cx, |editor, cx| {
                editor.set_text("fix the build", window, cx)
            });
            this.start_session(&StartSession, window, cx);
            assert_eq!(
                this.sessions.len(),
                1,
                "the new session is shown without waiting for its checkout"
            );
            assert!(this.active_session.is_some());
        });
        cx.run_until_parked();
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
                .composer_area
                .read(cx)
                .matching_commands(cx)
                .into_iter()
                .map(|command| command.name.to_string())
                .collect::<Vec<_>>();
            // The agent's own commands come first, then Kiro's terminal ones.
            assert_eq!(commands, ["compact", "context", "code", "config", "copy"]);
            thread_view.composer().update(cx, |editor, cx| {
                editor.set_text("and add a test", window, cx)
            });
            assert!(
                thread_view
                    .composer_area
                    .read(cx)
                    .matching_commands(cx)
                    .is_empty()
            );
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

    pub(crate) fn attaching_agent() -> Arc<FakeLauncher> {
        Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(
                        id,
                        json!({"protocolVersion": 1, "agentCapabilities": {
                            "promptCapabilities": {"image": true, "embeddedContext": true}}}),
                    ),
                    Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        ))
    }

    pub(crate) fn sent_prompts(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
        launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| method(message) == Some("session/prompt"))
            .map(|message| message["params"]["prompt"].clone())
            .collect()
    }

    fn block_types(prompt: &Value) -> Vec<String> {
        prompt
            .as_array()
            .expect("the prompt has blocks")
            .iter()
            .filter_map(|block| block["type"].as_str().map(str::to_string))
            .collect()
    }

    pub(crate) fn choose_harness(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        cx: &mut VisualTestContext,
    ) {
        view.update(cx, |this, cx| {
            this.installed = Harness::ALL
                .iter()
                .map(|harness| (*harness, Some(kiro_command())))
                .collect();
            this.selected_harness = harness;
            cx.notify();
        });
        cx.run_until_parked();
    }

    pub(crate) fn prompt_text(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
    }

    pub(crate) fn draw(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    pub(crate) fn painted(cx: &mut VisualTestContext, selector: &str) -> bool {
        draw(cx);
        cx.debug_bounds_with_prefix(selector)
            .into_iter()
            .any(|(name, _)| name.as_str() == selector)
    }

    fn external_paths(paths: &[&str]) -> gpui::ExternalPaths {
        gpui::ExternalPaths(paths.iter().map(PathBuf::from).collect())
    }

    fn copied_files(paths: &[&str]) -> gpui::ClipboardItem {
        gpui::ClipboardItem {
            entries: vec![
                gpui::ClipboardEntry::ExternalPaths(external_paths(paths)),
                gpui::ClipboardEntry::String(gpui::ClipboardString::new("file name".to_string())),
            ],
        }
    }

    #[gpui::test]
    async fn the_start_page_sends_pictures_and_mentioned_files_to_every_agent(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"notes.txt": "notes"}))
            .await;
        let launcher = attaching_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();

        for harness in Harness::ALL {
            choose_harness(&view, harness, &mut cx);
            cx.simulate_input("Compare ");
            cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                b"png".to_vec(),
            )));
            cx.simulate_keystrokes("cmd-v");
            cx.write_to_clipboard(copied_files(&["/code/app/notes.txt"]));
            cx.simulate_keystrokes("cmd-v");
            cx.run_until_parked();
            assert_eq!(
                prompt_text(&view, &mut cx),
                "Compare [Image #1] @notes.txt ",
                "{harness:?}"
            );
            assert!(painted(&mut cx, "attached-image-1"));
            cx.simulate_keystrokes("cmd-enter");
            cx.run_until_parked();

            let sent = sent_prompts(&launcher);
            assert_eq!(sent.len(), 1, "{harness:?}");
            assert_eq!(
                sent[0][0],
                json!({"type": "text", "text": "Compare [Image #1] @notes.txt "})
            );
            let expected: &[&str] = if harness == Harness::Omp {
                &["text", "image"]
            } else {
                &["text", "resource", "image"]
            };
            assert_eq!(block_types(&sent[0]), expected, "{harness:?}");
            let shown_images = view.read_with(&cx, |this, cx| {
                this.active_session()
                    .expect("a session is active")
                    .thread
                    .read(cx)
                    .entries
                    .user_images(0)
                    .map(<[_]>::len)
            });
            assert_eq!(shown_images, Some(1), "{harness:?}");
            assert!(painted(&mut cx, "sent-image-0-1"), "{harness:?}");

            cx.dispatch_action(NewSession);
            cx.run_until_parked();
            assert_eq!(prompt_text(&view, &mut cx), "");
            assert!(!painted(&mut cx, "attached-image-1"));
        }
    }

    #[gpui::test]
    async fn files_dropped_or_picked_on_the_start_page_join_the_first_message(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({"docs": {"a b.txt": "notes"}}))
            .await;
        fs.insert_tree(
            "/outside",
            json!({"report.txt": "report", "shot.png": "png"}),
        )
        .await;
        let launcher = attaching_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        choose_harness(&view, Harness::Codex, &mut cx);
        cx.simulate_input("Read ");

        draw(&mut cx);
        let start_button = cx
            .debug_bounds("start-agent-session")
            .expect("the card is painted");
        let position = gpui::point(start_button.left() - gpui::px(40.), start_button.center().y);
        cx.simulate_event(gpui::FileDropEvent::Entered {
            position,
            paths: external_paths(&["/code/app/docs/a b.txt", "/outside/shot.png"]),
        });
        draw(&mut cx);
        cx.simulate_event(gpui::FileDropEvent::Submit { position });
        cx.run_until_parked();
        assert_eq!(
            prompt_text(&view, &mut cx),
            "Read @\"docs/a b.txt\" [Image #1] "
        );

        click_painted("attach-files", &mut cx);
        draw(&mut cx);
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && options.multiple && !options.directories);
            Some(vec!["/outside/report.txt".into()])
        });
        cx.run_until_parked();

        let mut tiff = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut tiff, image::ImageFormat::Tiff)
            .expect("a picture encodes");
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Tiff,
            tiff.into_inner(),
        )));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        assert_eq!(
            prompt_text(&view, &mut cx),
            "Read @\"docs/a b.txt\" [Image #1] @/outside/report.txt [Image #2] "
        );

        click_painted("remove-attached-image-1", &mut cx);
        assert!(!painted(&mut cx, "attached-image-1"));
        assert!(painted(&mut cx, "attached-image-2"));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("thanks".to_string()));
        cx.simulate_keystrokes("cmd-v");
        assert_eq!(
            prompt_text(&view, &mut cx),
            "Read @\"docs/a b.txt\" @/outside/report.txt [Image #2] thanks"
        );
        cx.simulate_keystrokes("cmd-enter");
        cx.run_until_parked();

        let sent = sent_prompts(&launcher);
        assert_eq!(
            block_types(&sent[0]),
            ["text", "resource", "resource", "image"]
        );
        assert_eq!(
            sent[0][1]["resource"]["uri"],
            json!("file:///code/app/docs/a%20b.txt")
        );
        assert_eq!(
            sent[0][2]["resource"]["uri"],
            json!("file:///outside/report.txt")
        );
        assert_eq!(sent[0][3]["mimeType"], json!("image/png"));
        assert!(
            sent[0][3]["data"]
                .as_str()
                .is_some_and(|data| data.starts_with("iVBORw0KGgo")),
            "a TIFF arrives as PNG"
        );
    }

    #[gpui::test]
    async fn send_path_accepts_open_command_suggestion_instead_of_sending_partial_text(
        cx: &mut TestAppContext,
    ) {
        use crate::thread_view::Completes as _;
        let app_state = init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": ""}}))
            .await;
        let launcher = echo_agent();
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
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
            thread_view.composer_area.update(cx, |composer_area, cx| {
                composer_area.update_suggestions(cx);
                assert!(composer_area.has_open_suggestions(cx));
                composer_area.send_or_accept_suggestion(window, cx);
            });
        });

        thread_view.read_with(&cx, |thread_view, cx| {
            assert!(!thread_view.composer_area.read(cx).has_open_suggestions(cx));
            let text = thread_view.composer().read(cx).text(cx);
            assert_eq!(text, "/compact ");
        });
        assert_eq!(
            transcript(&view, &mut cx),
            ["user: fix the build", "agent: echo: fix the build"]
        );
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
        let thread = view.update_in(&mut cx, |this, window, cx| {
            let thread = this.start_thread(
                StartOptions {
                    harness: Harness::KiroCli,
                    command: kiro_command(),
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".to_string(),
                },
                None,
                cx,
            );
            assert!(!thread.read(cx).approves_all_tools());
            this.add_session(
                NewAgentSession {
                    harness: Harness::KiroCli,
                    project: PathBuf::from("/code/app"),
                    directory: PathBuf::from("/code/app"),
                    branch: None,
                    is_linked_worktree: false,
                    thread: thread.clone(),
                },
                window,
                cx,
            );
            thread
        });
        cx.run_until_parked();
        view.update_in(&mut cx, |_, _, cx| {
            thread.update(cx, |thread, cx| thread.send("change a.rs".into(), cx));
        });
        cx.run_until_parked();
        let thread_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        thread_view.update(&mut cx, |thread_view, cx| {
            thread_view.review_open = true;
            thread_view.timeline.update(cx, |timeline, cx| {
                for index in 0..8 {
                    timeline.toggle_entry(index, cx);
                }
            });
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
    async fn a_video_stops_when_another_session_is_shown(cx: &mut TestAppContext) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let folder = tempfile::tempdir().expect("a temporary folder");
        let video = folder.path().join("demo.webm");
        let clip = include_bytes!("../test_data/red_then_blue.webm");
        std::fs::write(&video, clip).expect("the video is written");
        let fs = app_state.fs.as_fake();
        fs.create_dir(folder.path())
            .await
            .expect("the folder is made");
        fs.insert_file(&video, clip.to_vec()).await;
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
        let second = add_session(&view, Harness::Codex, "second", &mut cx);
        let inspector = view.update_in(&mut cx, |this, window, cx| {
            this.activate_session(Some(first), window, cx);
            let session = this.active_session().expect("a session is shown");
            let inspector = session.view.clone().update(cx, |view, cx| {
                view.toggle_review(&ToggleReview, window, cx);
                view.review_panel().cloned()
            });
            let inspector = inspector.expect("the panel is open");
            inspector.update(cx, |inspector, cx| inspector.open_file(video, window, cx));
            inspector
        });
        cx.run_until_parked();
        draw(&mut cx);
        click_painted("video-play-pause", &mut cx);
        assert!(inspector.read_with(&cx, |inspector, cx| inspector.is_playing(cx)));

        view.update_in(&mut cx, |this, window, cx| {
            this.activate_session(Some(second), window, cx)
        });
        cx.run_until_parked();
        assert!(!inspector.read_with(&cx, |inspector, cx| inspector.is_playing(cx)));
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
            !cx.has_pending_prompt(),
            "no turn runs, and the history keeps the session"
        );
        assert_eq!(titles(&view, &mut cx), ["second"]);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));

        cx.dispatch_action(NewSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, None));
        cx.dispatch_action(NextSession);
        view.read_with(&cx, |this, _| assert_eq!(this.active_session, Some(second)));
    }

    #[gpui::test]
    async fn a_hidden_session_shows_its_text_at_once(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let handles: Arc<parking_lot::Mutex<std::collections::HashMap<String, FakeAgentHandle>>> =
            Default::default();
        let launcher = Arc::new(FakeLauncher::new({
            let next_session = parking_lot::Mutex::new(0usize);
            let handles = handles.clone();
            move |message, agent| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        let mut next_session = next_session.lock();
                        *next_session += 1;
                        let session = format!("session-{next_session}");
                        handles.lock().insert(session.clone(), agent.clone());
                        agent.respond(id, json!({"sessionId": session}));
                    }
                    _ => {}
                }
            }
        }));
        let (view, mut cx) = open(app_state, Vec::new(), launcher, cx);
        let hidden = add_session(&view, Harness::KiroCli, "hidden", &mut cx);
        let shown = add_session(&view, Harness::KiroCli, "shown", &mut cx);
        view.read_with(&cx, |this, _| {
            assert_eq!(this.active_session, Some(shown));
        });

        let hidden_handle = handles
            .lock()
            .get("session-1")
            .cloned()
            .expect("the hidden session's agent");
        let say = |text: &str, cx: &mut VisualTestContext| {
            hidden_handle.update(
                "session-1",
                json!({"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text}}),
            );
            cx.run_until_parked();
        };
        say("First. ", &mut cx);
        let hidden_thread = view.read_with(&cx, |this, _| {
            this.session(hidden)
                .expect("the hidden session is there")
                .thread
                .clone()
        });
        let hidden_markdown =
            hidden_thread.read_with(&cx, |thread, _| match thread.entries.last() {
                Some(thread::ThreadEntry::Assistant { markdown, .. }) => markdown.clone(),
                _ => panic!("the hidden session answered"),
            });
        let changes = std::rc::Rc::new(std::cell::Cell::new(0usize));
        cx.update(|_, cx| {
            let changes = changes.clone();
            cx.observe(&hidden_markdown, move |_, _| changes.set(changes.get() + 1))
                .detach();
        });

        let burst = "words that would take steps to show ".repeat(20);
        say("Second. ", &mut cx);
        say(&burst, &mut cx);
        let full = format!("First. Second. {burst}");
        hidden_thread.read_with(&cx, |thread, _| {
            let Some(thread::ThreadEntry::Assistant { text, .. }) = thread.entries.last() else {
                panic!("the hidden session has an answer");
            };
            assert_eq!(text, &full);
        });
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(
                markdown.source().to_string(),
                full,
                "the hidden session is complete at once"
            );
        });
        let after_streaming = changes.get();
        assert!(after_streaming > 0);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            changes.get(),
            after_streaming,
            "no reveal steps run while hidden"
        );
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(markdown.source().to_string(), full);
        });

        cx.dispatch_action(NextSession);
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.active_session, Some(hidden));
        });
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(
                markdown.source().to_string(),
                full,
                "complete in the first frame"
            );
        });
        draw_agents_window(&mut cx);

        say(" Later.", &mut cx);
        let later = format!("{full} Later.");
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_ne!(
                markdown.source().to_string(),
                later,
                "later text is revealed in steps"
            );
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(markdown.source().to_string(), later);
        });

        cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
        cx.run_until_parked();
        let before = changes.get();
        say(" Out of sight.", &mut cx);
        let all = format!("{later} Out of sight.");
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(
                markdown.source().to_string(),
                all,
                "a hidden window takes the text at once"
            );
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            changes.get(),
            before + 1,
            "only the appended text changed the markdown"
        );
        cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        hidden_markdown.read_with(&cx, |markdown, _| {
            assert_eq!(markdown.source().to_string(), all);
        });
    }

    #[gpui::test]
    async fn committed_files_leave_the_changes(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        let dot_git = Path::new("/code/app/.git");
        fake_fs
            .insert_tree(
                "/code/app",
                json!({".git": {}, ".gitignore": "log.txt\n",
                    "a.rs": "one\ntwo\n", "new.rs": "new\n", "log.txt": "log\n"}),
            )
            .await;
        fake_fs.set_head_and_index_for_repo(dot_git, &[("a.rs", "one\n".to_string())]);
        fake_fs
            .insert_tree("/elsewhere", json!({"c.rs": "c\n"}))
            .await;
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::ClaudeCode, "edit", &mut cx);
        let agent = launcher.agent();
        let edit = |call: &str, path: &str, old_text: &str, new_text: &str| {
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
                    "kind": "edit", "status": "completed",
                    "content": [{"type": "diff", "path": path,
                        "oldText": old_text, "newText": new_text}]}),
            )
        };
        let run_command = |call: &str| {
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "git commit",
                    "kind": "execute", "status": "in_progress"}),
            );
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                    "status": "completed"}),
            );
        };
        let changed = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(4));
            cx.run_until_parked();
            view.read_with(cx, |this, cx| {
                let session = this.session(id).expect("the session is there");
                session
                    .thread
                    .read(cx)
                    .changed_files()
                    .into_iter()
                    .map(|file| (file.path.display().to_string(), file.old_text))
                    .collect::<Vec<_>>()
            })
        };
        let file = |path: &str, old_text: &str| (path.to_string(), Some(old_text.to_string()));

        edit("a", "/code/app/a.rs", "one\n", "one\ntwo\n");
        edit("new", "/code/app/new.rs", "", "new\n");
        edit("log", "/code/app/log.txt", "", "log\n");
        edit("outside", "/elsewhere/c.rs", "", "c\n");
        run_command("test");
        let others = [
            file("/code/app/new.rs", ""),
            file("/code/app/log.txt", ""),
            file("/elsewhere/c.rs", ""),
        ];
        let mut all = vec![file("/code/app/a.rs", "one\n")];
        all.extend(others.clone());
        assert_eq!(changed(&mut cx), all);

        fake_fs.set_head_and_index_for_repo(dot_git, &[("a.rs", "one\ntwo\n".to_string())]);
        run_command("commit");
        assert_eq!(changed(&mut cx), others);

        fake_fs
            .insert_file("/code/app/a.rs", b"one\ntwo\nthree\n".to_vec())
            .await;
        edit("again", "/code/app/a.rs", "one\ntwo\n", "one\ntwo\nthree\n");
        crate::sidebar::tests::end_turn(&agent);
        let mut left = others.to_vec();
        left.push(file("/code/app/a.rs", "one\ntwo\n"));
        let mut shown = changed(&mut cx);
        shown.sort();
        left.sort();
        assert_eq!(shown, left);
    }

    #[gpui::test]
    async fn files_that_are_uncommitted_again_come_back(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        let dot_git = Path::new("/code/app/.git");
        fake_fs
            .insert_tree(
                "/code/app",
                json!({".git": {}, "a.rs": "one\ntwo\n", "new.rs": "new\n"}),
            )
            .await;
        let set_head = |files: &[(&str, &str)]| {
            let files = files
                .iter()
                .map(|(path, text)| (*path, text.to_string()))
                .collect::<Vec<_>>();
            fake_fs.set_head_and_index_for_repo(dot_git, &files);
        };
        set_head(&[("a.rs", "one\n")]);
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::ClaudeCode, "edit", &mut cx);
        let agent = launcher.agent();
        for (path, old_text, new_text) in [
            ("/code/app/a.rs", "one\n", "one\ntwo\n"),
            ("/code/app/new.rs", "", "new\n"),
        ] {
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                    "kind": "edit", "status": "completed", "content": [{"type": "diff",
                        "path": path, "oldText": old_text, "newText": new_text}]}),
            );
        }
        crate::sidebar::tests::end_turn(&agent);
        let mut calls = 0;
        // As when the window notices what was done in a terminal.
        let mut changed = |cx: &mut VisualTestContext| {
            calls += 1;
            let call = format!("command-{calls}");
            cx.run_until_parked();
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "git",
                    "kind": "execute", "status": "in_progress"}),
            );
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                    "status": "completed"}),
            );
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(4));
            cx.run_until_parked();
            view.read_with(cx, |this, cx| {
                let session = this.session(id).expect("the session is there");
                let mut files = session
                    .thread
                    .read(cx)
                    .changed_files()
                    .into_iter()
                    .map(|file| (file.path.display().to_string(), file.old_text))
                    .collect::<Vec<_>>();
                files.sort();
                files
            })
        };
        let file = |path: &str, old_text: &str| (path.to_string(), Some(old_text.to_string()));
        let both = [
            file("/code/app/a.rs", "one\n"),
            file("/code/app/new.rs", ""),
        ];
        assert_eq!(changed(&mut cx), both);

        // `git stash -u`
        fake_fs
            .insert_file("/code/app/a.rs", b"one\n".to_vec())
            .await;
        fs.remove_file(Path::new("/code/app/new.rs"), Default::default())
            .await
            .expect("the file is there");
        assert_eq!(changed(&mut cx), []);

        // The user's own change of a stashed file is not the agent's.
        fake_fs
            .insert_file("/code/app/a.rs", b"mine\n".to_vec())
            .await;
        assert_eq!(changed(&mut cx), []);

        // `git stash pop`
        fake_fs
            .insert_file("/code/app/a.rs", b"one\ntwo\n".to_vec())
            .await;
        fake_fs
            .insert_file("/code/app/new.rs", b"new\n".to_vec())
            .await;
        assert_eq!(changed(&mut cx), both);

        // A commit stays a commit, whatever the user changes afterwards.
        set_head(&[("a.rs", "one\ntwo\n"), ("new.rs", "new\n")]);
        assert_eq!(changed(&mut cx), []);
        fake_fs
            .insert_file("/code/app/a.rs", b"one\ntwo\nmine\n".to_vec())
            .await;
        assert_eq!(changed(&mut cx), []);

        // `git reset --soft HEAD~1`
        set_head(&[("a.rs", "one\n")]);
        assert_eq!(changed(&mut cx), both);
    }

    #[gpui::test]
    async fn committed_files_in_another_repository_leave_changes(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        fake_fs.insert_tree("/code/app", json!({".git": {}})).await;
        fake_fs
            .insert_tree("/code/other", json!({".git": {}, "a.rs": "new\n"}))
            .await;
        fake_fs.set_head_and_index_for_repo(
            Path::new("/code/other/.git"),
            &[("a.rs", "old\n".to_string())],
        );
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::ClaudeCode, "edit", &mut cx);
        let agent = launcher.agent();
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": "/code/other/a.rs", "oldText": "old\n", "newText": "new\n"}]}),
        );
        cx.run_until_parked();
        fake_fs.set_head_and_index_for_repo(
            Path::new("/code/other/.git"),
            &[("a.rs", "new\n".to_string())],
        );
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": "commit", "title": "git commit",
                "kind": "execute", "status": "in_progress"}),
        );
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "commit", "status": "completed"}),
        );
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(4));
        cx.run_until_parked();
        view.read_with(&cx, |this, cx| {
            assert!(
                this.session(id)
                    .unwrap()
                    .thread
                    .read(cx)
                    .changed_files()
                    .is_empty()
            );
        });
    }

    #[gpui::test]
    async fn files_of_a_removed_worktree_leave_changes(cx: &mut TestAppContext) {
        removed_worktree_leaves_changes("/code/app-other", json!({".git": {}}), cx).await;
    }

    #[gpui::test]
    async fn files_of_a_worktree_removed_inside_a_plain_folder_leave_changes(
        cx: &mut TestAppContext,
    ) {
        removed_worktree_leaves_changes("/code/app/other", json!({}), cx).await;
    }

    async fn removed_worktree_leaves_changes(
        worktree: &str,
        session_folder: Value,
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        fake_fs.insert_tree("/code/app", session_folder).await;
        fake_fs
            .insert_tree(
                worktree,
                json!({".git": {}, "a.rs": "new\n", "src": {"b.rs": "new\n"}}),
            )
            .await;
        fake_fs.set_head_and_index_for_repo(
            &Path::new(worktree).join(".git"),
            &[
                ("a.rs", "old\n".to_string()),
                ("src/b.rs", "old\n".to_string()),
            ],
        );
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::Codex, "edit", &mut cx);
        let agent = launcher.agent();
        for name in ["a.rs", "src/b.rs"] {
            let path = format!("{worktree}/{name}");
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                    "kind": "edit", "status": "completed", "content": [{"type": "diff",
                        "path": path, "oldText": "old\n", "newText": "new\n"}]}),
            );
        }
        let count = |cx: &mut VisualTestContext| {
            crate::sidebar::tests::end_turn(&agent);
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(4));
            cx.run_until_parked();
            view.read_with(cx, |this, cx| {
                let session = this.session(id).expect("the session is there");
                session.thread.read(cx).changed_file_count()
            })
        };
        assert_eq!(count(&mut cx), 2);

        fs.remove_dir(
            Path::new(worktree),
            fs::RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the worktree is removed");
        for status in ["in_progress", "completed"] {
            agent.update(
                "s",
                json!({"sessionUpdate": if status == "completed" { "tool_call_update" }
                    else { "tool_call" }, "toolCallId": "remove",
                    "title": "git worktree remove", "kind": "execute", "status": status}),
            );
        }
        assert_eq!(count(&mut cx), 0);
    }

    #[gpui::test]
    async fn the_branch_follows_a_checkout_made_outside_the_chat(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        fake_fs.insert_tree("/code/app", json!({".git": {}})).await;
        let dot_git = Path::new("/code/app/.git");
        fake_fs.set_branch_name(dot_git, Some("main"));
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher, cx);
        let id = add_session(&view, Harness::KiroCli, "edit", &mut cx);
        cx.run_until_parked();

        for branch in ["topic", "other"] {
            cx.executor().advance_clock(Duration::from_secs(4));
            fake_fs.set_branch_name(dot_git, Some(branch));
            fake_fs
                .insert_file(
                    "/code/app/.git/HEAD",
                    format!("ref: refs/heads/{branch}").into_bytes(),
                )
                .await;
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(4));
            cx.run_until_parked();
            view.read_with(&cx, |this, cx| {
                let session = this.session(id).expect("the session is there");
                assert_eq!(session.branch.as_deref(), Some(branch));
                let stored = this.store.read(cx).entry(id).expect("it is stored");
                assert_eq!(stored.branch.as_deref(), Some(branch));
            });
        }
    }

    #[gpui::test]
    async fn the_branch_follows_a_checkout_in_a_symlinked_folder(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        fake_fs.insert_tree("/real/app", json!({".git": {}})).await;
        fake_fs.insert_tree("/code", json!({})).await;
        fs.create_symlink(Path::new("/code/app"), PathBuf::from("/real/app"))
            .await
            .expect("the folder is linked");
        let dot_git = Path::new("/real/app/.git");
        fake_fs.set_branch_name(dot_git, Some("main"));
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher, cx);
        let id = add_session(&view, Harness::KiroCli, "edit", &mut cx);
        cx.run_until_parked();

        cx.executor().advance_clock(Duration::from_secs(4));
        fake_fs.set_branch_name(dot_git, Some("topic"));
        fake_fs
            .insert_file("/real/app/.git/HEAD", b"ref: refs/heads/topic".to_vec())
            .await;
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(4));
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            let session = this.session(id).expect("the session is there");
            assert_eq!(session.branch.as_deref(), Some("topic"));
        });
    }

    #[gpui::test]
    async fn a_long_branch_stays_in_the_column_of_a_narrow_window(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        fake_fs.insert_tree("/code/app", json!({".git": {}})).await;
        fake_fs.set_branch_name(
            Path::new("/code/app/.git"),
            Some("feature/a-branch-name-that-is-much-longer-than-a-narrow-window-can-show"),
        );
        let launcher = crate::sidebar::tests::silent_agent();
        let (_view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
        cx.run_until_parked();
        cx.simulate_resize(gpui::size(px(1280.), px(760.)));
        draw_agents_window(&mut cx);
        let whole_folder = cx
            .debug_bounds("agent-folder")
            .expect("the folder is painted")
            .size
            .width;
        cx.simulate_resize(gpui::size(px(640.), px(760.)));
        draw_agents_window(&mut cx);

        let card = cx
            .debug_bounds("start-session-card")
            .expect("the card is painted");
        let branch = cx
            .debug_bounds("agent-checkout")
            .expect("the branch is painted");
        assert!(branch.right() <= card.right(), "{branch:?} {card:?}");
        let folder = cx
            .debug_bounds("agent-folder")
            .expect("the folder is painted");
        assert_eq!(folder.size.width, whole_folder, "a short name stays whole");
    }

    #[gpui::test]
    async fn long_folder_and_model_names_stay_in_the_column(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let folder =
            "/code/a-folder-with-a-name-that-is-much-longer-than-a-narrow-window-can-show-at-all";
        app_state.fs.as_fake().insert_tree(folder, json!({})).await;
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, vec![PathBuf::from(folder)], launcher, cx);
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            let harness = this.selected_harness;
            this.remembered_models.insert(harness, "long".into());
            this.remembered_model_labels.insert(
                harness,
                "A model with a name that is much longer than a narrow window can show".into(),
            );
            cx.notify();
        });
        cx.simulate_resize(gpui::size(px(640.), px(760.)));
        draw_agents_window(&mut cx);

        let card = cx
            .debug_bounds("start-session-card")
            .expect("the card is painted");
        for selector in ["agent-folder", "start-agent-session"] {
            let bounds = cx.debug_bounds(selector).expect("it is painted");
            assert!(
                bounds.right() <= card.right(),
                "{selector} {bounds:?} {card:?}"
            );
        }
    }

    #[gpui::test]
    async fn a_wide_window_shows_a_long_folder_name_whole(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let folder = "/code/a-folder-name-of-more-than-twenty-four-characters";
        app_state.fs.as_fake().insert_tree(folder, json!({})).await;
        let launcher = crate::sidebar::tests::silent_agent();
        let (_view, mut cx) = open(app_state, vec![PathBuf::from(folder)], launcher, cx);
        cx.run_until_parked();
        let mut width_in = |window: f32| {
            cx.simulate_resize(gpui::size(px(window), px(760.)));
            draw_agents_window(&mut cx);
            cx.debug_bounds("agent-folder")
                .expect("the folder is painted")
                .size
                .width
        };
        let narrow = width_in(640.);
        let wide = width_in(1280.);
        assert!(wide > narrow * 1.5, "{wide:?} {narrow:?}");
    }

    #[gpui::test]
    async fn only_what_is_new_since_a_commit_is_shown(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        let fake_fs = fs.as_fake();
        let dot_git = Path::new("/code/app/.git");
        fake_fs
            .insert_tree(
                "/code/app",
                json!({".git": {}, "a.rs": "one\ntwo\nthree\n",
                    "b.go": "\tone()\n\ttwo()\n\tthree()\n", "c.rs": "one\ntwo\n"}),
            )
            .await;
        fake_fs.set_head_and_index_for_repo(
            dot_git,
            &[
                ("a.rs", "one\ntwo\n".to_string()),
                ("b.go", "\tone()\n\ttwo()\n".to_string()),
                ("c.rs", "one\n".to_string()),
            ],
        );
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::ClaudeCode, "edit", &mut cx);
        let agent = launcher.agent();
        // Both edits of a.rs and b.go are known before Flint looks at the repository, as in a
        // conversation that was loaded again. Claude Code shows tabs as spaces.
        for (call, path, old_text, new_text) in [
            ("a1", "/code/app/a.rs", "one\n", "one\ntwo\n"),
            ("a2", "/code/app/a.rs", "two\n", "two\nthree\n"),
            ("b1", "/code/app/b.go", "  one()", "  one()\n  two()"),
            ("b2", "/code/app/b.go", "  two()", "  two()\n  three()"),
            ("c1", "/code/app/c.rs", "one\n", "one\ntwo\n"),
        ] {
            agent.update(
                "s",
                json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
                    "kind": "edit", "status": "completed",
                    "content": [{"type": "diff", "path": path,
                        "oldText": old_text, "newText": new_text}]}),
            );
        }
        crate::sidebar::tests::end_turn(&agent);
        cx.run_until_parked();
        let shown = view.read_with(&cx, |this, cx| {
            let session = this.session(id).expect("the session is there");
            session
                .thread
                .read(cx)
                .changed_diffs()
                .iter()
                .map(|diff| {
                    let added = diff.lines.iter().filter_map(|line| match line {
                        thread::DiffLine::Added(text) => Some(text.trim().to_string()),
                        thread::DiffLine::Hunk(_)
                        | thread::DiffLine::Context(_)
                        | thread::DiffLine::Removed(_) => None,
                    });
                    (diff.path().display().to_string(), added.collect())
                })
                .collect::<Vec<(String, Vec<String>)>>()
        });
        let file = |path: &str, added: &str| (path.to_string(), vec![added.to_string()]);
        assert_eq!(
            shown,
            [
                file("/code/app/a.rs", "three"),
                file("/code/app/b.go", "three()"),
                file("/code/app/c.rs", "two"),
            ]
        );
    }

    #[gpui::test]
    async fn closing_in_the_changes_panel_takes_its_tab_before_the_session(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        let session = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
        let session_view = view.read_with(&cx, |this, _| {
            this.session(session)
                .map(|session| session.view.clone())
                .expect("the session was just added")
        });
        session_view.update_in(&mut cx, |view, window, cx| {
            view.toggle_review(&ToggleReview, window, cx);
        });
        draw(&mut cx);
        settle_motion(&mut cx);
        draw(&mut cx);
        let panel = cx
            .debug_bounds("agents-inspector")
            .expect("the panel is open");
        cx.simulate_click(panel.center(), gpui::Modifiers::none());

        cx.dispatch_action(CloseSession);
        draw(&mut cx);
        settle_motion(&mut cx);
        draw(&mut cx);
        assert_eq!(cx.debug_bounds("agents-inspector"), None);
        assert_eq!(titles(&view, &mut cx), ["first"]);

        cx.dispatch_action(CloseSession);
        assert!(titles(&view, &mut cx).is_empty());
    }

    #[gpui::test]
    async fn the_title_leaves_the_folder_and_branch_to_its_tooltip(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.clone();
        fs.as_fake()
            .insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let id = add_session(&view, Harness::ClaudeCode, "refactor", &mut cx);
        let branches = |cx: &mut VisualTestContext| {
            view.read_with(cx, |this, cx| {
                let session = this.active_session().expect("a session is active");
                let stored = this.store.read(cx).entry(id).expect("it is stored");
                (
                    session.branch.as_ref().map(ToString::to_string),
                    stored.branch.as_ref().map(ToString::to_string),
                )
            })
        };
        let both = |branch: &str| (Some(branch.to_string()), Some(branch.to_string()));
        assert_eq!(branches(&mut cx), both("main"));

        draw(&mut cx);
        assert!(cx.debug_bounds("agents-session-header").is_some());
        assert!(cx.debug_bounds("agents-session-folder").is_none());
        assert!(cx.debug_bounds("agents-session-branch").is_none());

        fs.as_fake()
            .set_branch_name(Path::new("/code/app/.git"), Some("feature/next"));
        crate::sidebar::tests::end_turn(&launcher.agent());
        cx.run_until_parked();
        assert_eq!(branches(&mut cx), both("feature/next"));
        draw(&mut cx);
        assert!(cx.debug_bounds("agents-session-header").is_some());
        assert!(cx.debug_bounds("agents-session-folder").is_none());
        assert!(cx.debug_bounds("agents-session-branch").is_none());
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
        let launcher = crate::sidebar::tests::silent_agent();
        let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        assert!(cx.simulate_close(), "an empty window closes at once");

        add_session(&view, Harness::ClaudeCode, "refactor", &mut cx);
        assert!(!cx.simulate_close());
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        view.read_with(&cx, |this, _| assert_eq!(this.sessions.len(), 1));

        crate::sidebar::tests::end_turn(&launcher.agent());
        cx.run_until_parked();
        assert!(cx.simulate_close(), "no turn runs, so nothing is asked");
    }

    /// Runs commands the way a missing program would, and records them.
    #[derive(Default)]
    struct RecordingCommands {
        calls: parking_lot::Mutex<Vec<String>>,
    }

    #[async_trait::async_trait]
    impl CommandRunner for RecordingCommands {
        async fn run(
            &self,
            program: &str,
            arguments: &[&str],
            _timeout: Duration,
        ) -> anyhow::Result<String> {
            self.calls
                .lock()
                .push(format!("{program} {}", arguments.join(" ")));
            anyhow::bail!("{program} is not installed")
        }
    }

    /// A folder holding a stand-in for every harness's program, to put on
    /// the search path.
    struct FakePrograms(PathBuf);

    impl FakePrograms {
        fn new(name: &str) -> Self {
            let directory =
                std::env::temp_dir().join(format!("agents-window-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&directory).unwrap();
            for program in ["kiro-cli", "omp", "claude", "codex", "npx"] {
                let path = directory.join(program);
                std::fs::write(&path, "#!/bin/sh\n").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                        .unwrap();
                }
            }
            Self(directory)
        }
    }

    impl Drop for FakePrograms {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn open_with_services(
        app_state: Arc<AppState>,
        folders: Vec<PathBuf>,
        launcher: Arc<FakeLauncher>,
        commands: Arc<RecordingCommands>,
        search_path: Option<std::ffi::OsString>,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let services = AgentsServices {
            commands,
            launcher,
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path,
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

    fn install_program(directory: &Path, program: &str) {
        let path = directory.join(program);
        std::fs::write(&path, "#!/bin/sh\n").expect("the program is written");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("the program can be run");
        }
    }

    fn reactivate(cx: &mut VisualTestContext) {
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn agents_found_recently_are_not_looked_for_again_on_activation(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let programs = FakePrograms::new("harness-activation");
        let (view, mut cx) = open_with_services(
            app_state,
            Vec::new(),
            echo_agent(),
            Arc::new(RecordingCommands::default()),
            Some(programs.0.clone().into_os_string()),
            cx,
        );
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert!(this.harnesses_detected);
            for harness in Harness::ALL {
                assert!(this.is_installed(harness), "{harness:?} was found");
            }
        });
        std::fs::remove_file(programs.0.join("omp")).expect("the program is there");
        reactivate(&mut cx);
        view.read_with(&cx, |this, _| {
            assert!(this.is_installed(Harness::Omp), "the search was skipped");
        });

        view.update(&mut cx, |this, cx| this.detect_harnesses(cx));
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert!(
                !this.is_installed(Harness::Omp),
                "other callers still search at once"
            );
        });

        install_program(&programs.0, "omp");
        view.update(&mut cx, |this, cx| this.detect_harnesses(cx));
        cx.run_until_parked();
        std::fs::remove_file(programs.0.join("omp")).expect("the program is there");
        cx.executor().advance_clock(Duration::from_secs(30));
        reactivate(&mut cx);
        view.read_with(&cx, |this, _| {
            assert!(
                !this.is_installed(Harness::Omp),
                "an old search is done again"
            );
        });
    }

    #[gpui::test]
    async fn a_missing_agent_is_looked_for_on_every_activation(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let programs = FakePrograms::new("harness-missing");
        std::fs::remove_file(programs.0.join("omp")).expect("the program is there");
        let (view, mut cx) = open_with_services(
            app_state,
            Vec::new(),
            echo_agent(),
            Arc::new(RecordingCommands::default()),
            Some(programs.0.clone().into_os_string()),
            cx,
        );
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert!(!this.is_installed(Harness::Omp), "omp is missing");
            assert!(
                Harness::ALL
                    .iter()
                    .filter(|harness| **harness != Harness::Omp)
                    .all(|harness| this.is_installed(*harness))
            );
        });
        install_program(&programs.0, "omp");
        reactivate(&mut cx);
        view.read_with(&cx, |this, _| {
            assert!(
                this.is_installed(Harness::Omp),
                "a missing agent is looked for on every activation"
            );
        });
    }

    fn usage_was_fetched(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        cx: &mut VisualTestContext,
    ) -> bool {
        view.read_with(cx, |this, cx| {
            !matches!(
                this.usage.read(cx).state(harness),
                crate::usage::UsageState::Loading
            )
        })
    }

    fn start_page_model_options(current: &str) -> Value {
        json!([{
            "id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": current,
            "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "opus", "name": "Opus"},
                {"value": "sonnet", "name": "Sonnet"},
            ],
        }])
    }

    fn start_page_models_agent() -> Arc<FakeLauncher> {
        Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "s", "configOptions": start_page_model_options("auto")}),
                ),
                Some("session/set_config_option") => {
                    let value = message["params"]["value"].as_str().unwrap_or("auto");
                    agent.respond(
                        id,
                        json!({"configOptions": start_page_model_options(value)}),
                    );
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
            },
        ))
    }

    /// An agent that offers a model choice and takes whichever it is set to.
    fn agent_with_models() -> Arc<FakeLauncher> {
        let model_option = |current: &str| {
            json!([{
                "id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": current,
                "options": [
                    {"value": "default", "name": "Default"},
                    {"value": "opus", "name": "Opus"},
                    {"value": "sonnet", "name": "Sonnet"},
                ],
            }])
        };
        Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => agent.respond(
                        id,
                        json!({"sessionId": "s", "configOptions": model_option("default")}),
                    ),
                    Some("session/set_config_option") => {
                        let value = message["params"]["value"].as_str().unwrap_or_default();
                        agent.respond(id, json!({"configOptions": model_option(value)}));
                    }
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        ))
    }

    fn chosen_models(agent: &FakeAgentHandle) -> Vec<String> {
        agent
            .received
            .lock()
            .iter()
            .filter(|message| method(message) == Some("session/set_config_option"))
            .map(|message| {
                format!(
                    "{}={}",
                    message["params"]["configId"].as_str().unwrap_or_default(),
                    message["params"]["value"].as_str().unwrap_or_default()
                )
            })
            .collect()
    }

    fn start(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        prompt: &str,
        cx: &mut VisualTestContext,
    ) {
        view.update_in(cx, |this, window, cx| {
            this.active_session = None;
            this.installed = Harness::ALL
                .iter()
                .map(|harness| (*harness, Some(kiro_command())))
                .collect();
            this.select_harness(harness, cx);
            this.prompt_editor
                .update(cx, |editor, cx| editor.set_text(prompt, window, cx));
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
    }

    /// Waits for the database to hold what the window wrote to it. Writes
    /// go through one queue on the database's own thread, so once a later
    /// write has landed, every write the window queued before it has too.
    fn stored(key: &str, cx: &mut VisualTestContext) -> Option<String> {
        cx.run_until_parked();
        let store = cx.update(|_, cx| db::kvp::KeyValueStore::global(cx));
        futures::executor::block_on(
            store.write_kvp("agents_window_test_barrier".into(), String::new()),
        )
        .unwrap();
        store.read_kvp(key).unwrap()
    }

    fn open_start_model_picker(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        view.update(&mut *cx, |_, cx| cx.notify());
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let trigger = cx
            .debug_bounds("start-page-model-picker")
            .expect("the start page shows a model picker");
        cx.simulate_click(trigger.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        for _ in 0..8 {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
            if view.read_with(&*cx, |this, _| {
                !this.model_probes.contains_key(&this.selected_harness)
            }) && view.update_in(&mut *cx, |this, window, cx| {
                this.model_menu.is_focused(window, cx)
            }) {
                break;
            }
        }
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    fn close_start_model_picker(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        view.update(&mut *cx, |this, cx| this.model_menu.hide(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn the_new_session_page_offers_kiro_omp_claude_and_codex(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.selected_harness,
                Harness::KiroCli,
                "Kiro CLI comes first"
            );
        });
        let positions = ["kiro-cli", "omp", "claude", "codex"]
            .map(|program| {
                let selector: &'static str =
                    Box::leak(format!("harness-pill-{program}").into_boxed_str());
                cx.debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{program} is offered"))
                    .origin
                    .x
            })
            .to_vec();
        let mut sorted = positions.clone();
        sorted.sort_by(|left, right| left.partial_cmp(right).unwrap());
        assert_eq!(
            positions, sorted,
            "pills read Kiro CLI, omp, Claude Code, Codex"
        );
    }

    #[gpui::test]
    async fn the_task_box_paints_the_keywords_of_the_selected_harness(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.select_harness(Harness::Omp, cx);
            this.prompt_editor.update(cx, |editor, cx| {
                editor.set_text("ultrathink about the invoices", window, cx)
            });
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.prompt_keyword_stops.len(),
                10,
                "omp paints each letter of ultrathink its own colour"
            );
        });

        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx)
        });
        view.read_with(&cx, |this, _| {
            assert!(
                this.prompt_keyword_stops.is_empty(),
                "Kiro has no keywords, so switching to it clears the colours"
            );
        });

        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::ClaudeCode, cx)
        });
        view.read_with(&cx, |this, _| {
            assert!(
                !this.prompt_keyword_stops.is_empty(),
                "Claude Code paints ultrathink in its rainbow"
            );
        });
    }

    #[gpui::test]
    async fn usage_is_fetched_only_for_harnesses_with_a_live_session(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let programs = FakePrograms::new("usage");
        let commands = Arc::new(RecordingCommands::default());
        let (view, mut cx) = open_with_services(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            commands.clone(),
            Some(programs.0.clone().into_os_string()),
            cx,
        );
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            for harness in Harness::ALL {
                assert!(this.is_installed(harness), "{harness:?} is found");
            }
        });
        for harness in Harness::ALL {
            assert!(
                !usage_was_fetched(&view, harness, &mut cx),
                "the new session page does not fetch {harness:?} usage"
            );
        }
        assert!(
            commands.calls.lock().is_empty(),
            "{:?}",
            commands.calls.lock()
        );

        view.update_in(&mut cx, |this, window, cx| {
            this.select_harness(Harness::Omp, cx);
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        assert!(
            !usage_was_fetched(&view, Harness::Omp, &mut cx),
            "omp sessions fetch their own numbers"
        );
        assert!(
            commands.calls.lock().is_empty(),
            "{:?}",
            commands.calls.lock()
        );

        view.update_in(&mut cx, |this, window, cx| {
            this.new_session(&NewSession, window, cx);
            this.select_harness(Harness::ClaudeCode, cx);
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        assert!(usage_was_fetched(&view, Harness::ClaudeCode, &mut cx));
        for harness in [Harness::KiroCli, Harness::Codex, Harness::Omp] {
            assert!(!usage_was_fetched(&view, harness, &mut cx), "{harness:?}");
        }
    }

    #[gpui::test]
    async fn usage_is_fetched_again_when_a_turn_finishes(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let programs = FakePrograms::new("usage-after-turn");
        let (view, mut cx) = open_with_services(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            Arc::new(RecordingCommands::default()),
            Some(programs.0.clone().into_os_string()),
            cx,
        );
        let reason = |cx: &mut VisualTestContext| {
            view.read_with(cx, |this, cx| {
                match this.usage.read(cx).state(Harness::ClaudeCode) {
                    crate::usage::UsageState::Unavailable(reason) => reason.to_string(),
                    other => panic!("nobody is signed in: {other:?}"),
                }
            })
        };
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.select_harness(Harness::ClaudeCode, cx);
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        let signed_out = reason(&mut cx);

        let expired = json!({"claudeAiOauth": {"accessToken": "old", "expiresAt": 1000}});
        app_state
            .fs
            .as_fake()
            .insert_tree(
                "/home/nobody/.claude",
                json!({".credentials.json": expired.to_string()}),
            )
            .await;
        cx.run_until_parked();
        assert_eq!(reason(&mut cx), signed_out, "nothing asked again yet");

        view.update(&mut cx, |this, cx| {
            let session = this.active_session().expect("a session is open");
            session
                .thread
                .update(cx, |thread, cx| thread.send("hello".into(), cx));
        });
        cx.run_until_parked();
        assert_ne!(reason(&mut cx), signed_out);
        assert!(reason(&mut cx).contains("expired"), "{}", reason(&mut cx));
    }

    #[gpui::test]
    async fn the_last_harness_and_model_are_used_for_the_next_session(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = agent_with_models();
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();

        start(&view, Harness::ClaudeCode, "first", &mut cx);
        assert_eq!(chosen_models(&launcher.agent()), Vec::<String>::new());
        let thread = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        });
        thread.update(&mut cx, |thread, cx| {
            thread.set_option("model", "sonnet".into(), cx)
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.remembered_models
                    .get(&Harness::ClaudeCode)
                    .map(|model| model.as_ref()),
                Some("sonnet")
            );
        });

        start(&view, Harness::ClaudeCode, "second", &mut cx);
        assert_eq!(chosen_models(&launcher.agent()), ["model=sonnet"]);
        start(&view, Harness::KiroCli, "third", &mut cx);
        assert_eq!(
            chosen_models(&launcher.agent()),
            Vec::<String>::new(),
            "Kiro CLI has no remembered model"
        );
        assert_eq!(
            stored(LAST_HARNESS_KEY, &mut cx).as_deref(),
            Some("kiro-cli")
        );
        assert_eq!(
            stored(&model_key(Harness::ClaudeCode), &mut cx).as_deref(),
            Some("sonnet")
        );

        let (restarted, mut restarted_cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            &mut cx,
        );
        restarted_cx.run_until_parked();
        restarted.read_with(&restarted_cx, |this, _| {
            assert_eq!(this.selected_harness, Harness::KiroCli);
            assert_eq!(
                this.remembered_models
                    .get(&Harness::ClaudeCode)
                    .map(|model| model.as_ref()),
                Some("sonnet")
            );
        });
        start(
            &restarted,
            Harness::ClaudeCode,
            "after a restart",
            &mut restarted_cx,
        );
        assert_eq!(chosen_models(&launcher.agent()), ["model=sonnet"]);
    }

    #[gpui::test]
    async fn a_reopened_window_names_the_remembered_model(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = start_page_models_agent();
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        cx.simulate_input("sonnet");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            stored(&model_label_key(Harness::KiroCli), &mut cx).as_deref(),
            Some("Sonnet")
        );

        let (restarted, restarted_cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher,
            &mut cx,
        );
        restarted_cx.run_until_parked();
        restarted.read_with(&restarted_cx, |this, _| {
            let models = this.model_catalogs.get(&Harness::KiroCli);
            assert!(models.is_some(), "the list is kept too");
            assert_eq!(this.start_model_label(Harness::KiroCli, models), "Sonnet");
            assert_eq!(this.start_model_label(Harness::KiroCli, None), "Sonnet");
        });
    }

    #[derive(Default)]
    struct Holds {
        sessions: std::sync::atomic::AtomicBool,
        model_changes: std::sync::atomic::AtomicBool,
        answers: parking_lot::Mutex<Vec<(FakeAgentHandle, Value, Value)>>,
    }

    fn options_with_levels(effort_option: &str, model: &str, level: &str) -> Value {
        let levels = if model == "beta" {
            json!([{"value": "medium", "name": "Medium"}, {"value": "max", "name": "Max"}])
        } else {
            json!([{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}])
        };
        json!([
            {
                "id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": model,
                "options": [{"value": "alpha", "name": "Alpha"}, {"value": "beta", "name": "Beta"}],
            },
            {
                "id": effort_option, "name": "Effort", "category": "thought_level",
                "type": "select", "currentValue": level, "options": levels,
            },
        ])
    }

    fn agent_with_levels(effort_option: &'static str, holds: Arc<Holds>) -> Arc<FakeLauncher> {
        use std::sync::atomic::Ordering::SeqCst;

        let model = parking_lot::Mutex::new("alpha".to_string());
        Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        *model.lock() = "alpha".to_string();
                        if !holds.sessions.load(SeqCst) {
                            let options = options_with_levels(effort_option, "alpha", "medium");
                            agent.respond(id, json!({"sessionId": "s", "configOptions": options}));
                        }
                    }
                    Some("session/set_config_option") => {
                        let value = message["params"]["value"].as_str().unwrap_or_default();
                        let changes_model = message["params"]["configId"] == "model";
                        let mut model = model.lock();
                        if changes_model {
                            *model = value.to_string();
                        }
                        let level = if changes_model { "medium" } else { value };
                        let answer = json!({
                            "configOptions": options_with_levels(effort_option, &model, level),
                        });
                        if changes_model && holds.model_changes.load(SeqCst) {
                            holds
                                .answers
                                .lock()
                                .push((agent.clone(), id.clone(), answer));
                        } else {
                            agent.respond(id, answer);
                        }
                    }
                    Some("session/prompt") => {
                        agent.respond(id, json!({"stopReason": "end_turn"}));
                    }
                    _ => {}
                }
            },
        ))
    }

    fn open_new_session_page(
        app_state: Arc<AppState>,
        launcher: Arc<FakeLauncher>,
        harness: Harness,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(harness, Some(kiro_command()))];
            this.select_harness(harness, cx);
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn pick_start_model(view: &Entity<AgentsWindow>, name: &str, cx: &mut VisualTestContext) {
        open_start_model_picker(view, cx);
        cx.simulate_input(name);
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    fn click_painted(selector: &'static str, cx: &mut VisualTestContext) {
        draw_agents_window(cx);
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        draw_agents_window(cx);
    }

    fn close_start_effort_menu(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        view.update(cx, |this, cx| this.effort_menu.hide(cx));
        cx.run_until_parked();
        draw_agents_window(cx);
    }

    fn focus_start_prompt(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        view.update_in(cx, |this, window, cx| {
            window.focus(&this.prompt_editor.focus_handle(cx), cx)
        });
        draw_agents_window(cx);
    }

    fn start_with_enter(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        focus_start_prompt(view, cx);
        cx.simulate_input("do it");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    fn effort_label(
        view: &Entity<AgentsWindow>,
        harness: Harness,
        cx: &mut VisualTestContext,
    ) -> Option<String> {
        view.read_with(cx, |this, cx| {
            this.start_effort(harness, cx)
                .map(|effort| effort.label.to_string())
        })
    }

    #[gpui::test]
    async fn enter_in_the_new_session_prompt_starts_it_and_shift_enter_adds_a_line(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let launcher = echo_agent();
        let (view, mut cx) =
            open_new_session_page(app_state, launcher.clone(), Harness::ClaudeCode, cx);
        focus_start_prompt(&view, &mut cx);
        cx.simulate_input("line one");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("line two");
        view.read_with(&cx, |this, cx| {
            assert_eq!(this.prompt_editor.read(cx).text(cx), "line one\nline two");
            assert!(this.sessions.is_empty(), "Shift+Enter starts nothing");
        });

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        view.read_with(&cx, |this, _| assert_eq!(this.sessions.len(), 1));
        let prompts = launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| method(message) == Some("session/prompt"))
            .map(|message| message["params"]["prompt"][0]["text"].clone())
            .collect::<Vec<_>>();
        assert_eq!(prompts, [json!("line one\nline two")]);
    }

    #[gpui::test]
    async fn the_picked_effort_reaches_every_agent_after_the_model_and_before_the_prompt(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        for (harness, effort_option) in [
            (Harness::Omp, "thinking"),
            (Harness::ClaudeCode, "effort"),
            (Harness::Codex, "reasoning_effort"),
        ] {
            let launcher = agent_with_levels(effort_option, Arc::default());
            let (view, mut cx) =
                open_new_session_page(app_state.clone(), launcher.clone(), harness, cx);
            pick_start_model(&view, "Beta", &mut cx);
            click_painted("start-page-effort-picker", &mut cx);
            click_painted("MENU_ITEM-Max", &mut cx);
            assert_eq!(
                effort_label(&view, harness, &mut cx).as_deref(),
                Some("Max")
            );

            start_with_enter(&view, &mut cx);

            let agent = launcher.agent();
            assert_eq!(
                chosen_models(&agent),
                ["model=beta".to_string(), format!("{effort_option}=max")]
            );
            let methods = agent.received_methods();
            let last_change = methods
                .iter()
                .rposition(|method| method == "session/set_config_option");
            let prompt = methods.iter().position(|method| method == "session/prompt");
            assert!(prompt.is_some() && last_change < prompt, "{methods:?}");
        }
    }

    #[gpui::test]
    async fn the_effort_menu_follows_the_picked_model_and_sends_no_level_it_lacks(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let launcher = agent_with_levels("effort", Arc::default());
        let (view, mut cx) =
            open_new_session_page(app_state, launcher.clone(), Harness::ClaudeCode, cx);
        pick_start_model(&view, "Beta", &mut cx);
        click_painted("start-page-effort-picker", &mut cx);
        assert!(cx.debug_bounds("MENU_ITEM-Low").is_none());
        click_painted("MENU_ITEM-Max", &mut cx);

        pick_start_model(&view, "Alpha", &mut cx);
        click_painted("start-page-effort-picker", &mut cx);
        assert!(cx.debug_bounds("MENU_ITEM-Low").is_some());
        assert!(cx.debug_bounds("MENU_ITEM-Max").is_none());
        close_start_effort_menu(&view, &mut cx);
        assert_eq!(
            effort_label(&view, Harness::ClaudeCode, &mut cx).as_deref(),
            Some("Medium")
        );

        start_with_enter(&view, &mut cx);

        assert_eq!(chosen_models(&launcher.agent()), Vec::<String>::new());
    }

    #[gpui::test]
    async fn the_open_effort_menu_shows_the_levels_once_the_agent_answers(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let holds = Arc::new(Holds::default());
        let launcher = agent_with_levels("effort", holds.clone());
        let (view, mut cx) = open_new_session_page(app_state, launcher, Harness::ClaudeCode, cx);
        pick_start_model(&view, "Beta", &mut cx);
        holds
            .model_changes
            .store(true, std::sync::atomic::Ordering::SeqCst);
        click_painted("start-page-effort-picker", &mut cx);
        assert!(cx.debug_bounds("MENU_ITEM-Loading levels…").is_some());

        for (agent, id, answer) in holds.answers.lock().drain(..) {
            agent.respond(&id, answer);
        }
        cx.run_until_parked();
        draw_agents_window(&mut cx);

        assert!(cx.debug_bounds("MENU_ITEM-Max").is_some());
        assert!(cx.debug_bounds("MENU_ITEM-Loading levels…").is_none());
    }

    #[gpui::test]
    async fn the_picked_effort_and_the_levels_come_back_with_the_window(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open_new_session_page(
            app_state.clone(),
            agent_with_levels("thinking", Arc::default()),
            Harness::Omp,
            cx,
        );
        pick_start_model(&view, "Beta", &mut cx);
        click_painted("start-page-effort-picker", &mut cx);
        click_painted("MENU_ITEM-Max", &mut cx);
        assert_eq!(
            stored(&effort_key(Harness::Omp), &mut cx).as_deref(),
            Some("max")
        );
        crate::thread_store::tests::restart(&mut cx);

        let launcher = agent_with_levels("thinking", Arc::default());
        let (view, mut cx) =
            open_new_session_page(app_state, launcher.clone(), Harness::Omp, &mut cx);
        assert_eq!(
            effort_label(&view, Harness::Omp, &mut cx).as_deref(),
            Some("Max")
        );
        click_painted("start-page-effort-picker", &mut cx);
        assert!(cx.debug_bounds("MENU_ITEM-Max").is_some());
        assert!(
            launcher.launched.lock().is_empty(),
            "the levels were stored"
        );
        close_start_effort_menu(&view, &mut cx);

        start_with_enter(&view, &mut cx);

        assert_eq!(
            chosen_models(&launcher.agent()),
            ["model=beta", "thinking=max"]
        );
    }

    #[gpui::test]
    async fn a_new_session_names_the_chosen_model_while_its_agent_starts(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let holds = Arc::new(Holds::default());
        let launcher = agent_with_levels("effort", holds.clone());
        let (view, mut cx) = open_new_session_page(app_state, launcher, Harness::ClaudeCode, cx);
        pick_start_model(&view, "Beta", &mut cx);
        holds
            .sessions
            .store(true, std::sync::atomic::Ordering::SeqCst);

        start_with_enter(&view, &mut cx);
        draw_agents_window(&mut cx);

        assert!(cx.debug_bounds("stored-model").is_some());
        view.read_with(&cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            let model = session.thread.read(cx).stored_model();
            assert_eq!(
                model.map(|model| model.current_name().to_string()),
                Some("Beta".to_string())
            );
        });
    }

    fn open_in_front(
        app_state: Arc<AppState>,
        launcher: Arc<FakeLauncher>,
        cx: &mut TestAppContext,
    ) -> (Entity<AgentsWindow>, VisualTestContext) {
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = Harness::ALL
                .iter()
                .map(|harness| (*harness, Some(kiro_command())))
                .collect();
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.executor().advance_clock(CLOCK_TICK);
        cx.run_until_parked();
        (view, cx)
    }

    #[gpui::test]
    async fn the_models_of_every_installed_agent_are_listed_ahead(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = agent_with_levels("thinking", Arc::default());
        let (view, mut cx) = open_in_front(app_state, launcher.clone(), cx);
        assert_eq!(launcher.launched.lock().len(), Harness::ALL.len());

        for selector in [
            "harness-pill-omp",
            "harness-pill-claude",
            "harness-pill-codex",
        ] {
            click_painted(selector, &mut cx);
            open_start_model_picker(&view, &mut cx);
            assert!(cx.debug_bounds("model-choice-beta").is_some(), "{selector}");
            close_start_model_picker(&view, &mut cx);
        }
        assert_eq!(launcher.launched.lock().len(), Harness::ALL.len());

        pick_start_model(&view, "Beta", &mut cx);
        assert_eq!(launcher.launched.lock().len(), Harness::ALL.len() + 1);
        click_painted("start-page-effort-picker", &mut cx);
        assert!(cx.debug_bounds("MENU_ITEM-Max").is_some());
    }

    #[gpui::test]
    async fn an_agent_that_fails_to_list_its_models_does_not_stop_the_others(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let sessions = parking_lot::Mutex::new(0usize);
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        let mut sessions = sessions.lock();
                        *sessions += 1;
                        if *sessions <= 2 {
                            agent.fail(id, "no models here");
                        } else {
                            agent.respond(
                                id,
                                json!({
                                    "sessionId": "s",
                                    "configOptions": start_page_model_options("auto"),
                                }),
                            );
                        }
                    }
                    _ => {}
                }
            },
        ));
        let (view, cx) = open_in_front(app_state, launcher.clone(), cx);

        for _ in 0..3 {
            cx.executor().advance_clock(CLOCK_TICK);
            cx.run_until_parked();
        }

        assert_eq!(launcher.launched.lock().len(), Harness::ALL.len());
        view.read_with(&cx, |this, _| {
            assert_eq!(this.model_catalogs.len(), 2);
            assert_eq!(this.failed_model_probes.len(), 2);
            assert!(this.failed_model_probes.contains_key(&Harness::KiroCli));
        });
    }

    #[gpui::test]
    async fn sidebar_rows_are_titled_by_the_conversation(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = echo_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        start(&view, Harness::Codex, "", &mut cx);
        assert_eq!(titles(&view, &mut cx), ["New session"]);
        view.read_with(&cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            let subtitle = session_subtitle(session);
            assert_eq!(subtitle, "app");
            for harness in Harness::ALL {
                assert!(!session.thread.read(cx).title.contains(harness.name()));
                assert!(!subtitle.contains(harness.name()));
            }
        });

        let thread_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        thread_view.update_in(&mut cx, |thread_view, window, cx| {
            thread_view.composer().update(cx, |editor, cx| {
                editor.set_text("rename the invoice module", window, cx)
            });
        });
        cx.dispatch_action(SendMessage);
        cx.run_until_parked();
        assert_eq!(titles(&view, &mut cx), ["rename the invoice module"]);

        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "session_info_update", "title": "Invoice module rename"}),
        );
        cx.run_until_parked();
        assert_eq!(titles(&view, &mut cx), ["Invoice module rename"]);
    }

    #[gpui::test]
    async fn the_sidebar_groups_sessions_by_folder(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        cx.run_until_parked();
        for (folder, prompt) in [
            ("/code/app", "one"),
            ("/code/lib", "two"),
            ("/code/app", "three"),
        ] {
            view.update(&mut cx, |this, cx| {
                this.select_folder(PathBuf::from(folder), cx)
            });
            start(&view, Harness::KiroCli, prompt, &mut cx);
        }
        let order = |cx: &mut VisualTestContext| {
            view.read_with(cx, |this, cx| {
                this.sessions_in_sidebar_order(cx)
                    .into_iter()
                    .map(|session| format!("{}: {}", folder_name(&session.project), session.title))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(order(&mut cx), ["app: three", "app: one", "lib: two"]);
        cx.dispatch_action(NextSession);
        cx.dispatch_action(NextSession);
        view.read_with(&cx, |this, cx| {
            let title = this
                .active_session()
                .expect("a session is active")
                .thread
                .read(cx)
                .title
                .to_string();
            assert_eq!(
                title, "two",
                "sessions are stepped through in sidebar order"
            );
        });
    }

    #[gpui::test]
    async fn the_folder_follows_the_repository_chosen_in_the_form(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "src": {"main.rs": ""}}))
            .await;
        fs.insert_tree("/code/lib", json!({".git": {}, "lib.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        fs.insert_branches(Path::new("/code/lib/.git"), &["trunk", "api"]);
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app/src"), PathBuf::from("/code/lib")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
        });
        cx.run_until_parked();
        let form = view.read_with(&cx, |this, _| {
            this.worktree_form.clone().expect("the form is shown")
        });
        form.read_with(&cx, |form, _| {
            assert_eq!(
                form.repositories()
                    .iter()
                    .map(|repository| repository.work_directory.clone())
                    .collect::<Vec<_>>(),
                [PathBuf::from("/code/app"), PathBuf::from("/code/lib")],
                "the folder's repository comes first, and a folder inside it is not listed again"
            );
            assert_eq!(
                form.repository()
                    .map(|repository| repository.work_directory.clone()),
                Some(PathBuf::from("/code/app"))
            );
        });

        form.update_in(&mut cx, |form, window, cx| {
            let lib = form.repositories()[1].clone();
            form.select_repository(lib, window, cx)
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.selected_folder, Some(PathBuf::from("/code/lib")));
            assert_eq!(
                this.checkouts.work_directory,
                Some(PathBuf::from("/code/lib"))
            );
            assert_eq!(this.checkout_mode, CheckoutMode::NewWorktree);
        });
        form.read_with(&cx, |form, _| {
            let refs = form.loaded_refs().expect("lib's branches loaded");
            assert_eq!(
                refs.bases
                    .iter()
                    .map(|entry| entry.name.to_string())
                    .collect::<Vec<_>>(),
                ["trunk", "api"]
            );
        });

        view.update_in(&mut cx, |this, _, cx| {
            this.select_folder(PathBuf::from("/code/app/src"), cx)
        });
        cx.run_until_parked();
        form.read_with(&cx, |form, _| {
            assert_eq!(
                form.repository()
                    .map(|repository| repository.work_directory.clone()),
                Some(PathBuf::from("/code/app"))
            );
        });
        view.read_with(&cx, |this, _| {
            assert_eq!(this.selected_folder, Some(PathBuf::from("/code/app/src")));
        });
    }

    #[gpui::test]
    async fn a_branch_checked_out_elsewhere_switches_to_its_worktree(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_tree("/code/trees/topic", json!({"a.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        fs.add_linked_worktree_for_repo(
            Path::new("/code/app/.git"),
            true,
            git::repository::Worktree {
                path: PathBuf::from("/code/trees/topic"),
                ref_name: Some("refs/heads/topic".into()),
                sha: "deadbeef".into(),
                is_main: false,
                is_bare: false,
            },
        )
        .await;
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
        });
        cx.run_until_parked();
        let form = view.read_with(&cx, |this, _| {
            this.worktree_form.clone().expect("the form is shown")
        });
        form.update_in(&mut cx, |form, window, cx| {
            form.set_mode(
                git_ui_core::worktree_dialog::BranchMode::Existing,
                window,
                cx,
            );
        });
        cx.run_until_parked();
        let list = form.read_with(&cx, |form, _| form.branch_list().clone());
        list.update_in(&mut cx, |picker, window, cx| {
            let index = picker
                .delegate
                .visible_entries()
                .iter()
                .position(|entry| entry.name.as_ref() == "topic")
                .expect("topic is listed");
            picker.set_selected_index(index, None, true, window, cx);
        });
        cx.run_until_parked();
        form.update(&mut cx, |form, cx| form.open_checked_out_worktree(cx));
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.checkout_mode, CheckoutMode::ExistingWorktree);
            assert_eq!(
                this.selected_worktree,
                Some(PathBuf::from("/code/trees/topic"))
            );
        });
    }

    #[gpui::test]
    async fn the_start_page_does_not_build_the_model_list_on_every_frame(cx: &mut TestAppContext) {
        let app_state = init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": ""}}))
            .await;
        let launcher = start_page_models_agent();
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        let before = view.read_with(&cx, |this, _| this.model_lists_built.get());
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(
            view.read_with(&cx, |this, _| this.model_lists_built.get()),
            before,
            "drawing the start page leaves the model list as it was"
        );

        open_start_model_picker(&view, &mut cx);
        assert!(
            view.read_with(&cx, |this, _| this.model_lists_built.get()) > before,
            "the list is built when the menu opens"
        );
    }

    #[gpui::test]
    async fn the_start_page_model_picker_offers_and_saves_the_harness_models(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": ""}}))
            .await;
        let launcher = start_page_models_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        assert!(
            launcher.launched.lock().is_empty(),
            "the catalog is not probed before the picker opens"
        );
        view.read_with(&cx, |this, _| {
            assert!(!this.model_catalogs.contains_key(&Harness::KiroCli));
            assert_eq!(this.start_model_label(Harness::KiroCli, None), "Default");
        });
        open_start_model_picker(&view, &mut cx);
        assert_eq!(
            launcher.launched.lock().len(),
            1,
            "opening the picker probes the harness"
        );
        assert!(
            view.read_with(&cx, |this, _| this.model_menu.is_deployed()),
            "the model picker opens"
        );
        view.read_with(&cx, |this, _| {
            let catalog = this
                .model_catalogs
                .get(&Harness::KiroCli)
                .expect("the probe cached the models");
            assert_eq!(catalog.current, "auto");
            assert_eq!(
                catalog
                    .choices
                    .iter()
                    .map(|choice| choice.name.to_string())
                    .collect::<Vec<_>>(),
                ["Auto", "Opus", "Sonnet"]
            );
            let option = this.start_model_option(Harness::KiroCli, Some(catalog));
            assert_eq!(
                option
                    .choices
                    .iter()
                    .map(|choice| choice.name.to_string())
                    .collect::<Vec<_>>(),
                ["Default", "Auto", "Opus", "Sonnet"]
            );
            assert_eq!(
                this.start_model_label(Harness::KiroCli, Some(catalog)),
                "Auto"
            );
        });
        cx.simulate_input("sonnet");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.remembered_models
                    .get(&Harness::KiroCli)
                    .map(|model| model.as_ref()),
                Some("sonnet")
            );
            assert_eq!(
                this.start_model_label(
                    Harness::KiroCli,
                    this.model_catalogs.get(&Harness::KiroCli)
                ),
                "Sonnet"
            );
        });
        assert_eq!(
            stored(&model_key(Harness::KiroCli), &mut cx).as_deref(),
            Some("sonnet")
        );

        view.update_in(&mut cx, |this, window, cx| {
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            chosen_models(&launcher.agent()),
            ["model=sonnet"],
            "Start sends the chosen model"
        );
        view.read_with(&cx, |this, _| assert_eq!(this.sessions.len(), 1));
    }

    #[gpui::test]
    async fn the_start_page_lists_the_models_kiro_sends_after_its_session(cx: &mut TestAppContext) {
        use crate::thread::kiro::fixtures;

        let frame = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
        let app_state = init(cx);
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, frame(fixtures::INITIALIZE)),
                    Some("session/new") => {
                        agent.respond(id, frame(fixtures::SESSION_NEW));
                        agent.send(frame(fixtures::MODELS_LOADING));
                    }
                    Some("session/set_config_option") => {
                        let options = &frame(fixtures::MODELS_LOADING)["params"]["update"];
                        agent.respond(id, json!({"configOptions": options["configOptions"]}));
                    }
                    Some("session/delete") => agent.respond(id, json!({})),
                    Some("session/prompt") => {
                        agent.respond(id, json!({"stopReason": "end_turn"}));
                    }
                    _ => {}
                }
            },
        ));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();

        open_start_model_picker(&view, &mut cx);
        assert!(
            cx.debug_bounds("model-picker-loading").is_some(),
            "the list says that the models are loading"
        );
        launcher.agent().send(frame(fixtures::MODELS_LOADED));
        cx.run_until_parked();
        // The list that replaces the loading one takes the focus with one of the next frames.
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
        for model in ["auto", "claude-sonnet-4.5", "claude-haiku-4.5"] {
            let row: &'static str = format!("model-choice-{model}").leak();
            assert!(cx.debug_bounds(row).is_some(), "{model} is listed");
        }

        cx.simulate_input("haiku");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            let catalog = this.model_catalogs.get(&Harness::KiroCli);
            assert_eq!(
                this.start_model_label(Harness::KiroCli, catalog),
                "Claude Haiku 4.5"
            );
        });
        view.update_in(&mut cx, |this, window, cx| {
            this.prompt_editor
                .update(cx, |editor, cx| editor.set_text("hello", window, cx));
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        let agent = launcher.agent();
        assert_eq!(chosen_models(&agent), ["model=claude-haiku-4.5"]);
        let methods = agent.received_methods();
        let position = |method: &str| methods.iter().position(|received| received == method);
        assert!(
            position("session/set_config_option") < position("session/prompt"),
            "the message goes to the chosen model: {methods:?}"
        );
    }

    #[gpui::test]
    async fn models_that_arrive_in_the_open_picker_do_not_cost_the_prompt_its_keyboard(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let launcher = Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                if method(message) == Some("initialize") {
                    agent.respond(&message["id"], json!({"protocolVersion": 1}));
                }
            },
        ));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        cx.simulate_input("fix ");
        open_start_model_picker(&view, &mut cx);
        assert!(view.update_in(&mut cx, |this, window, cx| {
            this.model_probes.contains_key(&Harness::KiroCli)
                && this.model_menu.is_focused(window, cx)
        }));
        view.update(&mut cx, |this, _| {
            this.remembered_models
                .insert(Harness::KiroCli, "opus".into());
            this.remembered_model_labels
                .insert(Harness::KiroCli, "Opus".into());
            assert_eq!(
                this.start_model_label(Harness::KiroCli, None),
                "Opus",
                "the button keeps the chosen model while the list loads"
            );
            this.remembered_models.remove(&Harness::KiroCli);
            this.remembered_model_labels.remove(&Harness::KiroCli);
        });

        let agent = launcher.agent();
        let request = agent
            .received
            .lock()
            .iter()
            .find(|message| method(message) == Some("session/new"))
            .cloned()
            .expect("the probe asks for a session");
        agent.respond(
            &request["id"],
            json!({"sessionId": "s", "configOptions": start_page_model_options("auto")}),
        );
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
        assert!(view.update_in(&mut cx, |this, window, cx| {
            this.model_catalogs.contains_key(&Harness::KiroCli)
                && this.model_menu.is_focused(window, cx)
        }));

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!view.read_with(&cx, |this, _| this.model_menu.is_deployed()));
        cx.simulate_input("it");
        assert_eq!(
            view.read_with(&cx, |this, cx| this.prompt_editor.read(cx).text(cx)),
            "fix it"
        );
    }

    #[gpui::test]
    async fn switching_harnesses_switches_the_start_page_catalogs_and_picks(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let calls = Arc::new(parking_lot::Mutex::new(0usize));
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        let index = {
                            let mut count = calls.lock();
                            let index = *count;
                            *count += 1;
                            index
                        };
                        let (current, options) = if index == 0 {
                            (
                                "kiro-auto",
                                json!([
                                    {"value": "kiro-auto", "name": "Kiro Auto"},
                                    {"value": "kiro-pro", "name": "Kiro Pro"},
                                ]),
                            )
                        } else {
                            (
                                "omp-fast",
                                json!([{"value": "omp-fast", "name": "omp Fast"}]),
                            )
                        };
                        agent.respond(
                            id,
                            json!({
                                "sessionId": format!("s{index}"),
                                "configOptions": [{
                                    "id": "model", "name": "Model", "category": "model",
                                    "type": "select", "currentValue": current, "options": options,
                                }],
                            }),
                        );
                    }
                    _ => {}
                }
            },
        ));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![
                (Harness::KiroCli, Some(kiro_command())),
                (Harness::Omp, Some(kiro_command())),
            ];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        assert!(launcher.launched.lock().is_empty());
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(launcher.launched.lock().len(), 1);
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::Omp, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(launcher.launched.lock().len(), 2);
        view.read_with(&cx, |this, _| {
            let kiro = this
                .model_catalogs
                .get(&Harness::KiroCli)
                .expect("Kiro's catalog");
            assert_eq!(kiro.current, "kiro-auto");
            assert_eq!(
                kiro.choices
                    .iter()
                    .map(|choice| choice.name.to_string())
                    .collect::<Vec<_>>(),
                ["Kiro Auto", "Kiro Pro"]
            );
            let omp = this
                .model_catalogs
                .get(&Harness::Omp)
                .expect("omp's catalog");
            assert_eq!(omp.current, "omp-fast");
            assert_eq!(
                this.start_model_label(Harness::KiroCli, Some(kiro)),
                "Kiro Auto"
            );
            assert_eq!(this.start_model_label(Harness::Omp, Some(omp)), "omp Fast");
        });

        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx);
            this.choose_start_model(Harness::KiroCli, "kiro-pro".into(), cx);
        });
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::Omp, cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.start_model_label(Harness::Omp, this.model_catalogs.get(&Harness::Omp)),
                "omp Fast",
                "omp has its own choice"
            );
        });
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.start_model_label(
                    Harness::KiroCli,
                    this.model_catalogs.get(&Harness::KiroCli)
                ),
                "Kiro Pro",
                "Kiro keeps the model picked for it"
            );
            let option = this
                .start_model_option(Harness::KiroCli, this.model_catalogs.get(&Harness::KiroCli));
            assert_eq!(option.current, "kiro-pro");
        });
        assert_eq!(
            launcher.launched.lock().len(),
            2,
            "cached catalogs are not probed again"
        );
    }

    #[gpui::test]
    async fn a_failed_catalog_probe_leaves_the_start_page_usable(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let calls = Arc::new(parking_lot::Mutex::new(0usize));
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        let index = {
                            let mut count = calls.lock();
                            let index = *count;
                            *count += 1;
                            index
                        };
                        if index == 0 {
                            agent.fail(id, "no models here");
                        } else {
                            agent.respond(
                                id,
                                json!({
                                    "sessionId": "s",
                                    "configOptions": start_page_model_options("auto"),
                                }),
                            );
                        }
                    }
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        ));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        assert_eq!(launcher.launched.lock().len(), 1);
        assert!(view.read_with(&cx, |this, _| this.model_menu.is_deployed()));
        view.read_with(&cx, |this, _| {
            assert!(!this.model_catalogs.contains_key(&Harness::KiroCli));
            assert_eq!(this.start_model_label(Harness::KiroCli, None), "Default");
            assert_eq!(
                this.start_model_option(Harness::KiroCli, None)
                    .choices
                    .iter()
                    .map(|choice| choice.name.to_string())
                    .collect::<Vec<_>>(),
                ["Default"]
            );
        });
        close_start_model_picker(&view, &mut cx);
        open_start_model_picker(&view, &mut cx);
        assert_eq!(
            launcher.launched.lock().len(),
            2,
            "opening the list again asks again"
        );
        assert!(view.read_with(&cx, |this, _| {
            this.model_catalogs.contains_key(&Harness::KiroCli)
        }));
        close_start_model_picker(&view, &mut cx);
        view.update_in(&mut cx, |this, window, cx| {
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.sessions.len(), 1);
            assert!(this.active_session().is_some());
            assert_eq!(this.error, None);
        });
        assert_eq!(launcher.launched.lock().len(), 3);
        assert!(chosen_models(&launcher.agent()).is_empty());
    }

    #[gpui::test]
    async fn an_agents_own_default_model_is_listed_once(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            agent_with_models(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::ClaudeCode, Some(kiro_command()))];
            this.select_harness(Harness::ClaudeCode, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        view.read_with(&cx, |this, _| {
            let catalog = this.model_catalogs.get(&Harness::ClaudeCode);
            let option = this.start_model_option(Harness::ClaudeCode, catalog);
            assert_eq!(
                option
                    .choices
                    .iter()
                    .map(|choice| choice.name.to_string())
                    .collect::<Vec<_>>(),
                ["Default", "Opus", "Sonnet"]
            );
            assert_eq!(option.current, "default");
        });
    }

    #[gpui::test]
    async fn a_cached_model_catalog_is_not_probed_again(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = start_page_models_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = Harness::ALL
                .iter()
                .map(|harness| (*harness, Some(kiro_command())))
                .collect();
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        assert!(launcher.launched.lock().is_empty());
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(launcher.launched.lock().len(), 1);
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx);
            this.select_folder(PathBuf::from("/code/app"), cx);
            this.add_folders(vec![PathBuf::from("/code/app")], cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(
            launcher.launched.lock().len(),
            1,
            "the cached catalog is reused"
        );
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::Omp, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(launcher.launched.lock().len(), 2);
        view.update(&mut cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        assert_eq!(
            launcher.launched.lock().len(),
            2,
            "returning to a harness keeps its cached catalog"
        );
    }

    #[gpui::test]
    async fn a_live_session_updates_the_model_catalog(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let calls = Arc::new(parking_lot::Mutex::new(0usize));
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => {
                        let index = {
                            let mut count = calls.lock();
                            let index = *count;
                            *count += 1;
                            index
                        };
                        let current = if index == 0 { "auto" } else { "opus" };
                        agent.respond(
                            id,
                            json!({
                                "sessionId": "s",
                                "configOptions": start_page_model_options(current),
                            }),
                        );
                    }
                    Some("session/set_config_option") => {
                        let value = message["params"]["value"].as_str().unwrap_or("auto");
                        agent.respond(
                            id,
                            json!({"configOptions": start_page_model_options(value)}),
                        );
                    }
                    Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                    _ => {}
                }
            },
        ));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        assert!(launcher.launched.lock().is_empty());
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.model_catalogs
                    .get(&Harness::KiroCli)
                    .map(|catalog| catalog.current.as_ref()),
                Some("auto")
            );
        });
        view.update_in(&mut cx, |this, window, cx| {
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.model_catalogs
                    .get(&Harness::KiroCli)
                    .map(|catalog| catalog.current.as_ref()),
                Some("opus"),
                "the session's model enters the catalog"
            );
            assert!(!this.remembered_models.contains_key(&Harness::KiroCli));
        });
        let thread = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        });
        thread.update(&mut cx, |thread, cx| {
            thread.set_option("model", "sonnet".into(), cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.model_catalogs
                    .get(&Harness::KiroCli)
                    .map(|catalog| catalog.current.as_ref()),
                Some("sonnet")
            );
            assert_eq!(
                this.remembered_models
                    .get(&Harness::KiroCli)
                    .map(|model| model.as_ref()),
                Some("sonnet")
            );
        });
    }

    #[gpui::test]
    async fn reopening_the_same_folder_does_not_reload_its_checkouts(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_tree("/code/other", json!({".git": {}, "b.rs": ""}))
            .await;
        fs.insert_tree("/code/third", json!({".git": {}, "c.rs": ""}))
            .await;
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        let before = fs.metadata_call_count();
        view.update(&mut cx, |this, cx| {
            this.add_folders(
                vec![PathBuf::from("/code/app"), PathBuf::from("/code/other")],
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            fs.metadata_call_count(),
            before,
            "the same folder keeps its checkouts"
        );
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.folders,
                [PathBuf::from("/code/app"), PathBuf::from("/code/other")]
            );
        });

        view.update(&mut cx, |this, cx| {
            this.add_folders(
                vec![PathBuf::from("/code/other"), PathBuf::from("/code/app")],
                cx,
            );
        });
        cx.run_until_parked();
        assert!(
            fs.metadata_call_count() > before,
            "a changed folder reloads its checkouts"
        );
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.folders,
                [PathBuf::from("/code/other"), PathBuf::from("/code/app")]
            );
            assert_eq!(this.selected_folder, Some(PathBuf::from("/code/other")));
        });

        let before_reorder = fs.metadata_call_count();
        view.update(&mut cx, |this, cx| {
            this.add_folders(
                vec![PathBuf::from("/code/other"), PathBuf::from("/code/third")],
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(
            fs.metadata_call_count(),
            before_reorder,
            "reordering folders with the same first folder keeps its checkouts"
        );
        view.read_with(&cx, |this, _| {
            assert_eq!(
                this.folders,
                [
                    PathBuf::from("/code/other"),
                    PathBuf::from("/code/third"),
                    PathBuf::from("/code/app"),
                ]
            );
        });
    }

    #[gpui::test]
    async fn the_sidebar_lies_on_the_frame_and_the_content_is_an_island(cx: &mut TestAppContext) {
        use theme::ActiveTheme as _;
        let app_state = init(cx);
        let (_view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        let sidebar = cx
            .debug_bounds("agents-window-sidebar")
            .expect("the sidebar is painted");
        let content = cx
            .debug_bounds("agents-window-content")
            .expect("the content area is painted");
        let (frame_color, island_color, viewport) = cx.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                colors.background,
                colors.editor_background,
                gpui::Bounds::new(gpui::Point::default(), window.viewport_size()),
            )
        });
        assert!(island_color.is_opaque());
        assert!(
            paints_solid_quad(&mut cx, viewport, frame_color),
            "the frame fills the window"
        );
        assert!(
            !paints_solid_quad(&mut cx, sidebar, island_color),
            "the sidebar lies on the frame"
        );
        assert!(
            paints_solid_quad(&mut cx, content, island_color),
            "the content is an island"
        );
        assert!(
            painted_backdrop_bounds(&mut cx)
                .iter()
                .all(|backdrop| !backdrop.intersects(&sidebar)),
            "the sidebar does not blur what lies behind it"
        );
    }

    #[gpui::test]
    async fn an_idle_session_blurs_nothing(cx: &mut TestAppContext) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "stay idle", &mut cx);
        show_review_panel(&view, &mut cx);
        cx.simulate_resize(gpui::size(px(1300.), px(760.)));
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        assert_eq!(painted_backdrop_bounds(&mut cx), []);
    }

    #[gpui::test]
    async fn islands_keep_their_gaps_at_every_width_and_scale(cx: &mut TestAppContext) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "verify islands", &mut cx);
        show_review_panel(&view, &mut cx);
        let height = px(760.);
        cx.simulate_resize(gpui::size(px(900.), height));
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        cx.dispatch_action(ToggleSidebar);
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        draw_agents_window(&mut cx);
        assert!(
            cx.debug_bounds("thread-island").is_some(),
            "without the sidebar both fit"
        );
        cx.dispatch_action(ToggleSidebar);
        cx.run_until_parked();

        for scale_factor in [1., 2.] {
            cx.simulate_scale_factor_change(scale_factor);
            for width in [px(900.), px(1300.), px(2200.)] {
                cx.simulate_resize(gpui::size(width, height));
                cx.run_until_parked();
                draw_agents_window(&mut cx);
                let metrics = cx.update(|_, cx| IslandMetrics::current(cx));
                let sidebar = cx
                    .debug_bounds("agents-window-sidebar")
                    .expect("the sidebar is painted");
                let conversation = cx.debug_bounds("thread-island");
                let inspector = cx
                    .debug_bounds("agents-inspector")
                    .expect("the inspector is painted");
                let title_row = cx
                    .debug_bounds("agents-title-row")
                    .expect("the title row is painted");
                let header = cx
                    .debug_bounds("agents-session-header")
                    .expect("the session header shows");
                let case = format!("{width:?} at {scale_factor}x");

                assert!(nearly_equal(sidebar.left(), metrics.column_gap), "{case}");
                let islands = match conversation {
                    Some(conversation) => {
                        assert!(width > px(900.), "{case}: both do not fit");
                        assert!(
                            nearly_equal(conversation.left(), sidebar.right() + metrics.column_gap),
                            "{case}: {sidebar:?} {conversation:?}"
                        );
                        assert!(
                            nearly_equal(
                                inspector.left(),
                                conversation.right() + metrics.column_gap
                            ),
                            "{case}: {conversation:?} {inspector:?}"
                        );
                        vec![sidebar, conversation, inspector]
                    }
                    None => {
                        assert_eq!(width, px(900.), "{case}: both fit");
                        assert!(
                            nearly_equal(inspector.left(), sidebar.right() + metrics.column_gap),
                            "{case}: {sidebar:?} {inspector:?}"
                        );
                        vec![sidebar, inspector]
                    }
                };
                assert!(
                    nearly_equal(inspector.right(), width - metrics.column_gap),
                    "{case}: {inspector:?}"
                );
                for island in islands {
                    assert!(
                        nearly_equal(island.top(), title_row.bottom()),
                        "{case}: {island:?} {title_row:?}"
                    );
                    assert!(
                        nearly_equal(island.bottom(), height - metrics.gap),
                        "{case}: {island:?}"
                    );
                }
                assert!(
                    lies_within(header, title_row),
                    "{case}: {header:?} {title_row:?}"
                );
            }
        }
    }

    #[gpui::test]
    async fn session_rows_inspector_tabs_and_send_work_at_every_width_and_scale(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"src": {"main.rs": "fn main() {}\n"}}))
            .await;
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        let first = add_session(&view, Harness::KiroCli, "first", &mut cx);
        let second = add_session(&view, Harness::KiroCli, "second", &mut cx);
        show_review_panel(&view, &mut cx);
        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        let inspector = session_view.read_with(&cx, |view, _| {
            view.review_panel()
                .cloned()
                .expect("the review panel is open")
        });
        inspector.update_in(&mut cx, |inspector, window, cx| {
            inspector.open_file(PathBuf::from("/code/app/src/main.rs"), window, cx)
        });
        cx.run_until_parked();

        for scale_factor in [1., 2.] {
            cx.simulate_scale_factor_change(scale_factor);
            cx.simulate_resize(gpui::size(px(720.), px(760.)));
            cx.run_until_parked();
            assert_review_toggles_in_place(&session_view, &mut cx);

            for width in [900., 1300., 2200.] {
                cx.simulate_resize(gpui::size(px(width), px(760.)));
                cx.run_until_parked();

                for id in [first, second] {
                    draw_agents_window(&mut cx);
                    let row = session_bounds(&mut cx, format!("agent-session-row-{id}"))
                        .expect("the session row is painted");
                    cx.simulate_click(row.center(), gpui::Modifiers::none());
                    cx.run_until_parked();
                    view.read_with(&cx, |this, _| {
                        assert_eq!(this.active_session, Some(id), "{width} at {scale_factor}x")
                    });
                }

                assert_review_toggles_in_place(&session_view, &mut cx);

                draw_agents_window(&mut cx);
                let changes_tab = cx
                    .debug_bounds("inspector-changes-tab")
                    .expect("the changes tab is painted");
                cx.simulate_click(changes_tab.center(), gpui::Modifiers::none());
                cx.run_until_parked();
                draw_agents_window(&mut cx);
                assert!(cx.debug_bounds("inspector-changes-header").is_some());
                assert!(cx.debug_bounds("inspector-file-header").is_none());
                let file_tab = cx
                    .debug_bounds("inspector-file-tab-0")
                    .expect("the file tab is painted");
                cx.simulate_click(file_tab.center(), gpui::Modifiers::none());
                cx.run_until_parked();
                draw_agents_window(&mut cx);
                assert!(cx.debug_bounds("inspector-file-header").is_some());

                let covers = width <= 900.;
                let review_toggle = cx
                    .debug_bounds("toggle-review")
                    .expect("the review button is painted");
                if covers {
                    assert!(cx.debug_bounds("ICON-ArrowUp").is_none());
                    cx.simulate_click(review_toggle.center(), gpui::Modifiers::none());
                    cx.run_until_parked();
                }
                let message = format!("sent at {width} {scale_factor}");
                session_view.update_in(&mut cx, |view, window, cx| {
                    view.composer().update(cx, |editor, cx| {
                        editor.set_text(message.clone(), window, cx)
                    });
                });
                cx.run_until_parked();
                draw_agents_window(&mut cx);
                let send = cx
                    .debug_bounds("ICON-ArrowUp")
                    .expect("the send button is painted");
                cx.simulate_click(send.center(), gpui::Modifiers::none());
                cx.run_until_parked();
                assert_eq!(
                    transcript(&view, &mut cx).last(),
                    Some(&format!("agent: echo: {message}"))
                );
                if covers {
                    cx.simulate_click(review_toggle.center(), gpui::Modifiers::none());
                    cx.run_until_parked();
                }
            }
        }
    }

    #[gpui::test]
    async fn browse_files_shows_the_files_at_the_default_window_size(cx: &mut TestAppContext) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        app_state
            .fs
            .as_fake()
            .insert_tree(
                "/code/app",
                serde_json::json!({"src": {"main.rs": "fn main() {}\n"}, "notes.md": ""}),
            )
            .await;
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "first", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        draw_agents_window(&mut cx);
        for shown in [true, false, true] {
            let browse = cx
                .debug_bounds("browse-session-files")
                .expect("the button is painted");
            cx.simulate_click(browse.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            draw_agents_window(&mut cx);
            assert_eq!(cx.debug_bounds("inspector-tree").is_some(), shown);
            assert!(cx.debug_bounds("inspector-changes").is_some());
        }
        let tree = cx
            .debug_bounds("inspector-tree")
            .expect("the tree is painted");
        let row = cx
            .debug_bounds("inspector-tree-row")
            .expect("the tree lists the folder");
        assert!(lies_within(row, tree), "{row:?} {tree:?}");

        let find = cx
            .debug_bounds("inspector-find-file")
            .expect("the button is painted");
        cx.simulate_click(find.center(), gpui::Modifiers::none());
        cx.simulate_input("main");
        cx.run_until_parked();
        draw_agents_window(&mut cx);
        let found = cx
            .debug_bounds("inspector-tree-row")
            .expect("the file is found");
        cx.simulate_click(found.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        session_view.read_with(&cx, |view, cx| {
            let inspector = view.review_panel().expect("the panel is open").read(cx);
            assert_eq!(
                inspector.active_file(),
                Some(PathBuf::from("/code/app/src/main.rs").as_path())
            );
        });
    }

    fn assert_review_toggles_in_place(
        session_view: &Entity<ThreadView>,
        cx: &mut VisualTestContext,
    ) {
        draw_agents_window(cx);
        assert!(session_view.read_with(cx, |view, _| view.review_open));
        let title_row = cx
            .debug_bounds("agents-title-row")
            .expect("the title row is painted");
        let inspector = cx
            .debug_bounds("agents-inspector")
            .expect("the inspector is painted");
        for selector in [
            "toggle-review",
            "browse-session-files",
            "open-session-folder",
            "CLOSE_BUTTON-close-session",
        ] {
            let button = cx.debug_bounds(selector).expect(selector);
            assert!(
                lies_within(button, title_row) && button.bottom() <= inspector.top(),
                "{selector} {button:?} stays visible above the tabs of {inspector:?}"
            );
        }
        let toggle = cx
            .debug_bounds("toggle-review")
            .expect("the review button is painted");
        for open in [false, true] {
            cx.simulate_click(toggle.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            draw_agents_window(cx);
            assert_eq!(session_view.read_with(cx, |view, _| view.review_open), open);
            assert_eq!(cx.debug_bounds("toggle-review"), Some(toggle));
        }
    }

    fn show_review_panel(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) {
        let session_view = view.read_with(cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        session_view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
        cx.run_until_parked();
    }

    fn window_bounds(
        bounds: gpui::Bounds<gpui::ScaledPixels>,
        scale_factor: f32,
    ) -> gpui::Bounds<gpui::Pixels> {
        gpui::Bounds::new(
            gpui::point(
                px(bounds.origin.x.as_f32() / scale_factor),
                px(bounds.origin.y.as_f32() / scale_factor),
            ),
            gpui::size(
                px(bounds.size.width.as_f32() / scale_factor),
                px(bounds.size.height.as_f32() / scale_factor),
            ),
        )
    }

    fn nearly_equal(left: gpui::Pixels, right: gpui::Pixels) -> bool {
        (left - right).abs() < px(1.)
    }

    fn lies_within(inner: gpui::Bounds<gpui::Pixels>, outer: gpui::Bounds<gpui::Pixels>) -> bool {
        inner.left() >= outer.left() - px(1.)
            && inner.top() >= outer.top() - px(1.)
            && inner.right() <= outer.right() + px(1.)
            && inner.bottom() <= outer.bottom() + px(1.)
    }

    fn paints_solid_quad(
        cx: &mut VisualTestContext,
        bounds: gpui::Bounds<gpui::Pixels>,
        color: gpui::Hsla,
    ) -> bool {
        let (quads, scale_factor) =
            cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        quads.iter().any(|quad| {
            let painted = window_bounds(quad.bounds, scale_factor);
            quad.background.as_solid() == Some(color)
                && lies_within(painted, bounds)
                && lies_within(bounds, painted)
        })
    }

    fn painted_backdrop_bounds(cx: &mut VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let (backdrops, scale_factor) =
            cx.update(|window, _| (window.painted_backdrops(), window.scale_factor()));
        backdrops
            .iter()
            .map(|backdrop| window_bounds(backdrop.bounds, scale_factor))
            .collect()
    }

    #[gpui::test]
    async fn resetting_the_start_page_model_returns_to_the_harness_default(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        let launcher = start_page_models_agent();
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        view.update(&mut cx, |this, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.select_harness(Harness::KiroCli, cx);
        });
        cx.run_until_parked();
        open_start_model_picker(&view, &mut cx);
        close_start_model_picker(&view, &mut cx);
        view.update(&mut cx, |this, cx| {
            this.choose_start_model(Harness::KiroCli, "sonnet".into(), cx);
        });
        assert_eq!(
            stored(&model_key(Harness::KiroCli), &mut cx).as_deref(),
            Some("sonnet")
        );
        view.update(&mut cx, |this, cx| {
            this.choose_start_model(Harness::KiroCli, "".into(), cx);
        });
        view.read_with(&cx, |this, _| {
            assert!(!this.remembered_models.contains_key(&Harness::KiroCli));
            assert_eq!(
                this.start_model_label(
                    Harness::KiroCli,
                    this.model_catalogs.get(&Harness::KiroCli)
                ),
                "Auto",
                "the harness default is shown again"
            );
        });
        let mut removed = false;
        for _ in 0..200 {
            cx.run_until_parked();
            let value = cx
                .update(|_, cx| {
                    db::kvp::KeyValueStore::global(cx).read_kvp(&model_key(Harness::KiroCli))
                })
                .unwrap();
            if value.is_none() {
                removed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(removed, "the remembered model is cleared");
        view.update_in(&mut cx, |this, window, cx| {
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        assert!(chosen_models(&launcher.agent()).is_empty());
    }

    #[gpui::test]
    async fn the_chosen_worktree_stays_chosen_for_the_next_session(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_tree("/code/trees/topic", json!({"a.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        fs.add_linked_worktree_for_repo(
            Path::new("/code/app/.git"),
            true,
            git::repository::Worktree {
                path: PathBuf::from("/code/trees/topic"),
                ref_name: Some("refs/heads/topic".into()),
                sha: "deadbeef".into(),
                is_main: false,
                is_bare: false,
            },
        )
        .await;
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        let topic = PathBuf::from("/code/trees/topic");
        view.update_in(&mut cx, |this, window, cx| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
            this.set_checkout_mode(
                CheckoutMode::ExistingWorktree,
                Some(topic.clone()),
                window,
                cx,
            );
            this.start_session(&StartSession, window, cx);
        });
        cx.run_until_parked();
        view.update_in(&mut cx, |this, window, cx| {
            assert_eq!(
                this.active_session()
                    .map(|session| session.directory.clone()),
                Some(topic.clone())
            );
            this.new_session(&NewSession, window, cx);
        });
        cx.run_until_parked();
        view.read_with(&cx, |this, _| {
            assert_eq!(this.checkout_mode, CheckoutMode::ExistingWorktree);
            assert_eq!(
                this.selected_worktree,
                Some(topic.clone()),
                "the checkout chip still names the worktree the last session ran in"
            );
            assert!(this.checkouts.is_repository);
        });
    }

    #[gpui::test]
    async fn checkouts_resolve_to_the_folder_the_session_runs_in(cx: &mut TestAppContext) {
        use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeBranch};
        let fs = fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;
        fs.insert_tree("/code/lib", json!({".git": {}, "lib.rs": ""}))
            .await;
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        fs.insert_branches(Path::new("/code/lib/.git"), &["trunk"]);
        fs.create_dir(Path::new("/code/my trees/ünï/packages/web"))
            .await
            .expect("the fake checkout has no files, so the subfolder is made");
        let new_branch = |repository: &str, path: &str, name: &str, base: &str| {
            CheckoutChoice::NewWorktree(NewWorktreeRequest {
                repository: PathBuf::from(repository),
                path: PathBuf::from(path),
                branch: WorktreeBranch::New {
                    name: name.to_string(),
                    base_ref: base.to_string(),
                    base_remote: None,
                },
            })
        };
        let web = Path::new("/code/app/packages/web");
        let fs_handle: Arc<dyn fs::Fs> = fs.clone();

        let checkout = resolve_checkout(
            &fs_handle,
            web,
            new_branch(
                "/code/app",
                "/code/my trees/ünï",
                "ünï/fix",
                "refs/heads/main",
            ),
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .expect("the worktree is made");
        assert_eq!(
            checkout.directory,
            PathBuf::from("/code/my trees/ünï/packages/web"),
            "the session keeps its place inside the repository"
        );
        assert_eq!(checkout.branch.as_deref(), Some("ünï/fix"));
        assert!(checkout.is_linked_worktree);

        let checkout = resolve_checkout(
            &fs_handle,
            web,
            new_branch(
                "/code/lib",
                "/code/trees/lib-spike",
                "spike",
                "refs/heads/trunk",
            ),
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .expect("the worktree is made");
        assert_eq!(
            checkout.directory,
            PathBuf::from("/code/trees/lib-spike"),
            "another repository's worktree starts at its root"
        );

        let main = resolve_checkout(
            &fs_handle,
            Path::new("/code/app"),
            CheckoutChoice::ExistingWorktree {
                path: PathBuf::from("/code/app"),
            },
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .expect("the main worktree is listed");
        assert_eq!(main.directory, PathBuf::from("/code/app"));
        assert!(!main.is_linked_worktree);

        let error = resolve_checkout(
            &fs_handle,
            Path::new("/code/app"),
            CheckoutChoice::ExistingWorktree {
                path: PathBuf::from("/code/trees/gone"),
            },
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .err()
        .expect("the worktree was removed meanwhile");
        assert_eq!(
            format!("{error:#}"),
            "/code/trees/gone is no longer a worktree"
        );

        let local = resolve_checkout(
            &fs_handle,
            Path::new("/notes"),
            CheckoutChoice::Local,
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .expect("any folder works locally");
        assert_eq!(local.directory, PathBuf::from("/notes"));
        assert_eq!(local.branch, None);
        assert!(!local.is_linked_worktree);

        fs.remove_dir(
            Path::new("/code/lib"),
            fs::RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the repository is deleted");
        let error = resolve_checkout(
            &fs_handle,
            web,
            new_branch("/code/lib", "/code/trees/late", "late", "refs/heads/trunk"),
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .err()
        .expect("the repository is gone");
        assert_eq!(format!("{error:#}"), "/code/lib is not in a git repository");
        let error = resolve_checkout(
            &fs_handle,
            Path::new("/notes"),
            CheckoutChoice::ExistingWorktree {
                path: PathBuf::from("/notes"),
            },
            None,
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
        .err()
        .expect("a plain folder has no worktrees");
        assert_eq!(format!("{error:#}"), "/notes is not in a git repository");
    }

    struct CloneBehindRemote {
        _directory: tempfile::TempDir,
        root: PathBuf,
        app: PathBuf,
        stale_head: String,
        remote_head: String,
        diverged_head: String,
    }

    #[allow(clippy::disallowed_methods)]
    fn git(directory: &Path, arguments: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("GIT_CONFIG_GLOBAL", "")
            .env("GIT_CONFIG_SYSTEM", "")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn clone_behind_its_remote() -> CloneBehindRemote {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory
            .path()
            .canonicalize()
            .expect("the directory exists");
        let seed = root.join("seed");
        let app = root.join("app");
        git(&root, &["init", "--bare", "-b", "main", "origin.git"]);
        git(&root, &["init", "-b", "main", "seed"]);
        git(&seed, &["remote", "add", "origin", "../origin.git"]);
        git(&seed, &["commit", "--allow-empty", "-m", "first"]);
        git(&seed, &["push", "origin", "main"]);
        git(&root, &["clone", "origin.git", "app"]);
        let stale_head = git(&app, &["rev-parse", "HEAD"]);
        git(
            &app,
            &["checkout", "-b", "diverged", "--track", "origin/main"],
        );
        git(&app, &["commit", "--allow-empty", "-m", "local"]);
        let diverged_head = git(&app, &["rev-parse", "HEAD"]);
        git(&app, &["checkout", "main"]);
        git(&seed, &["commit", "--allow-empty", "-m", "second"]);
        git(&seed, &["push", "origin", "main"]);
        let remote_head = git(&seed, &["rev-parse", "HEAD"]);
        CloneBehindRemote {
            _directory: directory,
            root,
            app,
            stale_head,
            remote_head,
            diverged_head,
        }
    }

    fn new_worktree_of(
        clone: &CloneBehindRemote,
        base_ref: &str,
        base_remote: Option<&str>,
    ) -> CheckoutChoice {
        use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeBranch};
        use git_ui_core::worktree_service::RemoteBranchName;
        CheckoutChoice::NewWorktree(NewWorktreeRequest {
            repository: clone.app.clone(),
            path: clone.root.join("trees/agent"),
            branch: WorktreeBranch::New {
                name: "agent".to_string(),
                base_ref: base_ref.to_string(),
                base_remote: base_remote.and_then(RemoteBranchName::parse),
            },
        })
    }

    async fn resolve_with_git(
        folder: &Path,
        checkout: CheckoutChoice,
        cx: &mut TestAppContext,
    ) -> anyhow::Result<ResolvedCheckout> {
        cx.executor().allow_parking();
        let fs = fs::RealFs::new(None, cx.executor());
        let fs_handle: Arc<dyn fs::Fs> = fs;
        let git_binary = which::which("git").expect("git is installed");
        resolve_checkout(
            &fs_handle,
            folder,
            checkout,
            Some(&git_binary),
            BaseFetch::FromRemote,
            &mut cx.to_async(),
        )
        .await
    }

    fn install_post_checkout_hook(clone: &CloneBehindRemote, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let hooks = clone.app.join(".git/hooks");
        let hook = hooks.join("post-checkout");
        std::fs::write(&hook, script).expect("the hook is written");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
            .expect("the hook is executable");
        git(
            &clone.app,
            &["config", "core.hooksPath", &hooks.to_string_lossy()],
        );
    }

    #[gpui::test]
    async fn a_failing_checkout_hook_leaves_no_worktree_or_branch(cx: &mut TestAppContext) {
        let clone = clone_behind_its_remote();
        install_post_checkout_hook(&clone, "#!/bin/sh\nexit 1\n");

        let error = resolve_with_git(
            &clone.app,
            new_worktree_of(&clone, "refs/heads/main", None),
            cx,
        )
        .await
        .err()
        .expect("the hook fails the creation");

        assert!(
            format!("{error:#}").contains("creating the worktree of branch agent"),
            "{error:#}"
        );
        assert!(!clone.root.join("trees/agent").exists());
        assert_eq!(git(&clone.app, &["branch", "--list", "agent"]), "");

        install_post_checkout_hook(&clone, "#!/bin/sh\nexit 0\n");
        let checkout = resolve_with_git(
            &clone.app,
            new_worktree_of(&clone, "refs/heads/main", None),
            cx,
        )
        .await
        .expect("the retry works once the hook passes");
        assert_eq!(checkout.directory, clone.root.join("trees/agent"));
    }

    #[gpui::test]
    async fn new_worktrees_start_from_the_fetched_remote_and_run_its_hooks(
        cx: &mut TestAppContext,
    ) {
        for base_ref in [
            "refs/remotes/origin/main",
            "refs/heads/main",
            "refs/heads/diverged",
        ] {
            let clone = clone_behind_its_remote();
            install_post_checkout_hook(&clone, "#!/bin/sh\ntouch hook-ran\n");

            let checkout = resolve_with_git(
                &clone.app,
                new_worktree_of(&clone, base_ref, Some("origin/main")),
                cx,
            )
            .await
            .expect("the worktree is made");

            let expected = if base_ref == "refs/heads/diverged" {
                &clone.diverged_head
            } else {
                &clone.remote_head
            };
            assert_eq!(
                &git(&checkout.directory, &["rev-parse", "HEAD"]),
                expected,
                "the worktree based on {base_ref}"
            );
            assert!(
                checkout.directory.join("hook-ran").exists(),
                "the repository's hooks run for the worktree the user asked for"
            );
        }
    }

    #[gpui::test]
    async fn a_session_starts_at_the_root_when_the_base_lacks_the_folder(cx: &mut TestAppContext) {
        let clone = clone_behind_its_remote();
        let folder = clone.app.join("packages/unpublished");
        std::fs::create_dir_all(&folder).expect("the folder is made");

        let checkout = resolve_with_git(
            &folder,
            new_worktree_of(&clone, "refs/heads/main", None),
            cx,
        )
        .await
        .expect("the worktree is made");

        assert_eq!(checkout.directory, clone.root.join("trees/agent"));
    }

    #[gpui::test]
    async fn a_deleted_worktree_is_not_used_for_a_session(cx: &mut TestAppContext) {
        let clone = clone_behind_its_remote();
        let gone = clone.root.join("gone");
        git(
            &clone.app,
            &["worktree", "add", "-b", "gone", &gone.to_string_lossy()],
        );
        std::fs::remove_dir_all(&gone).expect("the worktree folder is deleted");

        let error = resolve_with_git(
            &clone.app,
            CheckoutChoice::ExistingWorktree { path: gone.clone() },
            cx,
        )
        .await
        .err()
        .expect("the worktree has no folder");

        assert_eq!(
            format!("{error:#}"),
            format!("{} is no longer a worktree", gone.display())
        );
    }

    #[gpui::test]
    async fn a_session_in_a_symlinked_folder_shows_its_branch(cx: &mut TestAppContext) {
        let clone = clone_behind_its_remote();
        let link = clone.root.join("link");
        std::os::unix::fs::symlink(&clone.app, &link).expect("the link is made");

        let checkout = resolve_with_git(&link, CheckoutChoice::Local, cx)
            .await
            .expect("the folder is used as it is");

        assert_eq!(checkout.branch.as_deref(), Some("main"));
    }

    async fn wait_for_window(
        view: &Entity<AgentsWindow>,
        cx: &mut VisualTestContext,
        expectation: &str,
        done: impl Fn(&AgentsWindow, &App) -> bool,
    ) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if view.read_with(cx, |this, cx| done(this, cx)) {
                return;
            }
            cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting until {expectation}");
    }

    fn form_is_ready(this: &AgentsWindow, cx: &App) -> bool {
        this.worktree_form
            .as_ref()
            .is_some_and(|form| form.read(cx).request(cx).is_ok())
    }

    #[gpui::test]
    async fn a_failed_fetch_creates_nothing_until_the_local_branch_is_chosen(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let clone = clone_behind_its_remote();
        git(
            &clone.app,
            &["remote", "set-url", "origin", "../missing.git"],
        );
        let app_state = init(cx);
        let app_state = Arc::new(AppState {
            fs: fs::RealFs::new(None, cx.executor()),
            languages: app_state.languages.clone(),
            client: app_state.client.clone(),
            user_store: app_state.user_store.clone(),
            workspace_store: app_state.workspace_store.clone(),
            build_window_options: app_state.build_window_options,
            node_runtime: app_state.node_runtime.clone(),
            session: app_state.session.clone(),
        });
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        cx.run_until_parked();
        view.update_in(&mut cx, |this, _, cx| {
            this.services.git_binary = Some(which::which("git").expect("git is installed"));
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
            this.add_folders(vec![clone.app.clone()], cx);
        });
        wait_for_window(&view, &mut cx, "the folder is read", |this, _| {
            this.checkouts.is_repository
        })
        .await;
        view.update_in(&mut cx, |this, window, cx| {
            this.prompt_editor.update(cx, |editor, cx| {
                editor.set_text("fix the build", window, cx)
            });
            this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx);
        });
        wait_for_window(&view, &mut cx, "the branches are loaded", |this, cx| {
            this.worktree_form
                .as_ref()
                .is_some_and(|form| !form.read(cx).is_loading())
        })
        .await;

        cx.simulate_input("agent-one");
        wait_for_window(&view, &mut cx, "the form is filled in", form_is_ready).await;
        cx.dispatch_action(StartSession);
        wait_for_window(&view, &mut cx, "the fetch fails", |this, _| {
            !this.starting && this.error.is_some()
        })
        .await;
        view.read_with(&cx, |this, cx| {
            let error = this.error.as_deref().unwrap_or_default();
            assert!(
                error.contains("git fetch failed for origin/main"),
                "{error}"
            );
            assert!(this.sessions.is_empty());
            assert_eq!(this.prompt_editor.read(cx).text(cx), "fix the build");
            assert_eq!(this.selected_folder.as_ref(), Some(&clone.app));
        });
        assert_eq!(git(&clone.app, &["branch", "--list", "agent-one"]), "");
        assert!(cx.debug_bounds("use-local-base").is_some());

        cx.simulate_input("-two");
        wait_for_window(&view, &mut cx, "the failure is dropped", |this, cx| {
            this.error.is_none() && form_is_ready(this, cx)
        })
        .await;
        assert!(cx.debug_bounds("use-local-base").is_none());

        cx.dispatch_action(StartSession);
        wait_for_window(&view, &mut cx, "the fetch fails again", |this, _| {
            !this.starting && this.error.is_some()
        })
        .await;
        let button = cx
            .debug_bounds("use-local-base")
            .expect("the local branch is offered");
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        wait_for_window(&view, &mut cx, "the session starts", |this, _| {
            !this.starting && !this.sessions.is_empty()
        })
        .await;
        let (branch, directory) = view.read_with(&cx, |this, _| {
            assert_eq!(this.error, None);
            let session = this.active_session().expect("a session is active");
            (session.branch.clone(), session.directory.clone())
        });
        assert_eq!(branch.as_deref(), Some("agent-one-two"));
        assert_eq!(git(&directory, &["rev-parse", "HEAD"]), clone.stale_head);
    }

    #[gpui::test]
    async fn a_session_that_is_ready_later_does_not_interrupt_another_one(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let clone = clone_behind_its_remote();
        let gate = clone.root.join("gate");
        install_post_checkout_hook(
            &clone,
            &format!(
                "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n",
                gate.display()
            ),
        );
        let app_state = init(cx);
        let app_state = Arc::new(AppState {
            fs: fs::RealFs::new(None, cx.executor()),
            languages: app_state.languages.clone(),
            client: app_state.client.clone(),
            user_store: app_state.user_store.clone(),
            workspace_store: app_state.workspace_store.clone(),
            build_window_options: app_state.build_window_options,
            node_runtime: app_state.node_runtime.clone(),
            session: app_state.session.clone(),
        });
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        cx.run_until_parked();
        let other = add_session(&view, Harness::KiroCli, "other work", &mut cx);
        cx.dispatch_action(NewSession);
        view.update_in(&mut cx, |this, _, cx| {
            this.services.git_binary = Some(which::which("git").expect("git is installed"));
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
            this.add_folders(vec![clone.app.clone()], cx);
        });
        wait_for_window(&view, &mut cx, "the folder is read", |this, _| {
            this.checkouts.is_repository
        })
        .await;
        view.update_in(&mut cx, |this, window, cx| {
            this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx);
        });
        wait_for_window(&view, &mut cx, "the branches are loaded", |this, cx| {
            this.worktree_form
                .as_ref()
                .is_some_and(|form| !form.read(cx).is_loading())
        })
        .await;
        cx.simulate_input("agent-one");
        wait_for_window(&view, &mut cx, "the form is filled in", form_is_ready).await;
        cx.dispatch_action(StartSession);
        view.read_with(&cx, |this, _| assert!(this.starting));

        let selector = format!("agent-session-row-{other}");
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let (_, row) = cx
            .debug_bounds_with_prefix(&selector)
            .into_iter()
            .next()
            .expect("the other session is listed");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        cx.simulate_input("go on ");
        std::fs::write(&gate, "").expect("the hook goes on");
        wait_for_window(&view, &mut cx, "the session starts", |this, _| {
            !this.starting && this.sessions.len() == 2
        })
        .await;
        cx.simulate_input("here");
        view.read_with(&cx, |this, cx| {
            assert_eq!(this.active_session, Some(other));
            let session = this.active_session().expect("the other session is shown");
            assert_eq!(
                session.view.read(cx).composer().read(cx).text(cx),
                "go on here"
            );
        });
        assert_eq!(titles(&view, &mut cx).len(), 2, "both are listed");
    }

    #[gpui::test]
    async fn typing_in_a_session_does_not_draw_its_transcript(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "hello", &mut cx);
        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        // Every part has to be kept from a frame that was not drawn as a whole first.
        cx.simulate_input("a");
        for _ in 0..3 {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
        let drawn = |cx: &mut VisualTestContext| {
            session_view.read_with(cx, |view, cx| view.timeline_renders(cx))
        };
        let before = drawn(&mut cx);
        assert!(before > 0);
        cx.simulate_input("typing");
        cx.run_until_parked();
        assert_eq!(drawn(&mut cx), before);
    }

    #[gpui::test]
    async fn toggling_review_in_a_session_notifies_the_window(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "change a.rs", &mut cx);
        let notified = std::rc::Rc::new(std::cell::Cell::new(false));
        let subscription = view.update(&mut cx, |_, cx| {
            let notified = notified.clone();
            cx.observe_self(move |_, _| notified.set(true))
        });
        cx.run_until_parked();
        notified.set(false);
        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        session_view.update_in(&mut cx, |view, window, cx| {
            view.toggle_review(&ToggleReview, window, cx);
        });
        cx.run_until_parked();
        assert!(
            notified.get(),
            "the window re-renders when the session view changes"
        );
        assert!(session_view.read_with(&cx, |view, _| view.review_open));
        drop(subscription);
    }

    #[gpui::test]
    async fn mouse_down_outside_the_titlebar_disarms_the_window_drag(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let titlebar = point(px(100.), px(10.));
        cx.simulate_mouse_down(titlebar, gpui::MouseButton::Left, gpui::Modifiers::none());
        assert!(view.read_with(&cx, |this, _| this.should_move_window));
        cx.simulate_mouse_down(
            point(px(1800.), px(1000.)),
            gpui::MouseButton::Left,
            gpui::Modifiers::none(),
        );
        assert!(!view.read_with(&cx, |this, _| this.should_move_window));
        cx.simulate_mouse_move(titlebar, None, gpui::Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn kiros_spawn_opens_a_session_beside_the_one_that_asked(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        cx.run_until_parked();
        let first = add_session(&view, Harness::KiroCli, "start", &mut cx);
        cx.run_until_parked();
        let thread = view.read_with(&cx, |this, _| this.sessions[0].thread.clone());
        thread.update(&mut cx, |thread, cx| {
            thread.send("/spawn review the diff --name reviewer".into(), cx)
        });
        cx.run_until_parked();

        view.read_with(&cx, |this, cx| {
            assert_eq!(this.sessions.len(), 2);
            let spawned = &this.sessions[0];
            assert_ne!(spawned.id, first);
            assert_eq!(this.active_session, Some(spawned.id));
            assert_eq!(spawned.harness, Harness::KiroCli);
            assert_eq!(spawned.directory, PathBuf::from("/code/app"));
            assert_eq!(spawned.project.as_ref(), Path::new("/code/app"));
            let thread = spawned.thread.read(cx);
            assert_eq!(thread.title.as_ref(), "reviewer");
            assert!(matches!(
                thread.entries.first(),
                Some(thread::ThreadEntry::User { text }) if text == "review the diff"
            ));
            assert_eq!(this.sessions[1].id, first, "the asking session stays");
        });
    }

    #[gpui::test]
    async fn session_timeline_starts_below_the_header_with_review_open(cx: &mut TestAppContext) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::ClaudeCode, "verify ui", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();
        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        session_view.update_in(&mut cx, |view, window, cx| view.show_panel(window, cx));
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let header = cx
            .debug_bounds("agents-session-header")
            .expect("the session header shows");
        let timeline = cx
            .debug_bounds("thread-timeline")
            .expect("the timeline shows");
        let inspector = cx
            .debug_bounds("agents-inspector")
            .expect("the review panel shows");
        assert!(
            timeline.top() + px(1.) >= header.bottom(),
            "timeline should clip below the header: {timeline:?} vs {header:?}"
        );
        assert!(
            header.bottom() <= inspector.top(),
            "the header lies above the islands: {header:?} vs {inspector:?}"
        );
        assert!(timeline.right() <= inspector.left());
        let changes_tab = cx
            .debug_bounds("inspector-changes-tab")
            .expect("the changes tab is painted");
        assert!(
            changes_tab.top() >= header.bottom(),
            "the tabs start below the header strip: {changes_tab:?} vs {header:?}"
        );
        let island_color = cx.update(|_, cx| {
            use theme::ActiveTheme as _;
            cx.theme().colors().editor_background
        });
        assert!(
            paints_solid_quad(&mut cx, inspector, island_color),
            "the review panel is an island like the editor"
        );
        assert!(
            painted_backdrop_bounds(&mut cx)
                .iter()
                .all(|backdrop| !backdrop.intersects(&inspector)),
            "the review island does not blur what lies behind it"
        );
    }

    #[gpui::test]
    async fn a_closed_review_panel_fades_out_over_a_transcript_that_has_its_room(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "check ui", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();
        let full_width = bounds_after_a_frame("thread-timeline", &mut cx).size.width;
        cx.update(|_, cx| ui::enable_surface_motion(true, cx));

        let review = bounds_after_a_frame("toggle-review", &mut cx);
        cx.simulate_click(review.center(), gpui::Modifiers::none());
        let entering = bounds_after_a_frame("agents-inspector", &mut cx);
        let narrow_width = bounds_after_a_frame("thread-timeline", &mut cx).size.width;
        assert!(narrow_width < full_width);
        settle_motion(&mut cx);
        let settled = bounds_after_a_frame("agents-inspector", &mut cx);
        assert_eq!(entering.size, settled.size);
        assert!(
            entering.left() > settled.left(),
            "the panel comes in from the right: {entering:?} then {settled:?}"
        );
        assert_eq!(
            bounds_after_a_frame("thread-timeline", &mut cx).size.width,
            narrow_width,
            "the transcript is laid out once"
        );

        let review = bounds_after_a_frame("toggle-review", &mut cx);
        cx.simulate_click(review.center(), gpui::Modifiers::none());
        assert_eq!(
            bounds_after_a_frame("thread-timeline", &mut cx).size.width,
            full_width
        );
        assert_eq!(
            bounds_after_a_frame("agents-inspector", &mut cx),
            settled,
            "the closed panel fades where it stood"
        );
        settle_motion(&mut cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(cx.debug_bounds("agents-inspector"), None);
    }

    #[gpui::test]
    async fn the_hidden_sidebar_fades_out_over_content_that_has_its_room(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "check ui", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();
        let content = bounds_after_a_frame("thread-timeline", &mut cx);
        cx.update(|_, cx| ui::enable_surface_motion(true, cx));

        cx.dispatch_action(ToggleSidebar);
        let wide = bounds_after_a_frame("thread-timeline", &mut cx);
        assert!(wide.left() < content.left());
        assert!(view.read_with(&cx, |this, _| this.sidebar_presence.is_leaving()));
        settle_motion(&mut cx);
        assert!(!view.read_with(&cx, |this, _| this.sidebar_presence.is_mounted()));
        assert_eq!(bounds_after_a_frame("thread-timeline", &mut cx), wide);

        cx.dispatch_action(ToggleSidebar);
        assert_eq!(
            bounds_after_a_frame("thread-timeline", &mut cx),
            content,
            "the content is in its final place in the first frame"
        );
        settle_motion(&mut cx);
        assert_eq!(bounds_after_a_frame("thread-timeline", &mut cx), content);
    }

    fn settle_motion(cx: &mut VisualTestContext) {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
    }

    fn bounds_after_a_frame(
        selector: &'static str,
        cx: &mut VisualTestContext,
    ) -> gpui::Bounds<gpui::Pixels> {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} shows"))
    }

    #[gpui::test]
    async fn session_header_buttons_open_review_and_browse_without_terminal_button(
        cx: &mut TestAppContext,
    ) {
        let app_state = init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "check ui", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }

        let session_view = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        session_view.read_with(&cx, |view, _| {
            assert!(!view.review_open);
        });

        assert!(
            cx.debug_bounds("ICON-Terminal").is_none(),
            "terminal button should be removed from the session header"
        );
        assert!(
            cx.debug_bounds("browse-session-files").is_some(),
            "browse files button should be present"
        );
        assert!(
            cx.debug_bounds("open-session-folder").is_some(),
            "open folder button should be present"
        );
        assert!(
            cx.debug_bounds("CLOSE_BUTTON-close-session").is_some(),
            "close session button should be present"
        );

        let browse = cx
            .debug_bounds("browse-session-files")
            .expect("browse files button bounds");
        cx.simulate_click(browse.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        session_view.read_with(&cx, |view, _| {
            assert!(view.review_open);
        });

        let review = cx
            .debug_bounds("toggle-review")
            .expect("review button bounds");
        cx.simulate_click(review.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        session_view.read_with(&cx, |view, _| {
            assert!(!view.review_open);
        });

        cx.simulate_click(review.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        session_view.read_with(&cx, |view, _| {
            assert!(view.review_open);
        });
    }

    #[gpui::test]
    async fn close_session_button_removes_a_closed_session(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
        add_session(&view, Harness::KiroCli, "close me", &mut cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();

        view.update_in(&mut cx, |this, _, cx| {
            let session = this.active_session().expect("a session is active");
            session.thread.update(cx, |thread, _| {
                thread.status = thread::ThreadStatus::Closed("done".into());
            });
        });
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }

        let close = cx
            .debug_bounds("CLOSE_BUTTON-close-session")
            .expect("close session button bounds");
        cx.simulate_click(close.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        view.read_with(&cx, |this, _| {
            assert!(this.sessions.is_empty());
            assert!(this.active_session.is_none());
        });
    }

    fn draw_agents_window(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    fn session_bounds(
        cx: &mut VisualTestContext,
        selector: String,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.debug_bounds_with_prefix(&selector)
            .into_iter()
            .find(|(painted, _)| painted == &selector)
            .map(|(_, bounds)| bounds)
    }

    fn project_activity(cx: &mut VisualTestContext) -> Option<ActivityIndicatorKind> {
        cx.update(|_, cx| {
            cx.try_global::<AgentActivity>()
                .and_then(|activity| activity.project_activity(Path::new("/code/app")))
        })
    }

    #[gpui::test]
    async fn session_activity_follows_the_symlink_to_the_open_project(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code", json!({})).await;
        fs.insert_tree("/trees/feature", json!({})).await;
        fs.insert_symlink("/code/app", PathBuf::from("/trees/feature"))
            .await;
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            echo_agent(),
            cx,
        );
        add_session(&view, Harness::KiroCli, "start", &mut cx);
        cx.update(|_, cx| {
            cx.update_global::<AgentActivity, _>(|activity, _| {
                let root = Path::new("/trees/feature");
                assert_eq!(
                    activity.project_activity(root),
                    Some(ActivityIndicatorKind::Completed)
                );
                activity.visit_project(root);
                assert_eq!(activity.project_activity(Path::new("/code/app")), None);
            });
        });
    }

    struct MissingProgram;

    impl crate::acp::AgentLauncher for MissingProgram {
        fn launch(
            &self,
            _: &AgentCommand,
            _: &Path,
            _: &gpui::BackgroundExecutor,
        ) -> anyhow::Result<crate::acp::AgentTransport> {
            anyhow::bail!("no such file or directory")
        }

        fn home_directory(&self) -> PathBuf {
            PathBuf::from("/home/nobody")
        }
    }

    #[gpui::test]
    async fn an_agent_that_cannot_start_shows_as_failed(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            Arc::new(MissingProgram),
            cx,
        );

        add_session(&view, Harness::KiroCli, "start", &mut cx);

        assert_eq!(
            project_activity(&mut cx),
            Some(ActivityIndicatorKind::Failed)
        );
    }

    #[gpui::test]
    async fn retrying_keeps_what_was_typed_after_the_failure(cx: &mut TestAppContext) {
        let app_state = init(cx);
        let launcher = Arc::new(FakeLauncher::new(
            |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => agent.fail(id, "the folder is gone"),
                    _ => {}
                }
            },
        ));
        let (view, mut cx) = open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
        let session_id = add_session(&view, Harness::KiroCli, "start", &mut cx);
        let failed_thread = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .entity_id()
        });
        view.update_in(&mut cx, |this, window, cx| {
            let session = this.active_session().expect("a session is active");
            let composer = session
                .view
                .read(cx)
                .composer_area
                .read(cx)
                .composer()
                .clone();
            composer.update(cx, |composer, cx| {
                composer.set_text("and add tests", window, cx)
            });
        });
        cx.run_until_parked();

        cx.dispatch_action(RetrySession);
        cx.run_until_parked();

        view.read_with(&cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            assert_eq!(session.id, session_id, "it is the same session");
            assert_ne!(
                session.thread.entity_id(),
                failed_thread,
                "the agent was started again"
            );
            assert_eq!(
                session.view.read(cx).composer_area.read(cx).draft(cx).text,
                "and add tests"
            );
        });
    }

    async fn session_tab_activity_lifecycle(harness: Harness, cx: &mut TestAppContext) {
        let app_state = init(cx);
        let prompt_id = Arc::new(parking_lot::Mutex::new(None::<Value>));
        let launcher = Arc::new(FakeLauncher::new({
            let prompt_id = prompt_id.clone();
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
                    Some("session/prompt") => {
                        *prompt_id.lock() = Some(id.clone());
                    }
                    _ => {}
                }
            }
        }));
        let (view, mut cx) = open(
            app_state,
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        let id = add_session(&view, harness, "start", &mut cx);
        draw_agents_window(&mut cx);

        assert!(
            session_bounds(&mut cx, format!("agent-session-snake-{id}")).is_some(),
            "a working session shows the snake"
        );
        assert!(
            session_bounds(&mut cx, format!("agent-session-completed-{id}")).is_none(),
            "a working session has not completed"
        );

        let prompt = prompt_id
            .lock()
            .clone()
            .expect("the agent received the prompt");
        launcher
            .agent()
            .respond(&prompt, json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
        draw_agents_window(&mut cx);

        assert!(
            session_bounds(&mut cx, format!("agent-session-completed-{id}")).is_some(),
            "a finished turn shows the completion indicator"
        );
        assert!(
            session_bounds(&mut cx, format!("agent-session-snake-{id}")).is_none(),
            "a finished turn stops the snake"
        );
        assert_eq!(
            project_activity(&mut cx),
            Some(ActivityIndicatorKind::Completed)
        );

        let row = session_bounds(&mut cx, format!("agent-session-row-{id}"))
            .expect("the session row is painted");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        // Under the mouse the row shows its action in place of its state.
        cx.simulate_mouse_move(
            gpui::point(row.right() + gpui::px(200.), row.center().y),
            None::<gpui::MouseButton>,
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
        draw_agents_window(&mut cx);

        assert!(
            session_bounds(&mut cx, format!("agent-session-completed-{id}")).is_none(),
            "visiting the session clears its completion indicator"
        );
        assert!(
            session_bounds(&mut cx, format!("agent-session-snake-{id}")).is_none(),
            "visiting an idle session shows no snake"
        );
        assert_eq!(project_activity(&mut cx), None);

        let thread = view.read_with(&cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        });
        thread.update(&mut cx, |thread, cx| thread.send("again".into(), cx));
        cx.run_until_parked();
        draw_agents_window(&mut cx);

        assert!(
            session_bounds(&mut cx, format!("agent-session-snake-{id}")).is_some(),
            "resumed work shows the snake again"
        );
        assert!(
            session_bounds(&mut cx, format!("agent-session-completed-{id}")).is_none(),
            "resumed work clears the completion indicator"
        );
        assert_eq!(
            project_activity(&mut cx),
            Some(ActivityIndicatorKind::Running)
        );
    }

    #[gpui::test]
    async fn kiro_cli_session_tab_activity_lifecycle(cx: &mut TestAppContext) {
        session_tab_activity_lifecycle(Harness::KiroCli, cx).await;
    }

    #[gpui::test]
    async fn omp_session_tab_activity_lifecycle(cx: &mut TestAppContext) {
        session_tab_activity_lifecycle(Harness::Omp, cx).await;
    }
}

/// Drives the window with the shortcuts of the shipped keymap, so a binding
/// that another one shadows fails here.
mod keyboard {
    use super::super::*;
    use super::TestServices;
    use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
    use gpui::{AnyWindowHandle, TestActivation, TestAppContext, VisualTestContext};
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
        app_state: Arc<AppState>,
        launcher: Arc<FakeLauncher>,
        code_window: AnyWindowHandle,
    }

    async fn setup(cx: &mut TestAppContext) -> Setup {
        setup_with_files(json!({"a.rs": "a\n"}), cx).await
    }

    async fn setup_with_files(files: Value, cx: &mut TestAppContext) -> Setup {
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            cx.set_global(db::AppDatabase::test_new());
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
                    data_home: None,
                    use_keychain: false,
                },
                search_path: Some(std::ffi::OsString::new()),
                git_binary: None,
            })));
        });
        app_state.fs.as_fake().insert_tree("/code/app", files).await;
        let code_window = open_code_window(&app_state, "/code/app", cx).await;
        Setup {
            app_state,
            launcher,
            code_window,
        }
    }

    /// Opens `folder` in a code window and brings that window to the front.
    async fn open_code_window(
        app_state: &Arc<AppState>,
        folder: &str,
        cx: &mut TestAppContext,
    ) -> AnyWindowHandle {
        let project = Project::test(app_state.fs.clone(), [Path::new(folder)], cx).await;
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
        code_window.into()
    }

    /// Brings `window` to the front the way clicking it would.
    fn click_window(window: AnyWindowHandle, cx: &mut TestAppContext) {
        window
            .update(cx, |_, window, _| window.activate_window())
            .expect("the window is open");
        cx.run_until_parked();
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
            ..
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
        press(window, "cmd-}", cx);
        assert_eq!(active(cx), Some(ids[1]));
        press(window, "cmd-}", cx);
        assert_eq!(active(cx), Some(ids[0]));
        press(window, "cmd-{", cx);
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
            ..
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
                    .composer_area
                    .read(cx)
                    .matching_commands(cx)
                    .into_iter()
                    .map(|command| command.name.to_string())
                    .collect::<Vec<_>>()
            })
        };
        type_text(window, "/", cx);
        // The agent's own commands come first, then Kiro's terminal ones.
        assert_eq!(offered(cx)[..3], ["compact", "clear", "model"]);
        type_text(window, "c", cx);
        assert_eq!(offered(cx)[..2], ["compact", "clear"]);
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

    /// Opens a menu the way clicking its button does, outside any update of
    /// the window's view.
    fn show_menu<M: gpui::ManagedView>(
        handle: WindowHandle<AgentsWindow>,
        menu: impl FnOnce(&AgentsWindow) -> PopoverMenuHandle<M>,
        cx: &mut TestAppContext,
    ) {
        let menu = read(handle, cx, |this, _| menu(this));
        cx.update_window(handle.into(), |_, window, cx| menu.show(window, cx))
            .expect("the agents window is open");
        cx.run_until_parked();
        // The menu takes focus two frames after it opens.
        for _ in 0..2 {
            cx.update_window(handle.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            })
            .expect("the agents window is open");
            cx.run_until_parked();
        }
    }

    fn is_focused(
        handle: WindowHandle<AgentsWindow>,
        cx: &mut TestAppContext,
        focus_handle: impl FnOnce(&AgentsWindow, &App) -> FocusHandle,
    ) -> bool {
        handle
            .update(cx, |this, window, cx| {
                focus_handle(this, cx).is_focused(window)
            })
            .expect("the agents window is open")
    }

    /// Presses cmd-i in the agents window and checks it shows `code_window` instead, then goes
    /// back to the agents with cmd-i there.
    #[track_caller]
    fn assert_cmd_i_round_trip(
        agents: WindowHandle<AgentsWindow>,
        code_window: AnyWindowHandle,
        state: &str,
        cx: &mut TestAppContext,
    ) {
        assert_eq!(active_window(cx), Some(agents.into()), "{state}");
        for (from, to) in [(agents.into(), code_window), (code_window, agents.into())] {
            press(from, "cmd-i", cx);
            assert_eq!(active_window(cx), Some(to), "cmd-i with {state}");
            assert!(cx.is_window_on_screen(to), "it is shown with {state}");
            assert!(
                !cx.is_window_on_screen(from),
                "the other window is hidden with {state}"
            );
        }
    }

    #[gpui::test]
    async fn cmd_i_returns_to_the_code_from_every_focus(cx: &mut TestAppContext) {
        let Setup { code_window, .. } =
            setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        install_kiro(agents, cx);

        assert!(is_focused(agents, cx, |this, cx| this
            .prompt_editor
            .focus_handle(cx)));
        assert_cmd_i_round_trip(agents, code_window, "the task box focused", cx);

        agents
            .update(cx, |this, window, cx| {
                this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        assert!(read(agents, cx, |this, _| this.checkouts.is_repository));
        assert!(is_focused(agents, cx, |this, cx| this
            .worktree_form
            .as_ref()
            .expect("New worktree shows the form")
            .read(cx)
            .branch_name_editor()
            .focus_handle(cx)));
        assert_cmd_i_round_trip(agents, code_window, "the branch name focused", cx);
        agents
            .update(cx, |this, window, cx| {
                this.set_checkout_mode(CheckoutMode::Local, None, window, cx)
            })
            .expect("the agents window is open");

        show_menu(agents, |this| this.folder_menu.clone(), cx);
        cx.run_until_parked();
        assert!(
            agents
                .update(cx, |this, window, cx| this
                    .folder_menu
                    .is_focused(window, cx))
                .expect("the agents window is open"),
            "the folder menu is open and focused"
        );
        assert_cmd_i_round_trip(agents, code_window, "the folder menu open", cx);
        agents
            .update(cx, |this, _, cx| this.folder_menu.hide(cx))
            .expect("the agents window is open");
        cx.run_until_parked();

        show_menu(agents, |this| this.checkout_menu.clone(), cx);
        cx.run_until_parked();
        assert!(read(agents, cx, |this, _| this.checkout_menu.is_deployed()));
        assert_cmd_i_round_trip(agents, code_window, "the checkout menu open", cx);
        agents
            .update(cx, |this, _, cx| this.checkout_menu.hide(cx))
            .expect("the agents window is open");
        cx.run_until_parked();

        agents
            .update(cx, |_, window, cx| window.blur(cx))
            .expect("the agents window is open");
        cx.run_until_parked();
        assert!(
            is_focused(agents, cx, |this, cx| this.prompt_editor.focus_handle(cx)),
            "the start page takes the lost keyboard back"
        );
        assert_cmd_i_round_trip(agents, code_window, "the keyboard lost", cx);

        install_kiro(agents, cx);
        type_text(agents.into(), "quick fix", cx);
        press(agents.into(), "cmd-enter", cx);
        assert_eq!(user_messages(agents, cx), ["quick fix"]);
        assert!(is_focused(agents, cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .view
                .read(cx)
                .composer()
                .focus_handle(cx)
        }));
        assert_cmd_i_round_trip(agents, code_window, "the session's message box focused", cx);

        agents
            .update(cx, |_, window, cx| window.blur(cx))
            .expect("the agents window is open");
        cx.run_until_parked();
        assert_cmd_i_round_trip(
            agents,
            code_window,
            "a session open and the keyboard lost",
            cx,
        );
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            2,
            "no window was opened"
        );
    }

    /// Opens `folder` in the agents window's composer and starts a session of `harness` there.
    fn start_session_in(
        agents: WindowHandle<AgentsWindow>,
        folder: &str,
        harness: Harness,
        cx: &mut TestAppContext,
    ) {
        agents
            .update(cx, |this, _, cx| {
                this.installed = vec![(
                    harness,
                    Some(AgentCommand {
                        program: PathBuf::from("/bin").join(harness.program()),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    }),
                )];
                this.selected_harness = harness;
                this.select_folder(PathBuf::from(folder), cx);
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        type_text(agents.into(), "quick fix", cx);
        press(agents.into(), "cmd-enter", cx);
        assert_eq!(
            read(agents, cx, |this, _| this
                .active_session()
                .map(|session| session.directory.clone())),
            Some(PathBuf::from(folder))
        );
    }

    fn bounds_of(cx: &mut VisualTestContext, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.debug_bounds_with_prefix(selector)
            .into_iter()
            .find(|(painted, _)| painted == selector)
            .map(|(_, bounds)| bounds)
    }

    /// Clicks the control painted with the debug selector `selector`.
    fn click(window: AnyWindowHandle, selector: &str, cx: &mut TestAppContext) {
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let bounds =
            bounds_of(&mut cx, selector).unwrap_or_else(|| panic!("{selector} is painted"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    fn click_left(window: AnyWindowHandle, selector: &str, cx: &mut TestAppContext) {
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let bounds =
            bounds_of(&mut cx, selector).unwrap_or_else(|| panic!("{selector} is painted"));
        cx.simulate_click(
            bounds.left_center() + gpui::point(gpui::px(12.), gpui::px(0.)),
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
    }

    fn right_click(window: AnyWindowHandle, selector: &str, cx: &mut TestAppContext) {
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let position = bounds_of(&mut cx, selector)
            .unwrap_or_else(|| panic!("{selector} is painted"))
            .center();
        cx.simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
        cx.simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    /// Shows `path` in the inspector of the active session.
    fn inspect_file(agents: WindowHandle<AgentsWindow>, path: &str, cx: &mut TestAppContext) {
        agents
            .update(cx, |this, window, cx| {
                let view = this
                    .active_session()
                    .expect("a session is active")
                    .view
                    .clone();
                view.update(cx, |view, cx| {
                    view.browse_files(window, cx);
                    view.review_panel()
                        .expect("browsing files opens the inspector")
                        .clone()
                        .update(cx, |inspector, cx| {
                            inspector.open_file(PathBuf::from(path), window, cx)
                        });
                });
            })
            .expect("the agents window is open");
        cx.run_until_parked();
    }

    fn code_workspace<R>(
        code_window: AnyWindowHandle,
        cx: &mut TestAppContext,
        read: impl FnOnce(&Workspace, &App) -> R,
    ) -> R {
        code_window
            .downcast::<MultiWorkspace>()
            .expect("a code window")
            .read_with(cx, |multi_workspace, cx| {
                read(multi_workspace.workspace().read(cx), cx)
            })
            .expect("the code window is open")
    }

    fn open_file(code_window: AnyWindowHandle, cx: &mut TestAppContext) -> Option<PathBuf> {
        code_workspace(code_window, cx, |workspace, cx| {
            let path = workspace.active_item(cx)?.project_path(cx)?;
            workspace.project().read(cx).absolute_path(&path, cx)
        })
    }

    fn open_folders(code_window: AnyWindowHandle, cx: &mut TestAppContext) -> Vec<PathBuf> {
        code_workspace(code_window, cx, |workspace, cx| {
            workspace
                .visible_worktrees(cx)
                .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                .collect()
        })
    }

    /// Checks that `window` is shown and that the agents window, or the editor the user came
    /// from if `window` is the agents window, is hidden.
    #[track_caller]
    fn assert_shown(window: AnyWindowHandle, cx: &mut TestAppContext) {
        assert!(cx.is_window_on_screen(window), "on screen");
        assert_eq!(cx.window_stack().first(), Some(&window), "in front");
        assert_eq!(active_window(cx), Some(window), "takes the keyboard");
        let agents = agents_window(cx);
        let hidden = if window == agents.into() {
            read(agents, cx, |this, cx| {
                this.code_window
                    .filter(|code_window| cx.windows().contains(code_window))
            })
        } else {
            Some(agents.into())
        };
        if let Some(hidden) = hidden {
            assert!(!cx.is_window_on_screen(hidden), "the other one is hidden");
        }
    }

    #[gpui::test]
    async fn cmd_i_shows_the_window_before_the_app_is_activated(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        cx.take_activations();

        press(code_window, "cmd-i", cx);
        let agents: AnyWindowHandle = agents_window(cx).into();
        assert_shown(agents, cx);
        assert_eq!(
            cx.take_activations(),
            [TestActivation::Window(agents), TestActivation::App],
            "the new window is shown once, when it has something to show"
        );

        press(agents, "cmd-i", cx);
        assert_shown(code_window, cx);
        assert_eq!(
            cx.take_activations(),
            [TestActivation::Window(code_window), TestActivation::App]
        );

        press(code_window, "cmd-i", cx);
        assert_shown(agents, cx);
        assert_eq!(
            cx.take_activations(),
            [TestActivation::Window(agents), TestActivation::App]
        );
    }

    #[gpui::test]
    async fn cmd_i_restores_minimized_windows(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents: AnyWindowHandle = agents_window(cx).into();
        let minimize = |window: AnyWindowHandle, cx: &mut TestAppContext| {
            window
                .update(cx, |_, window, _| window.minimize_window())
                .expect("the window is open");
            cx.run_until_parked();
            assert!(cx.is_window_minimized(window));
        };

        minimize(code_window, cx);
        press(agents, "cmd-i", cx);
        assert!(!cx.is_window_minimized(code_window));
        assert_shown(code_window, cx);

        minimize(agents, cx);
        press(code_window, "cmd-i", cx);
        assert!(!cx.is_window_minimized(agents));
        assert_shown(agents, cx);

        // Without a window to go back to, one that is only minimized is found too.
        agents_window(cx)
            .update(cx, |this, _, _| this.code_window = None)
            .expect("the agents window is open");
        minimize(code_window, cx);
        press(agents, "cmd-i", cx);
        assert!(!cx.is_window_minimized(code_window));
        assert_shown(code_window, cx);
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn the_open_folder_button_shows_the_editor(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/worktree", json!({"b.rs": "b\n"}))
            .await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        assert_shown(agents.into(), cx);

        click(agents.into(), "open-session-folder", cx);
        assert_shown(code_window, cx);

        press(code_window, "cmd-i", cx);
        assert_shown(agents.into(), cx);
        press(agents.into(), "cmd-shift-o", cx);
        assert_shown(code_window, cx);
        assert_eq!(open_folders(code_window, cx), [PathBuf::from("/code/app")]);

        press(code_window, "cmd-i", cx);
        press(agents.into(), "cmd-n", cx);
        start_session_in(agents, "/code/worktree", Harness::KiroCli, cx);
        cx.take_activations();
        click(agents.into(), "open-session-folder", cx);
        assert_shown(code_window, cx);
        assert_eq!(
            open_folders(code_window, cx),
            [PathBuf::from("/code/worktree")]
        );
        assert_eq!(
            cx.take_activations(),
            [TestActivation::Window(code_window)],
            "the editor is raised once"
        );
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn open_in_flint_shows_the_editor(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        inspect_file(agents, "/code/app/a.rs", cx);
        assert_eq!(open_file(code_window, cx), None);

        click(agents.into(), "inspector-open-in-flint", cx);
        assert_shown(code_window, cx);
        assert_eq!(
            open_file(code_window, cx),
            Some(PathBuf::from("/code/app/a.rs"))
        );
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn files_changed_rows_have_the_file_menu(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        VisualTestContext::from_window(agents.into(), cx)
            .simulate_resize(gpui::size(gpui::px(1900.), gpui::px(900.)));
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        click_left(agents.into(), "thread-edits-header", cx);
        let reveal = ui::utils::reveal_in_file_manager_label(false);
        right_click(agents.into(), "thread-edit-0", cx);
        {
            let mut visual = VisualTestContext::from_window(agents.into(), cx);
            for entry in ["Open", "Open in Flint", "Copy Path", "Copy Relative Path"] {
                assert!(
                    bounds_of(&mut visual, &format!("MENU_ITEM-{entry}")).is_some(),
                    "{entry}"
                );
            }
            assert!(
                bounds_of(&mut visual, &format!("MENU_ITEM-{reveal}")).is_some(),
                "{reveal}"
            );
        }
        click(agents.into(), "MENU_ITEM-Copy Path", cx);
        let copied = VisualTestContext::from_window(agents.into(), cx)
            .read_from_clipboard()
            .and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("/code/app/a.rs"));

        right_click(agents.into(), "thread-edit-0", cx);
        click(agents.into(), "MENU_ITEM-Copy Relative Path", cx);
        let copied = VisualTestContext::from_window(agents.into(), cx)
            .read_from_clipboard()
            .and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("a.rs"));

        right_click(agents.into(), "thread-edit-0", cx);
        click(agents.into(), &format!("MENU_ITEM-{reveal}"), cx);
        cx.run_until_parked();
        assert_eq!(cx.revealed_paths(), [PathBuf::from("/code/app/a.rs")]);

        right_click(agents.into(), "thread-edit-0", cx);
        click(agents.into(), "MENU_ITEM-Open", cx);
        let active = read(agents, cx, |this, cx| {
            let view = this
                .active_session()
                .expect("a session is active")
                .view
                .clone();
            view.read(cx).review_panel().map(|inspector| {
                inspector
                    .read(cx)
                    .active_file()
                    .map(|path| path.to_path_buf())
            })
        });
        assert_eq!(active, Some(Some(PathBuf::from("/code/app/a.rs"))));

        right_click(agents.into(), "thread-edit-0", cx);
        click(agents.into(), "MENU_ITEM-Open in Flint", cx);
        assert_shown(code_window, cx);
        assert_eq!(
            open_file(code_window, cx),
            Some(PathBuf::from("/code/app/a.rs"))
        );
    }

    /// Answers the message that `path` is gone.
    #[track_caller]
    fn dismiss_missing(
        agents: WindowHandle<AgentsWindow>,
        message: &str,
        path: &str,
        cx: &mut TestAppContext,
    ) {
        let visual = VisualTestContext::from_window(agents.into(), cx);
        assert_eq!(
            visual.pending_prompt(),
            Some((message.to_string(), path.to_string()))
        );
        visual.simulate_prompt_answer("OK");
        visual.run_until_parked();
        assert_shown(agents.into(), cx);
    }

    #[gpui::test]
    async fn open_in_flint_says_that_the_file_is_gone(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        inspect_file(agents, "/code/app/a.rs", cx);
        app_state
            .fs
            .remove_file(Path::new("/code/app/a.rs"), Default::default())
            .await
            .expect("the file is there");
        cx.run_until_parked();

        click(agents.into(), "inspector-open-in-flint", cx);
        dismiss_missing(agents, "This file does not exist.", "/code/app/a.rs", cx);
        assert_eq!(open_file(code_window, cx), None);
    }

    #[gpui::test]
    async fn opening_the_folder_of_a_session_says_that_it_is_gone(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/worktree", json!({"b.rs": "b\n"}))
            .await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/worktree", Harness::KiroCli, cx);
        app_state
            .fs
            .remove_dir(
                Path::new("/code/worktree"),
                fs::RemoveOptions {
                    recursive: true,
                    ..Default::default()
                },
            )
            .await
            .expect("the folder is there");
        cx.run_until_parked();

        click(agents.into(), "open-session-folder", cx);
        dismiss_missing(agents, "This folder does not exist.", "/code/worktree", cx);
        press(agents.into(), "cmd-shift-o", cx);
        dismiss_missing(agents, "This folder does not exist.", "/code/worktree", cx);
        assert_eq!(open_folders(code_window, cx), [PathBuf::from("/code/app")]);
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn files_open_in_the_editor_the_user_came_from(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window: app_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree(
                "/code",
                json!({"lib": {"lib.rs": ""}, "elsewhere": {"notes.rs": "", "more.rs": ""}}),
            )
            .await;
        let lib_window = open_code_window(&app_state, "/code/lib", cx).await;
        press(lib_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/elsewhere", Harness::KiroCli, cx);
        inspect_file(agents, "/code/elsewhere/notes.rs", cx);

        click(agents.into(), "inspector-open-in-flint", cx);
        assert_shown(lib_window, cx);
        assert_eq!(
            open_file(lib_window, cx),
            Some(PathBuf::from("/code/elsewhere/notes.rs"))
        );
        assert_eq!(open_file(app_window, cx), None);

        // Clicking through other windows does not change where the user came from.
        click_window(app_window, cx);
        click_window(agents.into(), cx);
        inspect_file(agents, "/code/elsewhere/more.rs", cx);
        click(agents.into(), "inspector-open-in-flint", cx);
        assert_shown(lib_window, cx);
        assert_eq!(
            open_file(lib_window, cx),
            Some(PathBuf::from("/code/elsewhere/more.rs"))
        );
        assert_eq!(open_file(app_window, cx), None);
    }

    #[gpui::test]
    async fn a_settings_command_opens_its_file_in_the_editor(cx: &mut TestAppContext) {
        let Setup { code_window, .. } =
            setup_with_files(json!({"a.rs": "", "CLAUDE.md": "# Rules\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::ClaudeCode, cx);

        type_text(agents.into(), "/memory ", cx);
        press(agents.into(), "enter", cx);
        assert_shown(code_window, cx);
        assert_eq!(
            open_file(code_window, cx),
            Some(PathBuf::from("/code/app/CLAUDE.md"))
        );
    }

    #[gpui::test]
    async fn files_an_agent_opens_change_nothing_on_screen(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        cx.take_activations();
        let open_from_agent = |path: &str, cx: &mut TestAppContext| {
            let thread = read(agents, cx, |this, _| {
                this.active_session()
                    .expect("a session is active")
                    .thread
                    .clone()
            });
            thread.update(cx, |thread, cx| {
                thread.request_kiro_file(PathBuf::from(path));
                cx.notify();
            });
            cx.run_until_parked();
        };

        open_from_agent("/code/app/a.rs", cx);
        assert_eq!(
            open_file(code_window, cx),
            Some(PathBuf::from("/code/app/a.rs"))
        );
        assert_shown(agents.into(), cx);
        assert_eq!(cx.take_activations(), []);
        type_text(agents.into(), "still here", cx);
        assert_eq!(composer_text(agents, cx), "still here");

        code_window
            .update(cx, |_, window, _| window.remove_window())
            .expect("the code window is open");
        cx.run_until_parked();
        open_from_agent("/code/app/a.rs", cx);
        assert_shown(agents.into(), cx);
        let [_, new_window] = cx.window_stack()[..] else {
            panic!("a new editor waits in the place of the agents window");
        };
        assert!(!cx.is_window_on_screen(new_window));
        assert_eq!(
            open_file(new_window, cx),
            Some(PathBuf::from("/code/app/a.rs"))
        );
        assert_eq!(cx.take_activations(), []);
    }

    #[gpui::test]
    async fn returning_to_the_agents_while_a_project_loads_keeps_them_in_front(
        cx: &mut TestAppContext,
    ) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/worktree", json!({"b.rs": "b\n"}))
            .await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let agents_handle: AnyWindowHandle = agents.into();
        agents
            .update(cx, |this, _, cx| {
                this.select_folder(PathBuf::from("/code/worktree"), cx)
            })
            .expect("the agents window is open");
        cx.run_until_parked();

        // `press` would run until the project is loaded.
        agents_handle
            .update(cx, |_, window, cx| {
                open_in_editor::show_in_editor(PathBuf::from("/code/worktree"), window, cx)
            })
            .expect("the agents window is open");
        while cx.window_stack().first() != Some(&code_window) {
            assert!(cx.executor().tick(), "the editor comes forward");
        }
        assert_eq!(
            open_folders(code_window, cx),
            [PathBuf::from("/code/app")],
            "the editor comes forward before the project is loaded"
        );
        agents_handle
            .update(cx, |_, window, _| window.activate_window())
            .expect("the agents window is open");
        cx.run_until_parked();

        assert_eq!(
            open_folders(code_window, cx),
            [PathBuf::from("/code/worktree")],
            "the project was still loading"
        );
        assert_shown(agents_handle, cx);
    }

    #[gpui::test]
    async fn a_broken_file_an_agent_opens_is_reported_in_the_session(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_file("/code/app/broken.bin", vec![0; 64])
            .await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/app", Harness::KiroCli, cx);
        let thread = read(agents, cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        });
        thread.update(cx, |thread, cx| {
            thread.request_kiro_file(PathBuf::from("/code/app/broken.bin"));
            cx.notify();
        });
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            let Some(thread::ThreadEntry::Notice { text, is_error }) = thread.entries.last() else {
                panic!("the last entry is a notice");
            };
            assert!(text.starts_with("Could not open the file: "), "{text}");
            assert!(is_error);
        });
        assert_shown(agents.into(), cx);
    }

    #[gpui::test]
    async fn a_project_that_does_not_open_is_reported_in_the_agents_window(
        cx: &mut TestAppContext,
    ) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/worktree", json!({"b.rs": "b\n"}))
            .await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        start_session_in(agents, "/code/worktree", Harness::KiroCli, cx);
        // A hidden agents window without a working agent closes together with the editor.
        type_text(agents.into(), "long task", cx);
        press(agents.into(), "enter", cx);

        agents
            .update(cx, |_, window, cx| {
                window.dispatch_action(Box::new(OpenSessionFolder), cx)
            })
            .expect("the agents window is open");
        while cx.window_stack().first() != Some(&code_window) {
            assert!(cx.executor().tick(), "the editor comes forward");
        }
        code_window
            .update(cx, |_, window, _| window.remove_window())
            .expect("the code window is open");
        cx.run_until_parked();

        let visual = VisualTestContext::from_window(agents.into(), cx);
        let (message, detail) = visual.pending_prompt().expect("the failure is reported");
        assert_eq!(message, "Could not open /code/worktree in the editor");
        assert!(!detail.is_empty());
        visual.simulate_prompt_answer("OK");
        cx.run_until_parked();
        assert_eq!(cx.window_stack(), [agents.into()]);
    }

    #[gpui::test]
    async fn the_menu_command_returns_to_the_code_from_the_agents(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        // The Agents item of the app menu dispatches to the active window
        // instead of going through a key binding.
        cx.update(|cx| cx.dispatch_action(&ToggleAgentsWindow));
        cx.run_until_parked();
        let agents = agents_window(cx);
        assert_eq!(active_window(cx), Some(agents.into()));

        cx.update(|cx| cx.dispatch_action(&ToggleAgentsWindow));
        cx.run_until_parked();
        assert_eq!(active_window(cx), Some(code_window));

        cx.update(|cx| cx.dispatch_action(&ToggleAgentsWindow));
        cx.run_until_parked();
        agents
            .update(cx, |_, window, cx| window.blur(cx))
            .expect("the agents window is open");
        cx.run_until_parked();
        cx.update(|cx| cx.dispatch_action(&ToggleAgentsWindow));
        cx.run_until_parked();
        assert_eq!(
            active_window(cx),
            Some(code_window),
            "the menu goes back even when nothing in the agents window has focus"
        );
    }

    #[gpui::test]
    async fn cmd_i_returns_to_the_code_window_it_came_from(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window: app_window,
            ..
        } = setup(cx).await;
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/lib", json!({"lib.rs": ""}))
            .await;
        let lib_window = open_code_window(&app_state, "/code/lib", cx).await;
        assert_eq!(active_window(cx), Some(lib_window));

        press(lib_window, "cmd-i", cx);
        let agents = agents_window(cx);
        assert_eq!(active_window(cx), Some(agents.into()));
        press(agents.into(), "cmd-i", cx);
        assert_eq!(
            active_window(cx),
            Some(lib_window),
            "the window that opened the agents, not the first code window"
        );

        click_window(app_window, cx);
        press(app_window, "cmd-i", cx);
        assert_eq!(active_window(cx), Some(agents.into()));
        click_window(lib_window, cx);
        click_window(agents.into(), cx);
        press(agents.into(), "cmd-i", cx);
        assert_eq!(
            active_window(cx),
            Some(app_window),
            "the window that last toggled to the agents"
        );

        press(app_window, "cmd-i", cx);
        app_window
            .update(cx, |_, window, _| window.remove_window())
            .expect("the code window is open");
        cx.run_until_parked();
        click_window(agents.into(), cx);
        press(agents.into(), "cmd-i", cx);
        assert_eq!(
            active_window(cx),
            Some(lib_window),
            "another code window when the one it came from closed"
        );
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn cmd_i_round_trips_again_and_again(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        install_kiro(agents, cx);
        for round in 0..6 {
            assert_cmd_i_round_trip(agents, code_window, &format!("round {round}"), cx);
            if round == 2 {
                // Coming back to the window looks for harnesses again.
                install_kiro(agents, cx);
                type_text(agents.into(), "quick fix", cx);
                press(agents.into(), "cmd-enter", cx);
            }
            if round == 4 {
                press(agents.into(), "cmd-n", cx);
            }
        }
        assert_eq!(read(agents, cx, |this, _| this.sessions.len()), 1);
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn the_checkout_menu_starts_a_session_in_a_new_worktree(cx: &mut TestAppContext) {
        let Setup {
            code_window,
            launcher,
            ..
        } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        assert!(read(agents, cx, |this, _| this.checkouts.is_repository));

        show_menu(agents, |this| this.checkout_menu.clone(), cx);
        cx.run_until_parked();
        assert!(
            agents
                .update(cx, |this, window, cx| this
                    .checkout_menu
                    .is_focused(window, cx))
                .expect("the agents window is open")
        );
        // The menu opens on "Work in the folder"; "New worktree" is next.
        press(window, "down", cx);
        press(window, "enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(this.checkout_mode, CheckoutMode::NewWorktree);
            assert!(!this.checkout_menu.is_deployed());
        });
        assert!(is_focused(agents, cx, |this, cx| this
            .worktree_form
            .as_ref()
            .expect("New worktree shows the form")
            .read(cx)
            .branch_name_editor()
            .focus_handle(cx)));

        type_text(window, "agent-one", cx);
        press(window, "cmd-enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(this.error, None);
            let session = this.active_session().expect("a session started");
            assert_eq!(session.branch.as_deref(), Some("agent-one"));
            assert_eq!(session.project.as_ref(), Path::new("/code/app"));
            assert_ne!(session.directory, PathBuf::from("/code/app"));
            assert_eq!(session_subtitle(session), "app · agent-one");
        });
        let (_, directory) = launcher.launched.lock()[0].clone();
        assert_eq!(directory, PathBuf::from("/code/worktrees/app/agent-one"));
    }

    fn worktree_form(
        agents: WindowHandle<AgentsWindow>,
        cx: &mut TestAppContext,
    ) -> Entity<NewWorktreeForm> {
        read(agents, cx, |this, _| {
            this.worktree_form
                .clone()
                .expect("New worktree shows the form")
        })
    }

    fn show_worktree_form(
        agents: WindowHandle<AgentsWindow>,
        cx: &mut TestAppContext,
    ) -> Entity<NewWorktreeForm> {
        agents
            .update(cx, |this, window, cx| {
                this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        worktree_form(agents, cx)
    }

    #[gpui::test]
    async fn the_checkout_chip_starts_a_session_on_an_existing_branch(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            launcher,
        } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        let fs = app_state.fs.as_fake();
        fs.insert_branches(
            Path::new("/code/app/.git"),
            &["main", "review", "origin/main"],
        );
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);

        let form = show_worktree_form(agents, cx);
        agents
            .update(cx, |_, window, cx| {
                form.update(cx, |form, cx| {
                    form.set_mode(
                        git_ui_core::worktree_dialog::BranchMode::Existing,
                        window,
                        cx,
                    )
                })
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.chosen().map(|entry| entry.name.to_string()),
                Some("review".to_string()),
                "main is checked out in the folder, so review is offered"
            );
        });

        // Enter in the branch list starts the session, like the Start button.
        press(window, "enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(this.error, None);
            let session = this.active_session().expect("a session started");
            assert_eq!(session.branch.as_deref(), Some("review"));
            assert_eq!(
                session.directory,
                PathBuf::from("/code/worktrees/app/review")
            );
            assert_eq!(session_subtitle(session), "app · review");
        });
        let (_, directory) = launcher.launched.lock()[0].clone();
        assert_eq!(directory, PathBuf::from("/code/worktrees/app/review"));
        let repository = fs
            .open_repo(Path::new("/code/app/.git"), None)
            .expect("the repository opens");
        let worktrees = repository.worktrees().await.expect("git lists worktrees");
        assert!(
            worktrees.iter().any(|worktree| {
                worktree.path == Path::new("/code/worktrees/app/review")
                    && worktree.ref_name.as_deref() == Some("refs/heads/review")
            }),
            "{worktrees:?}"
        );
    }

    #[gpui::test]
    async fn the_form_explains_what_is_missing_instead_of_starting(cx: &mut TestAppContext) {
        let Setup {
            code_window,
            launcher,
            ..
        } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        show_worktree_form(agents, cx);

        press(window, "cmd-enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(
                this.error.as_deref(),
                Some("Specify name for the new branch")
            );
            assert!(this.sessions.is_empty());
        });
        type_text(window, "HEAD", cx);
        press(window, "cmd-enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(this.error.as_deref(), Some("HEAD is a reserved keyword"));
        });
        assert!(launcher.launched.lock().is_empty());
    }

    #[gpui::test]
    async fn the_worktree_form_knows_the_worktree_its_last_session_made(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        app_state
            .fs
            .as_fake()
            .insert_branches(Path::new("/code/app/.git"), &["main"]);
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        let form = show_worktree_form(agents, cx);
        type_text(window, "agent-one", cx);
        press(window, "cmd-enter", cx);
        assert_eq!(read(agents, cx, |this, _| this.sessions.len()), 1);

        press(window, "cmd-n", cx);
        form.read_with(cx, |form, cx| {
            let refs = form.loaded_refs().expect("the branches are loaded");
            assert!(
                refs.entries(git_ui_core::worktree_dialog::BranchMode::Existing)
                    .iter()
                    .any(|entry| entry.name.as_ref() == "agent-one"
                        && entry.checked_out_at
                            == Some(PathBuf::from("/code/worktrees/app/agent-one"))),
                "the branch the session made is listed as checked out in its worktree"
            );
            assert_eq!(
                form.branch_name_editor().read(cx).text(cx),
                "",
                "the next worktree gets a name of its own"
            );
        });

        show_worktree_form(agents, cx);
        type_text(window, "agent-one", cx);
        press(window, "cmd-enter", cx);
        read(agents, cx, |this, _| {
            assert_eq!(this.sessions.len(), 1);
            assert_eq!(
                this.error.as_deref(),
                Some("Branch agent-one already exists; choose Existing Branch to check it out")
            );
        });
    }

    #[gpui::test]
    async fn cmd_i_reopens_a_closed_agents_window(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        agents
            .update(cx, |_, window, _| window.remove_window())
            .expect("the agents window is open");
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);
        click_window(code_window, cx);
        press(code_window, "cmd-i", cx);
        let reopened = agents_window(cx);
        assert_ne!(reopened, agents, "the closed window is replaced");
        assert_eq!(active_window(cx), Some(reopened.into()));
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        press(reopened.into(), "cmd-i", cx);
        assert_eq!(active_window(cx), Some(code_window));
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn cmd_i_preserves_the_composer_draft_session_and_panel(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        let window: AnyWindowHandle = agents.into();
        install_kiro(agents, cx);
        type_text(window, "quick fix", cx);
        press(window, "cmd-enter", cx);
        let session_id = read(agents, cx, |this, _| {
            this.active_session.expect("a session is active")
        });
        let view = read(agents, cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .view
                .clone()
        });
        view.update(cx, |view, cx| {
            view.review_open = true;
            cx.notify();
        });
        type_text(window, "draft message", cx);
        assert_eq!(composer_text(agents, cx), "draft message");
        let composer_focused = |cx: &mut TestAppContext| {
            is_focused(agents, cx, |this, cx| {
                this.active_session()
                    .expect("a session is active")
                    .view
                    .read(cx)
                    .composer()
                    .focus_handle(cx)
            })
        };
        assert!(composer_focused(cx));

        assert_cmd_i_round_trip(agents, code_window, "a session draft", cx);
        read(agents, cx, |this, cx| {
            assert_eq!(this.active_session, Some(session_id));
            assert!(
                this.active_session()
                    .expect("a session is active")
                    .view
                    .read(cx)
                    .review_open
            );
        });
        assert_eq!(composer_text(agents, cx), "draft message");
        assert!(composer_focused(cx));
    }

    #[gpui::test]
    async fn cmd_i_preserves_the_start_draft_worktree_form_and_model_picker(
        cx: &mut TestAppContext,
    ) {
        let Setup { code_window, .. } =
            setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        install_kiro(agents, cx);
        type_text(agents.into(), "start draft", cx);
        agents
            .update(cx, |this, window, cx| {
                this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        let form = worktree_form(agents, cx);
        type_text(agents.into(), "feature-x", cx);
        assert_eq!(
            read(agents, cx, |this, cx| {
                this.prompt_editor.read(cx).text(cx)
            }),
            "start draft"
        );
        assert!(is_focused(agents, cx, |this, cx| this
            .worktree_form
            .as_ref()
            .expect("the worktree form is shown")
            .read(cx)
            .branch_name_editor()
            .focus_handle(cx)));
        let branch_focused = |cx: &mut TestAppContext| {
            is_focused(agents, cx, |this, cx| {
                this.worktree_form
                    .as_ref()
                    .expect("the worktree form is shown")
                    .read(cx)
                    .branch_name_editor()
                    .focus_handle(cx)
            })
        };

        assert_cmd_i_round_trip(agents, code_window, "the worktree form filled in", cx);
        read(agents, cx, |this, cx| {
            assert_eq!(this.checkout_mode, CheckoutMode::NewWorktree);
            assert_eq!(
                form.read(cx).branch_name_editor().read(cx).text(cx),
                "feature-x"
            );
            assert_eq!(
                this.prompt_editor.read(cx).text(cx),
                "start draft",
                "the start page draft survives"
            );
        });
        assert!(branch_focused(cx), "the worktree field keeps focus");

        agents
            .update(cx, |this, window, cx| {
                this.set_checkout_mode(CheckoutMode::Local, None, window, cx);
                window.focus(&this.prompt_editor.focus_handle(cx), cx);
            })
            .expect("the agents window is open");
        cx.run_until_parked();
        show_menu(agents, |this| this.model_menu.clone(), cx);
        assert!(read(agents, cx, |this, _| this.model_menu.is_deployed()));
        assert!(
            agents
                .update(cx, |this, window, cx| this
                    .model_menu
                    .is_focused(window, cx))
                .expect("the agents window is open")
        );
        assert_cmd_i_round_trip(agents, code_window, "the model picker open", cx);
        assert!(
            read(agents, cx, |this, _| this.model_menu.is_deployed()),
            "the model picker stays open"
        );
        assert!(
            agents
                .update(cx, |this, window, cx| this
                    .model_menu
                    .is_focused(window, cx))
                .expect("the agents window is open")
        );
        assert_eq!(
            read(agents, cx, |this, cx| {
                this.prompt_editor.read(cx).text(cx)
            }),
            "start draft"
        );
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn cmd_i_does_not_reload_checkouts_when_the_folder_is_unchanged(cx: &mut TestAppContext) {
        let Setup {
            app_state,
            code_window,
            ..
        } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        cx.run_until_parked();
        let before = app_state.fs.as_fake().metadata_call_count();
        assert_cmd_i_round_trip(agents, code_window, "the same folder", cx);
        assert_eq!(
            app_state.fs.as_fake().metadata_call_count(),
            before,
            "toggling does not reload the folder's checkouts"
        );
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn repeated_cmd_i_round_trips_keep_the_window_count(cx: &mut TestAppContext) {
        let Setup { code_window, .. } = setup(cx).await;
        press(code_window, "cmd-i", cx);
        let agents = agents_window(cx);
        install_kiro(agents, cx);
        type_text(agents.into(), "start draft", cx);
        for round in 0..12 {
            assert_cmd_i_round_trip(agents, code_window, &format!("round {round}"), cx);
            assert_eq!(active_window(cx), Some(agents.into()));
            assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        }
        assert_eq!(
            read(agents, cx, |this, cx| this.prompt_editor.read(cx).text(cx)),
            "start draft"
        );
    }
}

pub(crate) mod shell {
    use gpui::{Modifiers, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::sidebar::tests::TestWindow;

    pub(crate) fn install_every_harness(window: &mut TestWindow) {
        window.view.update(&mut window.cx, |this, cx| {
            this.installed = Harness::ALL
                .iter()
                .map(|harness| {
                    let command = AgentCommand {
                        program: PathBuf::from("/bin").join(harness.program()),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    };
                    (*harness, Some(command))
                })
                .collect();
            this.harnesses_detected = true;
            cx.notify();
        });
        window.draw();
    }

    fn active_thread_entries(window: &TestWindow) -> usize {
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            session.thread.read(cx).entries.len()
        })
    }

    #[gpui::test]
    async fn a_click_on_a_harness_chooses_and_remembers_it(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        for harness in Harness::ALL {
            window.click(&format!("harness-pill-{}", harness.program()));
            assert_eq!(
                window
                    .view
                    .read_with(&window.cx, |this, _| this.selected_harness),
                harness
            );
            assert_eq!(
                window.stored(LAST_HARNESS_KEY).as_deref(),
                Some(harness.program())
            );
        }
    }

    #[gpui::test]
    async fn the_whole_harness_pill_and_start_circle_take_clicks(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        for harness in [Harness::ClaudeCode, Harness::Omp] {
            window.draw();
            let pill = window.expect_bounds(&format!("harness-pill-{}", harness.program()));
            let edge = gpui::point(pill.left() + px(2.), pill.center().y);
            window.cx.simulate_click(edge, Modifiers::none());
            window.draw();
            assert_eq!(
                window
                    .view
                    .read_with(&window.cx, |this, _| this.selected_harness),
                harness
            );
        }
        window.type_text_in_prompt("fix the build");
        let circle = window.expect_bounds("start-agent-session");
        let edge = gpui::point(circle.left() + px(3.), circle.center().y);
        window.cx.simulate_click(edge, Modifiers::none());
        window.draw();
        window.view.read_with(&window.cx, |this, _| {
            assert!(this.active_session().is_some(), "the session started");
        });
    }

    #[gpui::test]
    async fn a_click_on_start_sends_the_task_to_the_chosen_harness(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        window.click("harness-pill-omp");
        window.type_text_in_prompt("fix the build");
        window.click("start-agent-session");
        window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            assert_eq!(session.harness, Harness::Omp);
            assert_eq!(session.project.as_ref(), Path::new("/code/app"));
            assert_eq!(session.thread.read(cx).title.as_ref(), "fix the build");
            assert_eq!(
                this.prompt_editor.read(cx).text(cx),
                "",
                "the next session starts empty"
            );
        });
        assert_eq!(window.launcher.agents.lock().len(), 1);
    }

    #[gpui::test]
    async fn the_folder_menu_changes_and_adds_folders(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        window.view.update(&mut window.cx, |this, cx| {
            this.add_folders(
                vec![PathBuf::from("/code/app"), PathBuf::from("/code/web")],
                cx,
            )
        });
        let folder = |window: &TestWindow| {
            window
                .view
                .read_with(&window.cx, |this, _| this.selected_folder.clone())
        };
        window.hover("agent-folder");
        window.cx.executor().advance_clock(Duration::from_secs(1));
        window.draw();
        assert!(window.bounds("SURFACE-Tooltip").is_some());
        window.click("agent-folder");
        window.cx.executor().advance_clock(Duration::from_secs(1));
        window.draw();
        assert_eq!(
            window.bounds("SURFACE-Tooltip"),
            None,
            "the open menu is not covered by the tooltip of its button"
        );
        window.click("MENU_ITEM-/code/web");
        assert_eq!(folder(&window), Some(PathBuf::from("/code/web")));

        window.click("agent-folder");
        window.click("MENU_ITEM-Choose Folder…");
        window.cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files && !options.multiple);
            Some(vec![PathBuf::from("/code/new")])
        });
        window.cx.run_until_parked();
        assert_eq!(folder(&window), Some(PathBuf::from("/code/new")));
        window.view.read_with(&window.cx, |this, _| {
            assert!(this.folders.contains(&PathBuf::from("/code/new")));
        });
    }

    #[gpui::test]
    async fn choosing_a_folder_answers_the_error_that_asked_for_one(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        window.view.update(&mut window.cx, |this, cx| {
            this.selected_folder = None;
            cx.notify();
        });
        window.click("start-agent-session");
        window.expect_bounds("start-session-error");

        window.click("agent-folder");
        window.click("MENU_ITEM-/code/app");
        assert_eq!(window.bounds("start-session-error"), None);
        assert_eq!(window.active(), None, "Start is pressed again to start");
    }

    #[gpui::test]
    async fn the_checkout_menu_changes_where_the_agent_works(cx: &mut TestAppContext) {
        let app_state = window::init(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({".git": {}, "a.rs": "a\n"}))
            .await;
        let mut window = TestWindow::open(app_state, cx);
        let mode = |window: &TestWindow| {
            window
                .view
                .read_with(&window.cx, |this, _| this.checkout_mode)
        };
        window.click("agent-checkout");
        window.click("MENU_ITEM-New worktree");
        assert_eq!(mode(&window), CheckoutMode::NewWorktree);
        assert!(window.bounds("agent-new-worktree").is_some());
        window.click("agent-checkout");
        window.click("MENU_ITEM-Work in the folder");
        assert_eq!(mode(&window), CheckoutMode::Local);
        assert!(window.bounds("agent-new-worktree").is_none());
    }

    #[gpui::test]
    async fn a_worktree_chosen_for_one_folder_is_not_kept_for_another(cx: &mut TestAppContext) {
        let app_state = window::init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": "a\n"}))
            .await;
        fs.insert_tree("/code/lib", json!({".git": {}, "lib.rs": "a\n"}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        fs.insert_branches(Path::new("/code/lib/.git"), &["trunk"]);
        let mut window = TestWindow::open(app_state.clone(), cx);
        window.view.update_in(&mut window.cx, |this, window, cx| {
            this.set_checkout_mode(
                CheckoutMode::ExistingWorktree,
                Some(PathBuf::from("/code/app")),
                window,
                cx,
            );
            this.select_folder(PathBuf::from("/code/lib"), cx);
        });
        window.cx.run_until_parked();
        window.view.read_with(&window.cx, |this, _| {
            assert_eq!(this.checkout_mode, CheckoutMode::Local);
            assert_eq!(this.selected_worktree, None);
        });
    }

    #[gpui::test]
    async fn a_focused_harness_button_shows_a_ring_not_the_selection_fill(cx: &mut TestAppContext) {
        use theme::ActiveTheme as _;

        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        window.view.update(&mut window.cx, |this, cx| {
            this.select_harness(Harness::KiroCli, cx);
        });
        window.view.update_in(&mut window.cx, |this, window, cx| {
            window.focus(&this.prompt_editor.focus_handle(cx), cx);
        });
        window.draw();
        window.press("tab");
        window.press("tab");
        let bounds = window.expect_bounds("harness-pill-omp");
        let center = bounds.center();
        let (quads, scale_factor, focus_color, hover_color) = window.cx.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                window.painted_quads(),
                window.scale_factor(),
                colors.border_focused,
                colors.ghost_element_hover,
            )
        });
        let contains = |bounds: &gpui::Bounds<gpui::ScaledPixels>| {
            let left = bounds.origin.x.as_f32();
            let top = bounds.origin.y.as_f32();
            let right = left + bounds.size.width.as_f32();
            let bottom = top + bounds.size.height.as_f32();
            let x = center.x.as_f32() * scale_factor;
            let y = center.y.as_f32() * scale_factor;
            left <= x && x <= right && top <= y && y <= bottom
        };
        assert!(
            quads
                .iter()
                .any(|quad| quad.border_color == focus_color && contains(&quad.bounds)),
            "focus draws a ring around the harness button"
        );
        assert!(
            !quads.iter().any(|quad| {
                quad.background.as_solid() == Some(hover_color) && contains(&quad.bounds)
            }),
            "focus does not fill the harness button like a selection"
        );
    }

    #[gpui::test]
    async fn existing_worktrees_leave_out_the_folder(cx: &mut TestAppContext) {
        let app_state = window::init(cx);
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_tree("/code/trees/topic", json!({"a.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        fs.add_linked_worktree_for_repo(
            Path::new("/code/app/.git"),
            true,
            git::repository::Worktree {
                path: PathBuf::from("/code/trees/topic"),
                ref_name: Some("refs/heads/topic".into()),
                sha: "deadbeef".into(),
                is_main: false,
                is_bare: false,
            },
        )
        .await;
        let mut window = TestWindow::open(app_state.clone(), cx);
        window.draw();
        window.click("agent-checkout");
        window.draw();
        let items = window.cx.debug_bounds_with_prefix("MENU_ITEM-");
        let labels = items
            .iter()
            .map(|(label, _)| label.as_str().to_string())
            .collect::<Vec<_>>();
        assert!(
            labels
                .iter()
                .any(|label| label.contains("/code/trees/topic")),
            "the other worktree is listed: {labels:?}"
        );
        assert!(
            !labels.iter().any(|label| label.contains("/code/app")),
            "the folder itself is not listed as an existing worktree: {labels:?}"
        );
    }

    #[gpui::test]
    async fn cmd_enter_starts_only_from_the_start_page_itself(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        let sessions = |window: &TestWindow| {
            window
                .view
                .read_with(&window.cx, |this, _| this.sessions.len())
        };
        window.type_text_in_prompt("a task");

        for menu in ["start-page-model-picker", "agent-folder"] {
            window.click(menu);
            // An opened menu takes the focus with one of the next frames.
            for _ in 0..8 {
                window
                    .cx
                    .update(|window, cx| window.simulate_next_frame(cx));
                window.draw();
            }
            window.view.update_in(&mut window.cx, |this, window, cx| {
                assert!(
                    this.model_menu.is_focused(window, cx)
                        || this.folder_menu.is_focused(window, cx),
                    "{menu} is open"
                );
            });
            window.press("cmd-enter");
            assert_eq!(
                sessions(&window),
                0,
                "{menu} keeps the key for its own list"
            );
            window.press("escape");
        }

        window.view.update_in(&mut window.cx, |this, window, cx| {
            window.focus(&this.prompt_editor.focus_handle(cx), cx)
        });
        window.press("cmd-enter");
        assert_eq!(sessions(&window), 1);
    }

    #[gpui::test]
    async fn the_session_keys_work_from_the_changes(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        let app_state = window.app_state.clone();
        window
            .cx
            .update(|_, cx| AppState::set_global(app_state, cx));
        let first = window.add("/code/app", "one");
        let second = window.add("/code/app", "two");
        window.launcher.agent().update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": "/code/app/main.rs", "oldText": "a\n", "newText": "b\n"}]}),
        );
        window.press("cmd-shift-r");

        for keys in ["cmd-}", "cmd-{"] {
            window.view.update_in(&mut window.cx, |this, window, cx| {
                this.activate_session(Some(second), window, cx);
                let session = this.active_session().expect("a session is shown");
                let changes = session.view.read(cx).review_panel().cloned();
                let changes = changes.expect("the changes are shown");
                window.focus(&changes.focus_handle(cx), cx);
            });
            window.draw();
            assert!(window.bounds("agents-inspector").is_some());
            window.press(keys);
            assert_eq!(window.active(), Some(first), "{keys}");
        }
    }

    #[gpui::test]
    async fn cmd_f_finds_in_a_session_and_filters_the_sessions_elsewhere(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        let session = window.add("/code/app", "one");
        window.draw();

        window.press("cmd-f");
        assert!(!window.filter_is_focused(), "from the message field");
        window.expect_bounds("thread-find");
        window.press("cmd-alt-;");
        assert!(window.filter_is_focused());
        window.press("cmd-f");
        assert!(window.filter_is_focused(), "from the search itself");
        window.press("escape cmd-f");
        assert!(window.filter_is_focused(), "from the list of sessions");

        window.press("cmd-shift-h");
        window.press("cmd-f");
        assert!(window.history_filter_is_focused(), "from the history");
        window.press("cmd-shift-h cmd-n");
        assert_eq!(window.active(), None);
        window.press("cmd-f");
        assert!(window.filter_is_focused(), "from the start page");
        assert_eq!(window.bounds("thread-find"), None);

        window.click(&format!("agent-session-row-{session}"));
        assert_eq!(window.active(), Some(session));
        window.click("thread-timeline");
        window.press("cmd-f");
        assert!(!window.filter_is_focused(), "from the conversation");
        window.expect_bounds("thread-find");
    }

    #[gpui::test]
    async fn the_window_keys_work_from_every_editor(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        let first = window.add("/code/app", "one");
        let second = window.add("/code/app", "two");

        window.press("cmd-}");
        assert_eq!(window.active(), Some(first), "from a session's composer");
        window.press("cmd-alt-;");
        assert!(window.filter_is_focused());
        window.press("cmd-{");
        assert_eq!(window.active(), Some(second), "from the search");

        window.press("cmd-alt-; cmd-n");
        assert_eq!(window.active(), None);
        window.press("cmd-f");
        assert!(window.filter_is_focused(), "from the start page's prompt");
        window.press("cmd-alt-j");
        assert_eq!(window.bounds("agents-window-sidebar"), None);
        window.press("cmd-alt-j");
        assert!(window.bounds("agents-window-sidebar").is_some());
        window.press("cmd-f cmd-}");
        assert_eq!(window.active(), Some(second));

        let session = window
            .view
            .read_with(&window.cx, |this, _| {
                this.active_session().map(|session| session.view.clone())
            })
            .expect("a session is shown");
        window.press("cmd-shift-r");
        assert!(session.read_with(&window.cx, |view, _| view.review_open));
        window.press("cmd-alt-; cmd-shift-r");
        assert!(!session.read_with(&window.cx, |view, _| view.review_open));

        window.press("cmd-.");
        let agent = window.launcher.agents.lock()[1].clone();
        assert!(
            agent
                .received
                .lock()
                .iter()
                .any(|message| message["method"] == "session/cancel"),
            "Stop reaches the shown session from the search"
        );

        window.press("cmd-w");
        let (question, _) = window.cx.pending_prompt().expect("closing asks first");
        assert_eq!(question, "Stop “two”?");
        window.cx.simulate_prompt_answer("Cancel");
        window.cx.run_until_parked();
        assert_eq!(window.active(), Some(second), "Cancel keeps the session");
        window.click("CLOSE_BUTTON-close-session");
        window.cx.simulate_prompt_answer("Stop Agent");
        window.cx.run_until_parked();
        assert_eq!(window.active(), Some(first));
    }

    fn has_focus_ring(window: &mut TestWindow, selector: &str) -> bool {
        use theme::ActiveTheme as _;

        let bounds = window.expect_bounds(selector);
        let (quads, scale_factor, focus_color) = window.cx.update(|window, cx| {
            (
                window.painted_quads(),
                window.scale_factor(),
                cx.theme().colors().border_focused,
            )
        });
        let center = bounds.center();
        let x = center.x.as_f32() * scale_factor;
        let y = center.y.as_f32() * scale_factor;
        let widest_ring = (bounds.size.width.as_f32() + 4.) * scale_factor + 1.;
        quads.iter().any(|quad| {
            let left = quad.bounds.origin.x.as_f32();
            let top = quad.bounds.origin.y.as_f32();
            let width = quad.bounds.size.width.as_f32();
            let height = quad.bounds.size.height.as_f32();
            quad.border_color == focus_color
                && width <= widest_ring
                && left <= x
                && x <= left + width
                && top <= y
                && y <= top + height
        })
    }

    #[gpui::test]
    async fn start_page_buttons_show_a_ring_for_keyboard_focus_only(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        window.view.update_in(&mut window.cx, |this, window, cx| {
            window.focus(&this.prompt_editor.focus_handle(cx), cx);
        });
        window.draw();

        for _ in 0..=Harness::ALL.len() {
            window.press("tab");
        }
        assert!(has_focus_ring(&mut window, "start-agent-session"));
        assert!(!has_focus_ring(&mut window, "start-page-model-picker"));

        window.press("tab");
        assert!(has_focus_ring(&mut window, "start-page-mode-picker"));
        assert!(!has_focus_ring(&mut window, "start-agent-session"));

        window.press("tab");
        assert!(has_focus_ring(&mut window, "start-page-model-picker"));
        assert!(!has_focus_ring(&mut window, "start-page-mode-picker"));

        window.click("start-page-model-picker");
        assert!(!has_focus_ring(&mut window, "start-page-model-picker"));
    }

    #[gpui::test]
    async fn cmd_shift_o_opens_the_session_folder(cx: &mut TestAppContext) {
        let app_state = window::init(cx);
        cx.update(|cx| AppState::set_global(app_state.clone(), cx));
        app_state
            .fs
            .as_fake()
            .insert_tree("/code/app", json!({"a.rs": "a\n"}))
            .await;
        let mut window = TestWindow::open(app_state, cx);
        window.add("/code/app", "one");
        for open in [
            |window: &mut TestWindow| window.press("cmd-shift-o"),
            |window: &mut TestWindow| window.click("open-session-folder"),
        ] {
            open(&mut window);
            let opened = window.cx.update(|_, cx| {
                cx.windows()
                    .into_iter()
                    .filter_map(|handle| handle.downcast::<MultiWorkspace>())
                    .collect::<Vec<_>>()
            });
            let [opened] = opened.as_slice() else {
                panic!("one code window shows the folder, not {}", opened.len());
            };
            opened
                .update(&mut window.cx, |multi_workspace, _, cx| {
                    let workspace = multi_workspace.workspace().read(cx);
                    let folders = workspace
                        .visible_worktrees(cx)
                        .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                        .collect::<Vec<_>>();
                    assert_eq!(folders, [PathBuf::from("/code/app")]);
                })
                .expect("the code window is open");
        }
    }

    #[gpui::test]
    async fn a_failed_session_starts_again(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        let failed = window.add("/code/app", "one");
        window.view.update(&mut window.cx, |this, cx| {
            let session = this.active_session().expect("the session is shown");
            session.thread.update(cx, |thread, cx| {
                thread.status = ThreadStatus::Failed("the agent went away".into());
                cx.emit(ThreadEvent::StatusChanged);
                cx.notify();
            });
        });
        window.draw();
        window.cx.dispatch_action(RetrySession);
        window.draw();
        let retried = window.active().expect("the new session is shown");
        assert_eq!(retried, failed, "it stays the same session");
        assert_eq!(window.rows(), ["app", "  one"]);
        assert_eq!(window.launcher.agents.lock().len(), 2);
        assert_eq!(active_thread_entries(&window), 1, "the task is sent again");
    }

    #[gpui::test]
    async fn a_long_title_stays_in_the_title_row(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        window
            .cx
            .simulate_resize(gpui::size(gpui::px(1500.), gpui::px(800.)));
        for title in [
            "short",
            "a session title long enough to fill all the room that the title row gives it and more",
        ] {
            window.add_in("/code/app", "/trees/quiet-otter", Some("feature"), title);
            window.draw();
            let row = window.expect_bounds("agents-title-row");
            let header = window.expect_bounds("agents-session-header");
            assert!(row.contains(&header.origin) && row.contains(&header.bottom_right()));
            for selector in [
                "toggle-review",
                "browse-session-files",
                "open-session-folder",
                "CLOSE_BUTTON-close-session",
            ] {
                let action = window.expect_bounds(selector);
                assert!(
                    !header.intersects(&action),
                    "{selector} is not under the title"
                );
            }
        }
    }

    #[gpui::test]
    async fn a_narrow_window_keeps_every_shell_control_in_reach(cx: &mut TestAppContext) {
        let mut window = TestWindow::new(cx);
        install_every_harness(&mut window);
        window.add_in(
            "/code/app",
            "/trees/quiet-otter",
            Some("feature/a-branch-name-long-enough-to-crowd-the-title-row-all-by-itself"),
            "a session title long enough to push every control out of a narrow title row",
        );
        window
            .cx
            .simulate_resize(gpui::size(gpui::px(720.), gpui::px(440.)));
        window.draw();
        let title_row = window.expect_bounds("agents-title-row");
        let title = window.expect_bounds("agents-session-header");
        for selector in [
            "hide-agents-sidebar",
            "new-agent-session",
            "toggle-review",
            "browse-session-files",
            "open-session-folder",
            "CLOSE_BUTTON-close-session",
        ] {
            let bounds = window.expect_bounds(selector);
            assert!(
                title_row.contains(&bounds.origin) && title_row.contains(&bounds.bottom_right()),
                "{selector} at {bounds:?} is outside {title_row:?}"
            );
            assert!(
                !title.intersects(&bounds),
                "{selector} at {bounds:?} is under the title {title:?}"
            );
        }
        window.click("new-agent-session");
        let content = window.expect_bounds("agents-window-content");
        for selector in [
            "start-agent-session",
            "start-page-model-picker",
            "agent-folder",
        ] {
            let bounds = window.expect_bounds(selector);
            assert!(
                bounds.left() >= content.left() && bounds.right() <= content.right(),
                "{selector} at {bounds:?} is outside {content:?}"
            );
        }
        window
            .cx
            .simulate_mouse_move(content.center(), None, Modifiers::none());
    }
}

#[test]
fn missing_harness_message_names_harness_and_install_hint() {
    for harness in Harness::ALL {
        let message = missing_harness_message(harness).to_string();
        assert!(message.contains(harness.name()), "{message}");
        assert!(message.contains(harness.install_hint()), "{message}");
        assert!(message.contains("was not found on PATH"), "{message}");
    }
}

#[test]
fn folder_name_uses_last_path_component() {
    assert_eq!(folder_name(Path::new("/code/app")).as_ref(), "app");
    assert_eq!(folder_name(Path::new("/code/app/")).as_ref(), "app");
}

#[test]
fn folder_name_keeps_unicode_component() {
    assert_eq!(
        folder_name(Path::new("/код/приложение")).as_ref(),
        "приложение"
    );
}

#[test]
fn folder_name_falls_back_for_root_path() {
    assert_eq!(folder_name(Path::new("/")).as_ref(), "/");
}

#[test]
fn folder_name_handles_relative_path() {
    assert_eq!(folder_name(Path::new("src/app")).as_ref(), "app");
}

#[test]
fn worktree_label_shows_branch_and_path() {
    let worktree = WorktreeEntry {
        path: PathBuf::from("/code/app-feature"),
        branch: Some("feature-x".into()),
        is_main: false,
    };
    assert_eq!(
        worktree_label(&worktree).as_ref(),
        "feature-x — /code/app-feature"
    );
}

#[test]
fn worktree_label_says_detached_without_branch() {
    let worktree = WorktreeEntry {
        path: PathBuf::from("/code/app"),
        branch: None,
        is_main: true,
    };
    assert_eq!(worktree_label(&worktree).as_ref(), "detached — /code/app");
}

#[test]
fn worktree_label_keeps_unicode_paths() {
    let worktree = WorktreeEntry {
        path: PathBuf::from("/код/ветка"),
        branch: Some("ветка".into()),
        is_main: false,
    };
    assert_eq!(worktree_label(&worktree).as_ref(), "ветка — /код/ветка");
}

fn simple_tool() -> thread::ToolEntry {
    thread::ToolEntry {
        id: "t".into(),
        title: "Tool".into(),
        kind: agent_client_protocol_schema::v1::ToolKind::Other,
        status: agent_client_protocol_schema::v1::ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    }
}

#[test]
fn unanswered_prompt_is_none_for_empty_entries() {
    assert_eq!(unanswered_prompt(&[]), None);
}

#[test]
fn unanswered_prompt_returns_the_first_user_message() {
    let entries = [thread::ThreadEntry::User {
        text: "fix the build".into(),
    }];
    assert_eq!(
        unanswered_prompt(&entries).as_deref(),
        Some("fix the build")
    );
}

#[test]
fn unanswered_prompt_skips_leading_notices_for_the_user_message() {
    let entries = [
        thread::ThreadEntry::Notice {
            text: "starting".into(),
            is_error: false,
        },
        thread::ThreadEntry::User {
            text: "run tests".into(),
        },
    ];
    assert_eq!(unanswered_prompt(&entries).as_deref(), Some("run tests"));
}

#[test]
fn unanswered_prompt_needs_exactly_one_user_message() {
    let entries = [
        thread::ThreadEntry::User {
            text: "first".into(),
        },
        thread::ThreadEntry::User {
            text: "second".into(),
        },
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_tool_ran() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Tool(simple_tool()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_thought_streamed() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Thought {
            text: "thinking".into(),
            started: std::time::Instant::now(),
            duration: None,
        },
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_turn_ended() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::TurnEnd(thread::TurnStats::default()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_subagent_started() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Subagent("child".into()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_with_only_notices() {
    let entries = [thread::ThreadEntry::Notice {
        text: "error".into(),
        is_error: true,
    }];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn is_alive_reports_running_and_idle_sessions() {
    assert!(is_alive(&thread::ThreadStatus::Starting));
    assert!(is_alive(&thread::ThreadStatus::Idle));
    assert!(is_alive(&thread::ThreadStatus::NeedsApproval));
    assert!(is_alive(&thread::ThreadStatus::Working {
        since: std::time::Instant::now()
    }));
}

#[test]
fn is_alive_reports_failed_and_closed_sessions_dead() {
    assert!(!is_alive(&thread::ThreadStatus::Failed("boom".into())));
    assert!(!is_alive(&thread::ThreadStatus::Closed("bye".into())));
}
