//! Deleted files, searching and coming back to a session.

use super::*;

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
            inspector.change_status(&path("b.txt")),
            Some(Color::Deleted)
        );
        assert_eq!(
            inspector.change_status(&path("A.md")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector.change_status(&path("new.md")),
            Some(Color::Created)
        );
    });
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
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

    let filter_editor = inspector.read_with(cx, |inspector, _| {
        inspector.files.tree.filter_editor.clone()
    });
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("widget", window, cx)
    });
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.files.tree.filter_searching);
        assert!(filter_paths(inspector).is_empty());
    });
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.files.tree.filter_searching);
        assert!(
            inspector.open_tabs.tabs.is_empty(),
            "the file of the last search stays closed"
        );
    });

    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), Some(&*path("src/deep/widget.rs")));
    });
}
