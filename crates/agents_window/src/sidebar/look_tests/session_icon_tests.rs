use std::collections::HashSet;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};

use crate::{
    saved_sessions_tests::restart,
    sidebar::tests::{TestWindow, silent_agent},
};

fn icon_of(window: &mut TestWindow, row_selector: &str) -> String {
    let row = window.expect_bounds(row_selector);
    window
        .cx
        .debug_bounds_with_prefix("thread-item-icon-")
        .into_iter()
        .find(|(_, bounds)| row.contains(&bounds.center()))
        .map(|(icon, _)| icon)
        .expect("the row paints its icon")
}

fn rows_name_their_icons(window: &mut TestWindow) {
    window.draw();
    assert!(
        !window
            .cx
            .debug_bounds_with_prefix("thread-item-icon-")
            .is_empty(),
        "every row names the icon it paints"
    );
}

#[gpui::test]
async fn sessions_have_varied_icons_of_their_own(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let mut ids = Vec::new();
    for project in ["/code/app", "/code/lib", "/code/tools"] {
        for number in 1..=4 {
            ids.push(window.add(project, &format!("work {number}")));
        }
    }
    window.draw();
    rows_name_their_icons(&mut window);

    let icons = ids
        .iter()
        .map(|id| icon_of(&mut window, &format!("agent-session-row-{id}")))
        .collect::<HashSet<_>>();
    assert!(
        icons
            .iter()
            .all(|icon| icon.starts_with("thread-item-icon-phosphor_")),
        "no row shows the agent's logo any more: {icons:?}"
    );
    assert!(
        icons.len() >= 6,
        "twelve sessions show more than a handful of icons: {icons:?}"
    );
}

#[gpui::test]
async fn a_session_keeps_its_icon_after_a_restart(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "kept icon");
    window.finish_turn(0);
    window.draw();
    rows_name_their_icons(&mut window);
    let before = icon_of(&mut window, &format!("agent-session-row-{id}"));
    assert!(
        before.starts_with("thread-item-icon-phosphor_"),
        "{before} is not a session icon"
    );

    let mut window = restart(window, silent_agent());
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(window.rows(), ["app", "  kept icon"]);
    assert_eq!(
        icon_of(&mut window, &format!("agent-session-row-{id}")),
        before,
        "the same stored session keeps its icon"
    );
}

#[gpui::test]
async fn the_switcher_and_the_history_show_the_same_icon(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|window, _| window.activate_window());
    let id = window.add("/code/app", "shared icon");
    window.add("/code/app", "another");
    window.finish_turn(0);
    window.finish_turn(1);
    window.draw();
    rows_name_their_icons(&mut window);
    let sidebar_icon = icon_of(&mut window, &format!("agent-session-row-{id}"));

    let header = window.expect_bounds("agents-session-header");
    let corner = header.origin + point(px(2.), px(2.));
    window
        .cx
        .simulate_mouse_move(corner, None, Modifiers::none());
    window
        .cx
        .simulate_mouse_down(corner, MouseButton::Left, Modifiers::none());
    window
        .cx
        .simulate_mouse_up(corner, MouseButton::Left, Modifiers::none());
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(
        icon_of(&mut window, &format!("session-switcher-entry-{id}")),
        sidebar_icon,
        "the switcher shows the session's icon"
    );

    window.press("escape");
    window.click("toggle-agents-history");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(
        icon_of(&mut window, &format!("agents-history-row-{id}")),
        sidebar_icon,
        "the history shows the session's icon"
    );
}
