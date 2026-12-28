use super::*;
use gpui::{TestAppContext, VisualTestContext};
use project::{Project, search::SearchQuery};
use workspace::searchable::{SearchToken, SearchableItem as _};

fn range(start_line: i32, start_col: usize, end_line: i32, end_col: usize) -> Range {
    Range::new(
        Point::new(start_line, start_col),
        Point::new(end_line, end_col),
    )
}

#[test]
fn viewport_matches_empty_or_screenless_is_empty() {
    assert!(viewport_matches_in(&[], 0, 24).is_empty());
    assert!(viewport_matches_in(&[], 7, 24).is_empty());

    let matches = [range(0, 0, 0, 4)];
    assert!(viewport_matches_in(&matches, 0, 0).is_empty());
}

#[test]
fn viewport_matches_includes_matches_crossing_both_viewport_boundaries() {
    let matches = [
        range(-5, 0, -2, 0),
        range(-1, 0, 0, 4),
        range(0, 5, 4, 0),
        range(23, 0, 25, 2),
    ];
    assert!(matches_are_sorted_and_disjoint(&matches));
    assert_eq!(viewport_matches_in(&matches, 0, 24), &matches[1..4]);
}

#[test]
fn viewport_matches_uses_nonzero_scrollback_offset() {
    let matches = [
        range(-20, 0, -13, 1),
        range(-12, 0, -10, 2),
        range(-10, 3, -4, 0),
        range(-3, 0, 5, 0),
        range(12, 0, 12, 5),
        range(13, 0, 15, 2),
        range(16, 0, 20, 0),
    ];
    assert!(matches_are_sorted_and_disjoint(&matches));
    assert_eq!(viewport_matches_in(&matches, 0, 24), &matches[3..7]);
    assert_eq!(viewport_matches_in(&matches, 10, 24), &matches[1..6]);
}

#[test]
fn viewport_matches_ignores_large_ranges_outside_viewport() {
    let matches = [
        range(i32::MIN, 0, i32::MIN + 2, 0),
        range(-2, 0, 4, 5),
        range(i32::MAX - 2, 0, i32::MAX, 4),
    ];
    assert!(matches_are_sorted_and_disjoint(&matches));
    assert_eq!(viewport_matches_in(&matches, 2, 10), &matches[1..2]);
}

#[gpui::test]
async fn viewport_matches_reads_synced_scrollback_offset_from_terminal(cx: &mut TestAppContext) {
    let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
    let (_pane, terminal, _terminal_view) =
        super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
    let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
    cx.update(|window, cx| {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = window.draw(cx);
    });
    cx.run_until_parked();

    let output = (0..100)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    cx.update(|window, cx| {
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(output.as_bytes(), cx);
            terminal.sync(window, cx);
        });
    });
    let screen_lines = terminal.read_with(&cx, |terminal, _| terminal.last_content.screen_lines);
    assert!(screen_lines > 20, "expected scrollback-sized terminal");
    let scrollback = 5usize;
    let viewport_start = -(scrollback as i32);
    let viewport_end = screen_lines as i32 - 1 - scrollback as i32;
    let matches = vec![
        range(viewport_start - 3, 0, viewport_start - 2, 0),
        range(viewport_start - 1, 0, viewport_start, 2),
        range(viewport_start + 1, 0, viewport_start + 2, 0),
        range(2, 0, 4, 0),
        range(viewport_end, 0, viewport_end + 2, 0),
        range(viewport_end + 3, 0, viewport_end + 4, 0),
    ];
    assert!(matches_are_sorted_and_disjoint(&matches));

    cx.update(|window, cx| {
        terminal.update(cx, |terminal, cx| {
            terminal.scroll_up_by(scrollback);
            terminal.sync(window, cx);
            assert_eq!(terminal.last_content.display_offset, scrollback);
            terminal.matches = matches.clone();
        });
    });
    terminal.read_with(&cx, |terminal, _| {
        assert_eq!(terminal.matches, matches);
        assert_eq!(viewport_matches(terminal), &matches[1..5]);
    });

    cx.update(|window, cx| {
        terminal.update(cx, |terminal, cx| {
            terminal.activate_match(4);
            terminal.sync(window, cx);
        });
    });
    terminal.read_with(&cx, |terminal, _| {
        assert_eq!(terminal.matches, matches);
        assert!(terminal.selection_text().is_some());
    });
}

#[gpui::test]
async fn update_matches_preserves_full_sorted_matches_for_navigation(cx: &mut TestAppContext) {
    let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
    let (_pane, terminal, terminal_view) =
        super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
    let matches = (0..200)
        .map(|index| range(index * 2, 0, index * 2, 4))
        .collect::<Vec<_>>();
    assert!(matches_are_sorted_and_disjoint(&matches));

    window_handle
        .update(cx, |_, window, cx| {
            terminal_view.update(cx, |view, cx| {
                view.update_matches(&matches, None, SearchToken::default(), window, cx);
            });
        })
        .unwrap();
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.matches, matches);
    });
}

#[gpui::test]
async fn replacing_output_resets_view_scrolling_hover_and_search(cx: &mut TestAppContext) {
    let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
    let (_pane, terminal, terminal_view) =
        super::tests::add_display_only_terminal(&project, window_handle, false, true, cx);
    let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
    terminal.update(&mut cx, |terminal, cx| {
        terminal.write_raw_output(b"\x1b[1 q", cx);
    });
    cx.run_until_parked();
    assert!(terminal_view.read_with(&cx, |view, _| view.blinking_terminal_enabled));
    cx.update(|_, cx| {
        terminal_view.update(cx, |view, _| {
            view.scroll_top = px(25.);
            view.scroll_handle.future_display_offset.set(Some(3));
            view.hover = Some(HoverTarget {
                tooltip: "stale".into(),
                hovered_word: HoveredWord {
                    word: "stale".into(),
                    word_match: Range::new(terminal::Point::new(0, 0), terminal::Point::new(0, 5)),
                    id: 0,
                },
            });
        });
        terminal.update(cx, |terminal, cx| {
            terminal.write_raw_output(b"old", cx);
            terminal.matches.push(Range::new(
                terminal::Point::new(0, 0),
                terminal::Point::new(0, 3),
            ));
            terminal
                .replace_display_output(b"new", cx)
                .expect("replace");
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = terminal_view.read(cx);
        assert_eq!(view.scroll_top, Pixels::ZERO);
        assert!(view.scroll_handle.future_display_offset.get().is_none());
        assert!(view.hover.is_none());
        assert!(view.is_read_only());
        assert!(!view.blinking_terminal_enabled);
        assert!(terminal.read(cx).matches.is_empty());
    });
}

#[cfg(unix)]
#[gpui::test]
async fn deserialize_restores_saved_cwd_and_title(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let connection = db::AppDatabase::test_new().0;
    cx.update(|cx| cx.set_global(db::AppDatabase(connection)));
    let (_fake_project, workspace, window_handle) = super::tests::init_test_with_window(cx).await;
    let project = Project::test(project::RealFs::new(None, cx.executor()), [], cx).await;
    let tree = util::test::TempTree::new(serde_json::json!({ "terminal-cwd": {} }));
    let cwd = tree.path().canonicalize().unwrap().join("terminal-cwd");
    let workspace_id = WorkspaceId::from_i64(77);
    let item_id = 123;
    let db = cx.update(|cx| TerminalDb::global(cx));
    let insert_workspace = format!(
        "INSERT INTO workspaces(workspace_id, timestamp) VALUES ({}, CURRENT_TIMESTAMP)",
        i64::from(workspace_id)
    );
    db.write(move |connection| connection.exec(&insert_workspace)?())
        .await
        .unwrap();
    db.save_working_directory(item_id, workspace_id, cwd.clone())
        .await
        .unwrap();
    db.save_custom_title(item_id, workspace_id, Some("Saved title".into()))
        .await
        .unwrap();
    let deserialize_project = project.clone();
    let deserialize = window_handle
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().clone();
            TerminalView::deserialize(
                deserialize_project,
                workspace.downgrade(),
                workspace_id,
                item_id,
                window,
                cx,
            )
        })
        .unwrap();
    let terminal_view = deserialize.await.unwrap();
    assert_eq!(
        cx.read(|cx| terminal_view.read(cx).custom_title().map(str::to_string)),
        Some("Saved title".to_string())
    );
    let terminal = cx.read(|cx| terminal_view.read(cx).terminal().clone());
    super::tests::assert_opens_in(&terminal, &cwd, cx).await;
    let _ = (project, workspace, tree);
}

#[gpui::test]
async fn search_keeps_up_with_output_without_restarting_on_every_chunk(cx: &mut TestAppContext) {
    let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
    let (_pane, terminal, terminal_view) =
        super::tests::add_display_only_terminal(&project, window_handle, true, false, cx);
    let mut cx = VisualTestContext::from_window(window_handle.into(), cx);

    // Searches the way the search bar does: a new search replaces the one that is running.
    let searches = Rc::new(std::cell::Cell::new(0));
    let match_count = Rc::new(std::cell::Cell::new(0));
    let running_search = Rc::new(std::cell::RefCell::new(None));
    cx.update(|window, cx| {
        let query = Arc::new(
            SearchQuery::text(
                "needle",
                false,
                false,
                false,
                Default::default(),
                Default::default(),
                false,
                None,
            )
            .unwrap(),
        );
        let searches = searches.clone();
        let match_count = match_count.clone();
        window
            .subscribe(&terminal_view, cx, move |view, event, window, cx| {
                if let SearchEvent::MatchesInvalidated = event {
                    searches.set(searches.get() + 1);
                    let matches =
                        view.update(cx, |view, cx| view.find_matches(query.clone(), window, cx));
                    let match_count = match_count.clone();
                    running_search.replace(Some(cx.spawn(async move |_| {
                        let matches = matches.await;
                        assert!(
                            matches_are_sorted_and_disjoint(&matches),
                            "search results must stay sorted and disjoint"
                        );
                        match_count.set(matches.len());
                    })));
                }
            })
            .detach();
    });

    for _ in 0..100 {
        terminal.update(&mut cx, |terminal, cx| {
            terminal.write_output(b"needle\n", cx)
        });
        cx.executor().advance_clock(Duration::from_millis(5));
        cx.run_until_parked();
    }
    assert!(
        (2..=6).contains(&searches.get()),
        "half a second of output started {} searches",
        searches.get()
    );
    assert!(match_count.get() > 1, "no result while output arrives");

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(match_count.get(), 100);
}
