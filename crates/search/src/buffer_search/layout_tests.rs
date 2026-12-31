use super::tests::{init_globals, init_multibuffer_test, init_test};
use super::*;
use editor::{MultiBuffer, SelectionEffects, display_map::DisplayRow};
use gpui::{InteractiveElement as _, Modifiers, Render, TestAppContext, VisualTestContext};
use language::Buffer;
use project::{FakeFs, Project};
use unindent::Unindent as _;
use workspace::{MultiWorkspace, Workspace};

struct HostedSearchBar {
    search_bar: Entity<BufferSearchBar>,
}

fn hosted_search_bar(
    host: &HostedSearchBar,
    _: &mut Window,
    _: &mut Context<'_, HostedSearchBar>,
) -> Option<Entity<BufferSearchBar>> {
    Some(host.search_bar.clone())
}

impl Render for HostedSearchBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut registrar = DivRegistrar::new(hosted_search_bar, cx);
        BufferSearchBar::register(&mut registrar);
        registrar
            .into_div()
            .id("hosted-search-bar")
            .size_full()
            .child(self.search_bar.clone())
    }
}

fn init_hosted_test(
    cx: &mut TestAppContext,
) -> (
    Entity<Editor>,
    Entity<BufferSearchBar>,
    &mut VisualTestContext,
) {
    init_globals(cx);
    let buffer = cx.new(|cx| {
        Buffer::local(
            r#"
            A regular expression (shortened as regex or regexp;[1] also referred to as
            rational expression[2][3]) is a sequence of characters that specifies a search
            pattern in text. Usually such patterns are used by string-searching algorithms
            for "find" or "find and replace" operations on strings, or for input validation.
            "#
            .unindent(),
            cx,
        )
    });
    let mut editor = None;
    let mut search_bar = None;
    let window = cx.add_window(|window, cx| {
        let default_key_bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .unwrap();
        cx.bind_keys(default_key_bindings);
        let editor_handle = cx.new(|cx| Editor::for_buffer(buffer.clone(), None, window, cx));
        let search_bar_handle = cx.new(|cx| {
            let mut search_bar = BufferSearchBar::new(None, window, cx);
            search_bar.set_active_pane_item(Some(&editor_handle), window, cx);
            search_bar.show(window, cx);
            search_bar
        });
        editor = Some(editor_handle);
        search_bar = Some(search_bar_handle.clone());
        HostedSearchBar {
            search_bar: search_bar_handle,
        }
    });
    let search_bar = search_bar.unwrap();
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    (editor.unwrap(), search_bar, cx)
}

fn replace_row_is_open(search_bar: &Entity<BufferSearchBar>, cx: &mut VisualTestContext) -> bool {
    search_bar.read_with(cx, |search_bar, _| search_bar.replace_enabled)
}

fn draw_until_layout_settles(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let scheduled = cx.update(|window, cx| window.simulate_next_frame(cx));
        if scheduled == 0 {
            break;
        }
    }
}

#[gpui::test]
async fn cmd_r_in_the_find_field_opens_replace_and_keeps_the_query(cx: &mut TestAppContext) {
    init_globals(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    let project = Project::test(fs, [], cx).await;
    let buffer = cx.new(|cx| Buffer::local("alpha\nbeta\ngamma\nalpha\nbeta\n", cx));
    let multibuffer = cx.update(|cx| MultiBuffer::build_from_buffer(buffer, cx));
    let mut editor = None;
    let mut search_bar = None;
    let mut workspace = None;
    let window = cx.add_window(|window, cx| {
        for asset_path in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            let bindings =
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx).unwrap();
            cx.bind_keys(bindings);
        }
        let workspace_handle = cx.new(|cx| Workspace::test_new(project.clone(), window, cx));
        let multi_workspace = MultiWorkspace::new(workspace_handle.clone(), window, cx);
        let search_bar_handle = cx.new(|cx| BufferSearchBar::new(None, window, cx));
        workspace_handle.update(cx, |workspace, cx| {
            workspace.active_pane().update(cx, |pane, cx| {
                pane.toolbar().update(cx, |toolbar, cx| {
                    toolbar.add_item(search_bar_handle.clone(), window, cx);
                });
            });
        });
        let editor_handle = cx.new(|cx| {
            Editor::new(
                editor::EditorMode::full(),
                multibuffer.clone(),
                Some(project.clone()),
                window,
                cx,
            )
        });
        workspace_handle.update(cx, |workspace, cx| {
            workspace.add_item_to_center(Box::new(editor_handle.clone()), window, cx);
        });
        window.focus(&editor_handle.focus_handle(cx), cx);
        editor = Some(editor_handle);
        search_bar = Some(search_bar_handle);
        workspace = Some(workspace_handle);
        multi_workspace
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    let editor = editor.expect("editor");
    let search_bar = search_bar.expect("search bar");
    let workspace = workspace.expect("workspace");

    let find_field_has_focus = |cx: &mut VisualTestContext| {
        search_bar.update_in(cx, |search_bar, window, cx| {
            search_bar.query_editor.focus_handle(cx).is_focused(window)
        })
    };
    let right_dock_is_open = |cx: &mut VisualTestContext| {
        workspace.update(cx, |workspace, cx| {
            workspace.right_dock().read(cx).is_open()
        })
    };

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("alpha");
    cx.run_until_parked();
    assert!(
        find_field_has_focus(cx),
        "cmd-f puts the focus in the find field"
    );
    assert_eq!(search_bar.read_with(cx, |bar, cx| bar.query(cx)), "alpha");
    assert!(
        !replace_row_is_open(&search_bar, cx),
        "replace row starts closed"
    );
    assert!(!right_dock_is_open(cx), "right dock starts closed");

    // Another word is selected in the text now; the typed query must survive ⌘R.
    editor.update_in(cx, |editor, window, cx| {
        editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
            selections.select_display_ranges([editor::DisplayPoint::new(DisplayRow(1), 0)
                ..editor::DisplayPoint::new(DisplayRow(1), 4)]);
        });
    });

    cx.simulate_keystrokes("cmd-r");
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert!(
        replace_row_is_open(&search_bar, cx),
        "cmd-r in the find field opens the replace row"
    );
    assert!(
        cx.debug_bounds("INPUT_FIELD").is_some(),
        "the replace field is drawn"
    );
    assert_eq!(
        search_bar.read_with(cx, |bar, cx| bar.query(cx)),
        "alpha",
        "cmd-r keeps the typed query, not the word selected in the editor"
    );
    assert!(
        !right_dock_is_open(cx),
        "cmd-r does not toggle the right dock"
    );

    cx.simulate_keystrokes("cmd-r");
    assert!(
        replace_row_is_open(&search_bar, cx),
        "cmd-r again keeps the replace row open"
    );
    assert_eq!(search_bar.read_with(cx, |bar, cx| bar.query(cx)), "alpha");

    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));
    search_bar.update_in(cx, |bar, window, cx| {
        bar.dismiss(&Dismiss, window, cx);
    });
    cx.simulate_keystrokes("cmd-r");
    assert!(
        replace_row_is_open(&search_bar, cx),
        "cmd-r from the text still opens the replace row"
    );
}
#[gpui::test]
async fn the_find_bar_uses_two_rows_below_560_px(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("us", None, true, window, cx)
        })
        .await
        .unwrap();
    search_bar.update_in(cx, |search_bar, window, cx| {
        search_bar.toggle_replace(&ToggleReplace, window, cx)
    });

    for width in [360., 559., 560., 1200.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
        draw_until_layout_settles(cx);
        let field = cx
            .debug_bounds("buffer-search-query")
            .expect("query field is drawn");
        let nav = cx
            .debug_bounds("ICON-ChevronLeft")
            .expect("navigation is drawn");
        let close = cx.debug_bounds("ICON-Close").expect("close is drawn");
        let replace_field = cx
            .debug_bounds("INPUT_FIELD")
            .expect("replace field is drawn");
        if width < 560. {
            assert!(
                nav.top() >= field.bottom(),
                "at {width} px the other buttons and the count take a row of their own: field {field:?}, nav {nav:?}"
            );
            assert!(
                close.top() < nav.top(),
                "at {width} px replace and close stay beside the field"
            );
            assert_eq!(
                replace_field.size.width, field.size.width,
                "at {width} px both fields stay equally wide"
            );
        } else {
            assert!(
                nav.top() < field.bottom(),
                "from 560 px the buttons stay beside the field: at {width} px field {field:?}, nav {nav:?}"
            );
        }
        assert!(field.left() >= gpui::px(0.));
        assert!(
            close.right() <= gpui::px(width),
            "at {width} px the close button stays inside the bar"
        );
        assert!(
            replace_field.right() <= gpui::px(width),
            "at {width} px the replace field stays inside the bar"
        );
    }
}

#[gpui::test]
async fn select_all_matches_is_disabled_without_a_match(cx: &mut TestAppContext) {
    let (editor, search_bar, cx) = init_hosted_test(cx);
    draw_until_layout_settles(cx);
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));

    let select_all = cx
        .debug_bounds("ICON-SelectAll")
        .expect("Select All Matches is drawn");
    cx.simulate_click(select_all.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.update(|window, cx| editor.read(cx).is_focused(window)),
        "a disabled Select All Matches leaves the focus where it was"
    );

    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("us", None, true, window, cx)
        })
        .await
        .unwrap();
    search_bar.update_in(cx, |search_bar, window, cx| {
        let handle = search_bar.query_editor.focus_handle(cx);
        window.focus(&handle, cx);
        search_bar.activate_current_match(window, cx);
    });
    draw_until_layout_settles(cx);
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));
    let select_all = cx
        .debug_bounds("ICON-SelectAll")
        .expect("Select All Matches is drawn");
    cx.simulate_click(select_all.center(), Modifiers::none());
    cx.run_until_parked();
    let selection_count = cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor
                .selections
                .display_ranges(&editor.display_snapshot(cx))
                .len()
        })
    });
    assert_eq!(
        selection_count, 2,
        "with matches the button is enabled and selects every match"
    );
}

#[gpui::test]
async fn a_wrong_expression_puts_its_reason_under_the_text_of_the_field(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("(", Some(SearchOptions::REGEX), true, window, cx)
        })
        .await
        .unwrap();
    draw_until_layout_settles(cx);
    let field = cx
        .debug_bounds("buffer-search-query")
        .expect("query field is drawn");
    let error = cx
        .debug_bounds("buffer-search-error")
        .expect("the reason is drawn");
    assert_eq!(
        error.left() - field.left(),
        gpui::px(8.),
        "without a button before the field the reason starts at its text"
    );
    assert!(
        error.top() >= field.bottom(),
        "the reason stands below the row"
    );
}

#[gpui::test]
async fn a_wrong_expression_with_a_collapse_button_starts_at_the_text(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_multibuffer_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("(", Some(SearchOptions::REGEX), true, window, cx)
        })
        .await
        .unwrap();
    draw_until_layout_settles(cx);
    let field = cx
        .debug_bounds("buffer-search-query")
        .expect("query field is drawn");
    assert!(
        field.left() > gpui::px(0.),
        "the collapse button comes before the field"
    );
    let error = cx
        .debug_bounds("buffer-search-error")
        .expect("the reason is drawn");
    assert_eq!(
        error.left() - field.left(),
        gpui::px(8.),
        "the reason starts at the text of the field, not at the edge of the bar"
    );
}

/// The query field is one line: the JetBrains line-break keys must not break it.
/// The replacement field is multi-line, so ⌥⌘Enter and ⌘D keep working there;
/// ⇧Enter still goes to the previous match from the query field.
#[gpui::test]
async fn jetbrains_keys_break_no_line_in_the_query_but_still_work_in_replace(
    cx: &mut TestAppContext,
) {
    init_globals(cx);
    let (_, search_bar, cx) = init_hosted_test(cx);
    cx.update(|_, cx| {
        for asset_path in ["keymaps/macos/jetbrains.json"] {
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx).unwrap(),
            );
        }
    });
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("us", None, true, window, cx)
        })
        .await
        .unwrap();
    search_bar.update_in(cx, |search_bar, window, cx| {
        let handle = search_bar.query_editor.focus_handle(cx);
        window.focus(&handle, cx);
    });
    let query_editor = search_bar.read_with(cx, |bar, _| bar.query_editor.clone());
    query_editor.update_in(cx, |editor, window, cx| {
        editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
    });
    cx.simulate_keystrokes("cmd-alt-enter");
    cx.simulate_keystrokes("cmd-d");
    cx.run_until_parked();
    assert_eq!(
        search_bar.read_with(cx, |bar, cx| bar.query(cx)),
        "us",
        "⌥⌘Enter and ⌘D put no line break in the query field"
    );

    search_bar.update_in(cx, |search_bar, window, cx| {
        search_bar.toggle_replace(&ToggleReplace, window, cx)
    });
    cx.run_until_parked();
    draw_until_layout_settles(cx);
    search_bar.update_in(cx, |search_bar, window, cx| {
        assert!(
            search_bar
                .replacement_editor
                .focus_handle(cx)
                .is_focused(window),
            "toggle_replace focuses the replacement field"
        );
    });
    let replacement_editor = search_bar.read_with(cx, |bar, _| bar.replacement_editor.clone());
    replacement_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("ab", window, cx);
        editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
    });

    cx.simulate_keystrokes("cmd-alt-enter");
    cx.run_until_parked();
    assert_eq!(
        search_bar.update(cx, |bar, cx| bar.replacement(cx)),
        "\nab",
        "⌥⌘Enter still breaks the line in the replacement field"
    );

    replacement_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("ab", window, cx);
        editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
    });
    cx.simulate_keystrokes("cmd-d");
    cx.run_until_parked();
    assert_eq!(
        search_bar.update(cx, |bar, cx| bar.replacement(cx)),
        "ab\nab",
        "⌘D still duplicates the line in the replacement field"
    );
}
