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
