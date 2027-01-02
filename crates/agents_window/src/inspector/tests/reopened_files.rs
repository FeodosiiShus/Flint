use super::*;

#[gpui::test]
async fn an_open_file_is_read_again_when_its_tab_is_clicked(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let file = path("b.txt");
    let shown = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx))
    };
    click_at(cx, "inspector-tree-b.txt");
    assert_eq!(shown(cx).as_deref(), Some("b"));

    fs.insert_file(&file, b"b\nmore\n".to_vec()).await;
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(shown(cx).as_deref(), Some("b\nmore\n"));

    fs.remove_file(&file, Default::default())
        .await
        .expect("the file is there");
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(
        shown(cx).as_deref(),
        Some("<failed: The file no longer exists.>")
    );

    fs.insert_file(&file, b"back\n".to_vec()).await;
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(shown(cx).as_deref(), Some("back\n"));
}

#[gpui::test]
async fn coming_back_to_the_window_shows_what_changed_on_disk(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");

    cx.deactivate_window();
    fs.insert_file(path("src/main.rs"), b"fn main() { run() }\n".to_vec())
        .await;
    fs.insert_file(path("src/run.rs"), b"fn run() {}\n".to_vec())
        .await;
    fs.remove_file(&path("A.md"), Default::default())
        .await
        .expect("the file is there");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() { run() }\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-run.rs");
    assert!(!has_bounds(cx, "inspector-tree-A.md"));
}

#[gpui::test]
async fn a_command_of_the_agent_refreshes_the_open_file_and_the_tree(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "run-1",
                        "title": "cargo fmt", "kind": "execute", "status": "in_progress"}),
                ),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher.clone(), cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");
    thread.update(cx, |thread, cx| thread.send("format".to_string(), cx));
    cx.run_until_parked();

    fs.insert_file(path("src/main.rs"), b"fn main() {\n}\n".to_vec())
        .await;
    fs.insert_file(path("src/made.rs"), b"".to_vec()).await;
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
            "status": "completed"}),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() {\n}\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-made.rs");
}

#[gpui::test]
async fn a_command_in_a_batch_with_another_entry_refreshes_the_open_file_and_the_tree(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher.clone(), cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");
    thread.update(cx, |thread, cx| thread.send("format".to_string(), cx));
    cx.run_until_parked();

    fs.insert_file(
        path("src/main.rs"),
        b"fn main() {\n    run();\n}\n".to_vec(),
    )
    .await;
    fs.insert_file(path("src/made.rs"), b"".to_vec()).await;
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1",
            "title": "cargo fmt", "kind": "execute", "status": "in_progress"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
            "status": "completed"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "formatted"}}),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() {\n    run();\n}\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-made.rs");
}

#[gpui::test]
async fn clicking_a_tree_row_makes_it_the_selected_row(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("rs");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/main.rs"))
    );
    click_at(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/deep/widget.rs"))
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs"))
    );
    let selected = assert_bounds(cx, "inspector-tree-selected");
    let row = assert_bounds(cx, "inspector-tree-widget.rs");
    assert!(selected.contains(&row.center()));
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs")),
        "Enter opens the row that was clicked"
    );
}

#[gpui::test]
async fn a_filtered_tree_shows_the_new_files_and_keeps_the_selected_one(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("rs");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-main.rs");
    assert_bounds(cx, "inspector-tree-widget.rs");
    click_at(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/deep/widget.rs"))
    );

    fs.remove_file(&path("src/main.rs"), Default::default())
        .await
        .expect("the file is there");
    fs.insert_file(path("0.rs"), Vec::new()).await;
    fs.insert_file(path("made.rs"), Vec::new()).await;
    inspector.update_in(cx, |inspector, window, cx| {
        super::disk_helpers::read_disk_again(inspector, window, cx)
    });
    cx.run_until_parked();
    draw(cx);

    assert_filtered_tree_shows_the_new_files_and_keeps_the_selection(cx, &inspector);
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs")),
        "Enter still opens the row that was selected"
    );
}

fn assert_filtered_tree_shows_the_new_files_and_keeps_the_selection(
    cx: &mut VisualTestContext,
    inspector: &Entity<Inspector>,
) {
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    assert_bounds(cx, "inspector-tree-0.rs");
    assert_bounds(cx, "inspector-tree-made.rs");
    assert_bounds(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/deep/widget.rs")),
        "the selected file stays selected when it is still found"
    );
}

#[gpui::test]
async fn a_new_conversation_shows_the_open_file_and_tree_as_they_are_now(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher, cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-b.txt");
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx)),
        Some("b".to_string())
    );
    thread.update(cx, |thread, cx| thread.send("hello".to_string(), cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    fs.insert_file(path("b.txt"), b"new\n".to_vec()).await;
    fs.insert_file(path("c.txt"), Vec::new()).await;
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx)),
        Some("new\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-c.txt");
}

#[gpui::test]
async fn opening_a_folder_again_shows_the_files_that_came_and_went(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-deep");
    assert_bounds(cx, "inspector-tree-widget.rs");
    click_at(cx, "inspector-tree-src");

    fs.insert_file(path("src/new.rs"), Vec::new()).await;
    fs.insert_file(path("src/deep/button.rs"), Vec::new()).await;
    fs.remove_file(&path("src/main.rs"), Default::default())
        .await
        .expect("the file is there");
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-new.rs");
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    assert_bounds(cx, "inspector-tree-button.rs");
}

#[gpui::test]
async fn the_file_search_ignores_enter_until_it_has_the_files_of_what_was_typed(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("main");
    draw(cx);
    assert_bounds(cx, "inspector-tree-main.rs");

    let filter_editor =
        inspector.read_with(cx, |inspector, _| inspector.file_tree.filter.editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("widget", window, cx)
    });
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.file_tree.filter.searching);
        assert!(filter_paths(inspector).is_empty());
    });
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.file_tree.filter.searching);
        assert!(
            inspector.tabs.is_empty(),
            "the file of the last search stays closed"
        );
    });

    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), Some(&*path("src/deep/widget.rs")));
    });
}

#[gpui::test]
async fn a_deleted_file_is_marked_and_has_nothing_to_open(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.remove_file(&path("b.txt"), Default::default())
        .await
        .expect("the file is there");
    fs.insert_file(path("A.md"), Vec::new()).await;
    fs.insert_file(path("new.md"), b"new\n".to_vec()).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    let changes = folder_changes(vec![
        computed_file("b.txt", Some("b"), ""),
        computed_file("A.md", Some("a"), ""),
        computed_file("new.md", None, "new\n"),
    ]);
    thread.update(cx, |thread, cx| thread.set_folder_changes(changes, cx));
    cx.run_until_parked();
    draw(cx);
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            inspector.file_tree.status_of(&path("b.txt")),
            Some(Color::Deleted)
        );
        assert_eq!(
            inspector.file_tree.status_of(&path("A.md")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector.file_tree.status_of(&path("new.md")),
            Some(Color::Created)
        );
    });
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let deleted_status = editor.read_with(cx, |editor, cx| {
        let rhs = editor.rhs_editor();
        let snapshot = rhs.read(cx).buffer().read(cx).snapshot(cx);
        let buffer_id = snapshot
            .excerpts()
            .find_map(|excerpt| {
                let buffer = snapshot.buffer_for_id(excerpt.context.start.buffer_id);
                buffer.filter(|buffer| {
                    buffer
                        .file()
                        .is_some_and(|file| file.full_path(cx) == path("b.txt"))
                })
            })
            .map(|buffer| buffer.remote_id());
        buffer_id.and_then(|id| rhs.read(cx).status_for_buffer_id(id, cx))
    });
    assert!(deleted_status.is_some_and(|status| status.is_deleted()));
}

#[gpui::test]
async fn revealing_a_file_that_is_gone_says_so(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    right_click_at(cx, "inspector-tree-b.txt");
    fs.remove_file(&path("b.txt"), Default::default())
        .await
        .expect("the file is there");
    let reveal = ui::utils::reveal_in_file_manager_label(false);
    click_at(cx, &format!("MENU_ITEM-{reveal}"));
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "This file does not exist.".to_string(),
            path("b.txt").to_string_lossy().into_owned()
        ))
    );
    assert!(cx.revealed_paths().is_empty());
}

#[gpui::test]
async fn going_back_to_a_session_shows_its_files_as_they_are_now(cx: &mut TestAppContext) {
    let mut window = crate::sidebar::tests::TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake()
        .insert_tree(ROOT, json!({"a.rs": "", "docs": {}}))
        .await;
    window.cx.simulate_resize(gpui::size(px(1900.), px(900.)));
    let first = window.add(ROOT, "one");
    let settle_motion = |window: &mut crate::sidebar::tests::TestWindow| {
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(400));
        window.draw();
    };
    window.click("browse-session-files");
    settle_motion(&mut window);
    window.expect_bounds("inspector-tree-a.rs");
    window.add(ROOT, "two");
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;

    window.click(&format!("agent-session-row-{first}"));
    settle_motion(&mut window);
    window.expect_bounds("inspector-tree-a.rs");
    window.expect_bounds("inspector-tree-b.rs");
}
