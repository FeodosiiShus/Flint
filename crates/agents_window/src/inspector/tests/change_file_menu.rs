use super::*;

#[gpui::test]
async fn changed_files_and_rows_of_the_tree_have_a_menu(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let opened_in_flint = Rc::new(std::cell::RefCell::new(Vec::new()));
    let _events = cx.update(|_, cx| {
        let opened_in_flint = opened_in_flint.clone();
        cx.subscribe(&inspector, move |_, event: &InspectorEvent, _| {
            if let InspectorEvent::OpenInFlint(path, _) = event {
                opened_in_flint.borrow_mut().push(path.clone());
            }
        })
    });
    set_inspector_changes(
        &inspector,
        vec![changed_file("src/main.rs", Some("old\n"), "new\n")],
        cx,
    );
    click_at(cx, "inspector-tree-src");
    let choose = |cx: &mut VisualTestContext, target: &str, entry: &str| {
        right_click_at(cx, target);
        click_at(cx, &format!("MENU_ITEM-{entry}"));
        assert!(!has_bounds(cx, &format!("MENU_ITEM-{entry}")));
    };
    let reveal = ui::utils::reveal_in_file_manager_label(false);
    let file = path("src/main.rs");
    for (index, target) in ["file-head-file-name", "inspector-tree-main.rs"]
        .into_iter()
        .enumerate()
    {
        choose(cx, target, "Copy Path");
        assert_eq!(clipboard_text(cx), file.to_str().map(str::to_string));
        choose(cx, target, "Copy Relative Path");
        assert_eq!(clipboard_text(cx).as_deref(), Some("src/main.rs"));
        choose(cx, target, reveal);
        assert_eq!(cx.revealed_paths(), vec![file.clone(); index + 1]);
        choose(cx, target, "Open in Flint");
        assert_eq!(*opened_in_flint.borrow(), vec![file.clone(); index + 1]);
        choose(cx, target, "Open");
        inspector.update_in(cx, |inspector, window, cx| {
            assert_eq!(inspector.active_file(), Some(file.as_path()));
            inspector.close_file(&file, window, cx);
        });
        cx.run_until_parked();
        draw(cx);
    }

    right_click_at(cx, "inspector-tree-src");
    assert!(!has_bounds(cx, "MENU_ITEM-Open"));
    assert_bounds(cx, &format!("MENU_ITEM-{reveal}"));
    click_at(cx, "MENU_ITEM-Copy Relative Path");
    assert_eq!(clipboard_text(cx).as_deref(), Some("src"));
}

#[gpui::test]
async fn the_tree_gives_way_to_a_file_in_a_narrow_panel(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.placed_width = Some(px(342.));
        inspector.file_tree.display.request(cx);
        inspector.open_file(path("README.md"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    let tree = assert_bounds(cx, "inspector-tree");
    let file = assert_bounds(cx, "inspector-file-header");
    assert!(
        file.size.width >= px(240.),
        "the file is squeezed: {file:?}"
    );
    assert!(tree.size.width >= px(90.), "the tree is gone: {tree:?}");
}

#[gpui::test]
async fn a_file_that_may_be_deleted_has_no_row_until_the_disk_answers(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let listed = |inspector: &mut Inspector| {
        inspector
            .file_tree
            .tree_rows(
                &inspector.changes.clone(),
                inspector.file_actions.edit().cloned().as_ref(),
            )
            .iter()
            .any(|row| matches!(row, TreeRow::File { path, .. } if path.ends_with("b.txt")))
    };
    inspector.update_in(cx, |inspector, window, cx| {
        assert!(listed(inspector), "the file is listed");
        // The listing is from before the agent removed the file.
        inspector
            .changes
            .push(changed_file("b.txt", Some("text\n"), ""));
        inspector.sync_changes();
        inspector.file_tree.check_deleted_files(
            &inspector.changes.clone(),
            inspector.disk_sync.fs.clone(),
            inspector.changes_view.clone(),
            window,
            cx,
        );
        assert!(!listed(inspector), "it would show as modified");
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, _| {
        assert!(listed(inspector), "it is on the disk, so it has its row");
    });
}
