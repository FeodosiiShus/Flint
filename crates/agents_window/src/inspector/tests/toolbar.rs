use super::*;
use crate::sidebar::tests::TestWindow;
use editor::ToPoint as _;

fn init_with_keymap(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| {
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            settings::KeymapFileLoadResult::Success { key_bindings }
            | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
    });
}

async fn open_changes(
    fs: Arc<FakeFs>,
    changes: Vec<crate::thread::ComputedDiff>,
    cx: &mut TestAppContext,
) -> (Entity<Inspector>, &mut VisualTestContext) {
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(folder_changes(changes), cx);
    });
    cx.run_until_parked();
    draw(cx);
    (inspector, cx)
}

fn click_document(cx: &mut VisualTestContext) {
    draw(cx);
    let bounds = assert_bounds(cx, "agents-inspector");
    cx.simulate_click(
        gpui::point(bounds.left() + px(160.), bounds.top() + px(300.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    draw(cx);
}

fn selection_path(editor: &Entity<SplittableEditor>, cx: &App) -> Option<String> {
    let rhs_editor = editor.read(cx).rhs_editor().read(cx);
    let anchor = rhs_editor.selections.newest_anchor().head();
    let buffer_id = anchor.buffer_id()?;
    let snapshot = rhs_editor.buffer().read(cx).snapshot(cx);
    snapshot
        .path_for_buffer(buffer_id)
        .map(|path| path.path.as_unix_str().to_string())
}

fn selected_text(editor: &Entity<SplittableEditor>, cx: &App) -> String {
    let rhs_editor = editor.read(cx).rhs_editor().read(cx);
    let range = rhs_editor.selections.newest_anchor().range();
    let snapshot = rhs_editor.buffer().read(cx).snapshot(cx);
    snapshot.text_for_range(range).collect()
}

fn is_focused(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> bool {
    let handle = editor.read_with(cx, |editor, cx| editor.focus_handle(cx));
    cx.update(|window, _| handle.is_focused(window))
}

#[gpui::test]
async fn cmd_f_in_the_changes_tab_finds_across_files_and_escape_gives_the_keyboard_back(
    cx: &mut TestAppContext,
) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("b.txt"), b"new needle\n".to_vec())
        .await;
    fs.insert_file(path("src/main.rs"), b"new needle\n".to_vec())
        .await;
    let (inspector, cx) = open_changes(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new needle\n"),
            computed_file("src/main.rs", Some("old text\n"), "new needle\n"),
        ],
        cx,
    )
    .await;
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });

    click_document(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, cx| {
        inspector.placement.toolbar.is_searching(cx)
    }));
    assert_bounds(cx, "buffer-search-query");
    let query_handle = inspector.read_with(cx, |inspector, cx| {
        inspector
            .placement
            .toolbar
            .search_bar
            .read(cx)
            .focus_handle(cx)
    });
    assert!(
        cx.update(|window, _| query_handle.is_focused(window)),
        "cmd-f puts the keyboard in the search field"
    );

    cx.simulate_input("needle");
    cx.run_until_parked();
    draw(cx);
    let first = inspector.read_with(cx, |_, cx| selection_path(&editor, cx));
    assert!(first.is_some(), "the search selects a match");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    let second = inspector.read_with(cx, |_, cx| selection_path(&editor, cx));
    assert!(second.is_some());
    assert_ne!(
        first, second,
        "the word in both files is counted and Enter moves to the other file"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    let third = inspector.read_with(cx, |_, cx| selection_path(&editor, cx));
    assert_eq!(third, first, "the two matches alternate between the files");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(!inspector.read_with(cx, |inspector, cx| {
        inspector.placement.toolbar.is_searching(cx)
    }));
    assert!(!has_bounds(cx, "buffer-search-query"));
    assert!(
        is_focused(&editor, cx),
        "Escape returns the keyboard to the document"
    );
}

#[gpui::test]
async fn cmd_f_in_the_message_field_still_finds_in_the_conversation(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    window.draw();
    window.press("cmd-f");
    assert!(
        !window.filter_is_focused(),
        "cmd-f in the message field is not the session filter"
    );
    window.expect_bounds("thread-find");
}

#[gpui::test]
async fn cmd_w_closes_the_active_tab(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes(
        fs,
        vec![computed_file("b.txt", Some("old text\n"), "new text\n")],
        cx,
    )
    .await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("b.txt"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);

    click_document(cx);
    cx.dispatch_action(crate::CloseSession);
    cx.run_until_parked();
    draw(cx);
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.open_tabs.file().map(Path::to_path_buf), None)
    });
    assert_bounds(cx, "inspector-changes-tab");
}

#[gpui::test]
async fn next_change_goes_over_file_borders(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new text\n"),
            computed_file("src/main.rs", Some("old text\n"), "new text\n"),
        ],
        cx,
    )
    .await;
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });

    click_at(cx, "inspector-next-change");
    let first = inspector.read_with(cx, |_, cx| selection_path(&editor, cx));
    click_at(cx, "inspector-next-change");
    let second = inspector.read_with(cx, |_, cx| selection_path(&editor, cx));
    assert!(first.is_some() && second.is_some());
    assert_ne!(
        first, second,
        "Next Change moves from one file's change to the next file's change"
    );
}

#[gpui::test]
async fn collapse_all_folds_every_file_and_expand_all_opens_them(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new text\n"),
            computed_file("src/main.rs", Some("old text\n"), "new text\n"),
        ],
        cx,
    )
    .await;
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });

    click_at(cx, "inspector-toggle-all-changes");
    let collapsed = inspector.read_with(cx, |_, cx| {
        let rhs_editor = editor.read(cx).rhs_editor().read(cx);
        (
            rhs_editor.has_any_buffer_folded(cx),
            rhs_editor.folded_buffers(cx).len(),
        )
    });
    assert!(collapsed.0, "Collapse All folds the files");
    assert_eq!(collapsed.1, 2, "every file is folded");
    assert_bounds(cx, "inspector-toggle-all-changes");

    click_at(cx, "inspector-toggle-all-changes");
    let expanded = inspector.read_with(cx, |_, cx| {
        let rhs_editor = editor.read(cx).rhs_editor().read(cx);
        (
            rhs_editor.has_any_buffer_folded(cx),
            rhs_editor.folded_buffers(cx).len(),
        )
    });
    assert!(!expanded.0, "Expand All opens the files");
    assert_eq!(expanded.1, 0);
}

#[gpui::test]
async fn switching_from_the_changes_tab_to_a_file_searches_the_file(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let new_main = "fn main() {\n    let needle = 1;\n}\n";
    fs.insert_file(path("src/main.rs"), new_main.as_bytes().to_vec())
        .await;
    let (inspector, cx) = open_changes(
        fs,
        vec![computed_file(
            "src/main.rs",
            Some("fn main() {\n    let old = 1;\n}\n"),
            new_main,
        )],
        cx,
    )
    .await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    click_at(cx, "inspector-changes-tab");

    click_document(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    cx.simulate_input("needle");
    cx.run_until_parked();
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, cx| {
        inspector.placement.toolbar.is_searching(cx)
    }));

    click_at(cx, "inspector-file-tab-0");
    cx.run_until_parked();
    draw(cx);
    assert!(
        inspector.read_with(cx, |inspector, cx| inspector
            .placement
            .toolbar
            .is_searching(cx)),
        "the search stays open on the file tab"
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| {
            inspector.placement.toolbar.search_bar.read(cx).query(cx)
        }),
        "needle"
    );
    let file_editor = inspector.read_with(cx, |inspector, _| {
        match &inspector.open_tabs.tabs[0].content {
            FileContent::Loaded { editor, .. } => editor.clone(),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => panic!("the file is loaded"),
        }
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        inspector.read_with(cx, |_, cx| selected_text(&file_editor, cx)),
        "needle",
        "the search now selects a match in the file"
    );
}

#[gpui::test]
async fn clicking_a_file_name_keeps_the_keyboard_in_the_panel(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state.clone(), cx));
    let old_text = "line 0\nline 1\nline 2\n";
    let new_text = "line 0\nline one\nline 2\n";
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"src": {"main.rs": new_text}}))
        .await;
    let id = window.add("/code/app", "one");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.session(id)
            .expect("the session is there")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_folder_changes(
            folder_changes(vec![computed_file("src/main.rs", Some(old_text), new_text)]),
            cx,
        );
    });
    window.click("toggle-review");
    for _ in 0..3 {
        window.cx.run_until_parked();
        window.draw();
    }
    window.expect_bounds("file-head-file-name");
    let document = window.expect_bounds("inspector-changes-document");
    window
        .cx
        .simulate_click(document.center(), gpui::Modifiers::none());
    window.draw();
    let inspector = window.view.read_with(&window.cx, |this, cx| {
        this.session(id)
            .expect("the session is there")
            .view
            .read(cx)
            .review_panel()
            .expect("the review is open")
            .clone()
    });
    let changes_editor = inspector.read_with(&window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });
    assert!(
        window.cx.update(|window, cx| {
            changes_editor
                .read(cx)
                .rhs_editor()
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        }),
        "the click puts the keyboard in the code"
    );
    window.click("file-head-file-name");
    window.draw();
    window.expect_bounds("inspector-file-tab-0");
    window.press("cmd-w");
    assert_eq!(window.active(), Some(id), "the session stays open");
    assert!(
        window.bounds("inspector-file-tab-0").is_none(),
        "the file tab is closed"
    );
}

#[gpui::test]
async fn next_and_previous_change_unfold_the_file_they_go_to(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new text\n"),
            computed_file("src/main.rs", Some("old text\n"), "new text\n"),
        ],
        cx,
    )
    .await;
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });
    let folded = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |_, cx| {
            editor
                .read(cx)
                .rhs_editor()
                .read(cx)
                .folded_buffers(cx)
                .len()
        })
    };
    click_at(cx, "inspector-toggle-all-changes");
    assert_eq!(folded(cx), 2);
    click_at(cx, "inspector-next-change");
    assert_eq!(folded(cx), 1, "Next Change unfolds the file it goes to");
    click_at(cx, "inspector-previous-change");
    assert_eq!(folded(cx), 0, "Previous Change unfolds the file it goes to");
}

#[gpui::test]
async fn search_keeps_the_panel_controls_in_the_header(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    let fs = project_fs(cx).await;
    let new_main = "fn main() {\n    let needle = 1;\n}\n";
    fs.insert_file(path("src/main.rs"), new_main.as_bytes().to_vec())
        .await;
    let (inspector, cx) = open_changes(
        fs,
        vec![
            computed_file("b.txt", Some("old\n"), "new\n"),
            computed_file(
                "src/main.rs",
                Some("fn main() {\n    let old = 1;\n}\n"),
                new_main,
            ),
        ],
        cx,
    )
    .await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx)
    });
    cx.run_until_parked();
    draw(cx);
    click_document(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, cx| {
        inspector.placement.toolbar.is_searching(cx)
    }));
    assert_bounds(cx, "ICON-DiffUnified");
    click_at(cx, "inspector-changes-tab");
    assert_bounds(cx, "ICON-DiffUnified");
    assert_bounds(cx, "inspector-toggle-all-changes");
}

/// The base keymap and Flint's overrides over the default `init_with_keymap` loads.
fn init_with_jetbrains(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    cx.update(|cx| {
        for keymap in [
            include_str!("../../../../../assets/keymaps/macos/jetbrains.json"),
            include_str!("../../../../../assets/keymaps/specific-overrides-macos.json"),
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
    });
}

/// With the JetBrains keymap loaded, ⇧Enter goes to the previous match in the
/// file's find field instead of breaking it, and ⌥⌘Enter leaves it alone. ⌘D is
/// voice input here (specific-overrides), so the duplicate guard is proven at
/// editor level instead (`crates/editor/src/single_line_tests.rs`).
#[gpui::test]
async fn jetbrains_keys_in_the_files_find_field(cx: &mut TestAppContext) {
    init_with_jetbrains(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(
        path("src/main.rs"),
        b"name one\nname two\nname three\n".to_vec(),
    )
    .await;
    let (inspector, cx) = open_changes(
        fs,
        vec![computed_file(
            "src/main.rs",
            Some("name one\nname two\nname three\n"),
            "name one\nname two\nname three\n",
        )],
        cx,
    )
    .await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);

    let query = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |inspector, cx| {
            inspector.placement.toolbar.search_bar.read(cx).query(cx)
        })
    };
    let has_match = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |inspector, cx| {
            inspector
                .placement
                .toolbar
                .search_bar
                .read(cx)
                .has_active_match()
        })
    };
    let editor = inspector.read_with(cx, |inspector, _| {
        match &inspector.open_tabs.tabs[0].content {
            FileContent::Loaded { editor, .. } => editor.clone(),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => {
                panic!("the file is loaded")
            }
        }
    });
    let selected_line = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let rhs_editor = editor.rhs_editor().read(cx);
            let snapshot = rhs_editor.buffer().read(cx).snapshot(cx);
            let anchor = rhs_editor.selections.newest_anchor();
            anchor.range().start.to_point(&snapshot).row
        })
    };

    click_document(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    cx.simulate_input("name");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(query(cx), "name", "the query is typed in the find field");
    assert!(has_match(cx), "an active match is shown");
    assert_eq!(selected_line(cx), 2, "the last match is selected at first");

    cx.simulate_keystrokes("shift-enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        query(cx),
        "name",
        "⇧Enter puts no line break in the find field"
    );
    assert!(has_match(cx), "⇧Enter goes to the previous match");
    assert_eq!(
        selected_line(cx),
        1,
        "⇧Enter selects the previous match in the file, not the next one"
    );

    cx.simulate_keystrokes("cmd-alt-enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        query(cx),
        "name",
        "⌥⌘Enter puts no line break in the find field"
    );
}
