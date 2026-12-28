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
            if let InspectorEvent::OpenInFlint(path) = event {
                opened_in_flint.borrow_mut().push(path.clone());
            }
        })
    });
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![changed_file("src/main.rs", Some("old\n"), "new\n")];
        inspector.sync_changes();
        cx.notify();
    });
    click_at(cx, "inspector-tree-src");
    let choose = |cx: &mut VisualTestContext, target: &str, entry: &str| {
        right_click_at(cx, target);
        click_at(cx, &format!("MENU_ITEM-{entry}"));
        assert!(!has_bounds(cx, &format!("MENU_ITEM-{entry}")));
    };
    let reveal = ui::utils::reveal_in_file_manager_label(false);
    let file = path("src/main.rs");
    for (index, target) in ["inspector-change-0", "inspector-tree-main.rs"]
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
    }

    right_click_at(cx, "inspector-tree-src");
    assert!(!has_bounds(cx, "MENU_ITEM-Open"));
    assert_bounds(cx, &format!("MENU_ITEM-{reveal}"));
    click_at(cx, "MENU_ITEM-Copy Relative Path");
    assert_eq!(clipboard_text(cx).as_deref(), Some("src"));
}

#[gpui::test]
async fn the_sticky_change_row_has_the_file_menu(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(600.)));
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        let text = "line\n".repeat(20);
        inspector
            .changes
            .extend((0..3).map(|index| changed_file(&format!("file_{index}.rs"), None, &text)));
        inspector.sync_changes();
        inspector.changes_list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(12.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-sticky-change");
    right_click_at(cx, "inspector-sticky-change");
    click_at(cx, "MENU_ITEM-Copy Path");
    assert!(clipboard_text(cx).is_some(), "the menu copied its path");
}

#[gpui::test]
async fn a_long_name_in_a_narrow_panel_leaves_no_stub_of_its_folder(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    inspector.update(cx, |inspector, cx| {
        let name = format!("src/{}.rs", "a_very_long_name_".repeat(8));
        inspector.changes.push(changed_file(&name, None, "line\n"));
        inspector.sync_changes();
        cx.notify();
    });
    cx.simulate_resize(gpui::size(px(400.), px(600.)));
    cx.run_until_parked();
    draw(cx);
    let folder = cx
        .debug_bounds("inspector-change-folder-0")
        .expect("the folder is laid out");
    assert!(folder.size.width <= px(1.), "two dots are left: {folder:?}");
}

#[gpui::test]
async fn the_name_of_a_change_shows_no_tooltip_over_its_menu(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    inspector.update(cx, |inspector, cx| {
        inspector
            .changes
            .push(changed_file("src/file.rs", None, "line\n"));
        inspector.sync_changes();
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    right_click_at(cx, "inspector-change-name-0");
    draw(cx);
    let name = cx
        .debug_bounds("inspector-change-name-0")
        .expect("the name is painted");
    cx.simulate_mouse_move(name.origin, None, gpui::Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "MENU_ITEM-Copy Path");
    assert!(cx.debug_bounds("open-file-tooltip").is_none());
}

#[gpui::test]
async fn the_tree_gives_way_to_a_file_in_a_narrow_panel(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.placed_width = Some(px(342.));
        inspector.request_tree(cx);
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
            .tree_rows()
            .iter()
            .any(|row| matches!(row, TreeRow::File { path, .. } if path.ends_with("b.txt")))
    };
    inspector.update(cx, |inspector, cx| {
        assert!(listed(inspector), "the file is listed");
        // The listing is from before the agent removed the file.
        inspector
            .changes
            .push(changed_file("b.txt", Some("text\n"), ""));
        inspector.sync_changes();
        inspector.check_deleted_files(cx);
        assert!(!listed(inspector), "it would show as modified");
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, _| {
        assert!(listed(inspector), "it is on the disk, so it has its row");
    });
}
