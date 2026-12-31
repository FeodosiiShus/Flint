//! The Agents window at its smallest size, with the sidebar turned on.

use gpui::TestAppContext;

use crate::sidebar::tests::TestWindow;

#[gpui::test]
async fn at_the_smallest_window_the_session_controls_stay_in_reach(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add_in(
        "/code/app",
        "/trees/quiet-otter",
        Some("feature/a-branch-name"),
        "fix the build",
    );
    window.finish_turn(0);
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();

    let content = window.expect_bounds("agents-window-content");
    let composer = window.expect_bounds("thread-composer");
    let send = window.expect_bounds("ICON-ArrowUp");
    assert!(
        composer.contains(&send.origin) && composer.contains(&send.bottom_right()),
        "the send button {send:?} is outside the message card {composer:?}"
    );
    assert!(
        send.left() >= content.left() && send.right() <= content.right(),
        "the send button {send:?} is outside the session {content:?}"
    );
    let title_row = window.expect_bounds("agents-title-row");
    let close = window.expect_bounds("close-session");
    assert!(
        title_row.contains(&close.origin) && title_row.contains(&close.bottom_right()),
        "the × at {close:?} is outside the title row {title_row:?}"
    );
    assert!(
        close.right() <= title_row.right(),
        "the × at {close:?} touches or leaves the window {title_row:?}"
    );
    let footer = window.expect_bounds("session-footer");
    let branch = window.expect_bounds("footer-branch");
    assert!(
        footer.contains(&branch.origin) && footer.contains(&branch.bottom_right()),
        "the branch {branch:?} is outside the line under the card {footer:?}"
    );
    if let Some(usage) = window.bounds("footer-usage-details") {
        assert!(
            !usage.intersects(&branch),
            "Usage at {usage:?} covers the branch {branch:?}"
        );
    }
}

#[gpui::test]
async fn the_sidebar_comes_back_at_its_width_when_the_window_widens(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");
    let chosen = window.sidebar_width();
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "in the smallest window the sidebar gives way beside the session"
    );
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    window.draw();
    assert_eq!(
        window.sidebar_width(),
        chosen,
        "the sidebar is as it was before the window narrowed"
    );
    assert!(
        window.bounds("hide-agents-sidebar").is_some(),
        "the sidebar is shown again"
    );
}

#[gpui::test]
async fn the_sidebar_button_shows_the_list_alone_in_the_smallest_window(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "beside the session the sidebar gives way"
    );

    window.click("show-agents-sidebar");
    let sidebar = window.expect_bounds("agents-window-sidebar");
    let content = window.expect_bounds("agents-window-content");
    assert!(
        sidebar.right() <= content.left()
            || sidebar.left() >= content.left() && sidebar.left() < content.right(),
        "the sidebar {sidebar:?} does not stand alone or over the session {content:?}"
    );
    if let Some(send) = window.bounds("ICON-ArrowUp") {
        assert!(
            send.left() >= gpui::px(0.) && send.right() <= gpui::px(360.),
            "the send button {send:?} is outside the window"
        );
    }

    assert_eq!(window.active(), Some(second));
    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(window.active(), Some(first));
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "picking a session leads back to it"
    );
}

#[gpui::test]
async fn the_sidebar_stays_beside_the_session_while_both_fit(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    let metrics = window.cx.update(|_, cx| ui::IslandMetrics::current(cx));
    // The narrowest sidebar (200) and the narrowest session (360) beside each other.
    let narrowest = metrics.column_gap * 2. + metrics.gap + gpui::px(200.) + gpui::px(360.);
    for width in [narrowest, narrowest + gpui::px(200.)] {
        window.cx.simulate_resize(gpui::size(width, gpui::px(600.)));
        window.draw();
        let sidebar = window.expect_bounds("agents-window-sidebar");
        let content = window.expect_bounds("agents-window-content");
        assert!(
            sidebar.right() <= content.left(),
            "at {width:?} the sidebar {sidebar:?} stands beside the session {content:?}"
        );
        assert!(
            content.size.width >= gpui::px(360.),
            "at {width:?} the session keeps its minimum: {content:?}"
        );
    }
    window
        .cx
        .simulate_resize(gpui::size(narrowest - gpui::px(1.), gpui::px(600.)));
    window.draw();
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "one point narrower and the sidebar gives way beside the session"
    );
    let content = window.expect_bounds("agents-window-content");
    assert!(
        content.size.width >= gpui::px(360.),
        "the session keeps its minimum: {content:?}"
    );
}

#[gpui::test]
async fn the_sidebar_button_in_a_narrow_window_leads_back_and_forth(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(400.), gpui::px(600.)));
    window.draw();
    assert_eq!(window.bounds("agents-window-sidebar"), None);

    window.click("show-agents-sidebar");
    let sidebar = window.expect_bounds("agents-window-sidebar");
    let content = window.expect_bounds("agents-window-content");
    assert!(
        sidebar.left() >= content.left() && sidebar.left() < content.right(),
        "the list covers the session: {sidebar:?} over {content:?}"
    );
    assert!(window.bounds("show-agents-sidebar").is_some());

    window.click("show-agents-sidebar");
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "pressing the button again leads back to the session"
    );
    window.click("show-agents-sidebar");
    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(window.active(), Some(first));
    assert_eq!(window.bounds("agents-window-sidebar"), None);
}

#[gpui::test]
async fn a_narrow_window_does_not_change_what_was_saved_about_the_sidebar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    window.add("/code/app", "second");
    // The sidebar turned off in a wide window, and its chosen width.
    window.drag_sidebar_edge_to(gpui::px(320.));
    let chosen = window.sidebar_width();
    window.click("hide-agents-sidebar");
    assert!(window.stored(crate::SIDEBAR_HIDDEN_KEY).is_some());

    // In the smallest window the button still shows the list, without saving anything.
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    window.click("show-agents-sidebar");
    assert!(window.bounds("agents-window-sidebar").is_some());
    assert!(
        window.stored(crate::SIDEBAR_HIDDEN_KEY).is_some(),
        "showing the list over the session in a narrow window is not saved"
    );
    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(window.bounds("agents-window-sidebar"), None);

    // Wide again, the sidebar is as it was left: hidden, at its chosen width once shown.
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    window.draw();
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.click("show-agents-sidebar");
    assert_eq!(window.sidebar_width(), chosen);
}

#[gpui::test]
async fn the_window_keys_open_the_list_in_the_smallest_window(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "beside the session the sidebar gives way"
    );

    window.press("cmd-alt-;");
    window.expect_bounds("agents-window-sidebar");
    assert!(
        window.filter_is_focused(),
        "searching shows the list over the session"
    );
    window.type_text("fir");
    assert_eq!(window.filter_text(), "fir");
    window.press("escape");
    window.press("escape");

    window.press("cmd-shift-h");
    window.expect_bounds("agents-window-sidebar");
    window.expect_bounds("agents-history");
    assert!(
        window.history_filter_is_focused(),
        "history opens over the session"
    );
    window.press("cmd-shift-h");

    window.press("f2");
    window.expect_bounds("agents-window-sidebar");
    window.expect_bounds("agent-session-title-editor");
    assert_eq!(window.active(), Some(second));
    window.press("escape");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    window.click(&format!("agent-session-row-{second}"));
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "picking a session leads back to it"
    );
}

#[gpui::test]
async fn widening_with_the_list_over_the_session_restores_what_was_saved(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");

    // Saved shown: the list over the session must not stay over a wide window.
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    window.draw();
    let sidebar = window.expect_bounds("agents-window-sidebar");
    let content = window.expect_bounds("agents-window-content");
    assert!(
        sidebar.right() <= content.left(),
        "wide again the list stands beside the session: {sidebar:?} beside {content:?}"
    );
    assert!(window.bounds("hide-agents-sidebar").is_some());
    assert_eq!(window.stored(crate::SIDEBAR_HIDDEN_KEY), None);

    // Saved hidden: widening must not leave the list floating over the session.
    window.click("hide-agents-sidebar");
    assert!(window.stored(crate::SIDEBAR_HIDDEN_KEY).is_some());
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    window.draw();
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "wide again the sidebar is as it was left: hidden"
    );
    window.click("show-agents-sidebar");
    let sidebar = window.expect_bounds("agents-window-sidebar");
    let content = window.expect_bounds("agents-window-content");
    assert!(sidebar.right() <= content.left());
    assert_eq!(window.stored(crate::SIDEBAR_HIDDEN_KEY), None);
}

#[gpui::test]
async fn a_finished_session_marks_the_button_while_the_list_is_squeezed_out(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(window.bounds("agents-window-sidebar"), None);

    window.finish_turn(0);
    window.view.read_with(&window.cx, |this, _| {
        assert!(
            this.hidden_sidebar_wants_attention,
            "a session finished out of sight"
        );
    });
    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
}

#[gpui::test]
async fn stepping_to_another_session_leads_back_from_the_list_over_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(window.bounds("agents-window-sidebar"), None);

    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
    window.press("cmd-}");
    assert_eq!(window.active(), Some(first), "the next session is shown");
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "stepping to a session leads back to it"
    );

    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
    window.press("cmd-{");
    assert_eq!(
        window.active(),
        Some(second),
        "the previous session is shown"
    );
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "stepping back to a session leads back to it"
    );
}

#[gpui::test]
async fn archiving_the_shown_session_from_the_list_leads_back_to_the_next_one(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window.finish_turn(0);
    window.finish_turn(1);
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();
    assert_eq!(window.bounds("agents-window-sidebar"), None);

    // The list over the session, with its keyboard focus in the list.
    window.press("cmd-alt-;");
    window.expect_bounds("agents-window-sidebar");
    assert!(window.filter_is_focused(), "searching shows the list");
    window.press("down down");
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  second"),
        "the shown session is selected"
    );
    assert!(
        !window.filter_is_focused(),
        "the keyboard is in the list, not in its search"
    );
    assert_eq!(
        window.active(),
        Some(second),
        "the selected session is shown"
    );

    window.press("shift-backspace");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(
        window.active(),
        Some(first),
        "the next session takes the shown one's place"
    );
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "archiving from the list leads back to the session that takes its place"
    );
}

#[gpui::test]
async fn starting_a_session_leads_back_from_the_list_over_the_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(360.), gpui::px(240.)));
    window.draw();

    window.click("show-agents-sidebar");
    window.expect_bounds("agents-window-sidebar");
    window.press("cmd-n");
    assert_eq!(window.active(), None, "a new session starts");
    assert_eq!(
        window.bounds("agents-window-sidebar"),
        None,
        "the list no longer covers the start page"
    );
}
