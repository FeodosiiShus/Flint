use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    VisualContext as _, point, px, size,
};
use serde_json::json;
use workspace::{AppState, MultiWorkspace};

use crate::sidebar::tests::TestWindow;

/// A window in which the panels and the code window can open. The fade of an inactive window
/// would hide which fill a button has.
fn active_window(cx: &mut TestAppContext) -> TestWindow {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    window.cx.update(|window, cx| {
        AppState::set_global(app_state, cx);
        window.activate_window();
    });
    window.draw();
    window
}

const BUTTONS: [&str; 4] = [
    "toggle-review",
    "browse-session-files",
    "open-session-folder",
    "close-session",
];

fn corners(bounds: Bounds<Pixels>) -> [Point<Pixels>; 2] {
    let inset = point(px(1.), px(1.));
    [bounds.origin + inset, bounds.bottom_right() - inset]
}

fn click_at(window: &mut TestWindow, position: Point<Pixels>) {
    window
        .cx
        .simulate_mouse_move(position, None, Modifiers::none());
    window.cx.simulate_click(position, Modifiers::none());
    window.draw();
}

fn accessibility_labels(window: &mut TestWindow) -> String {
    window.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .iter()
            .filter_map(|node| node.label())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn review_open(window: &TestWindow) -> bool {
    window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .expect("a session is shown")
            .view
            .read(cx)
            .review_open
    })
}

fn is_filled(window: &mut TestWindow, selector: &str) -> bool {
    window
        .cx
        .simulate_mouse_move(point(px(1.), px(700.)), None, Modifiers::none());
    window.draw();
    let bounds = window.expect_bounds(selector);
    window.cx.update(|window, cx| {
        let fill = Some(ui::window_fills(cx).open);
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .any(|quad| quad.background.as_solid() == fill && quad.bounds == bounds.scale(scale))
    })
}

fn is_outlined(window: &mut TestWindow, selector: &str) -> bool {
    window.draw();
    let bounds = window.expect_bounds(selector);
    window.cx.update(|window, cx| {
        let edge = ui::separator_color(cx);
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .any(|quad| quad.border_color == edge && quad.bounds == bounds.scale(scale))
    })
}

#[gpui::test]
async fn every_button_is_hit_at_the_corners_of_its_box(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "first");
    window.draw();

    for selector in BUTTONS {
        let bounds = window.expect_bounds(selector);
        assert_eq!(bounds.size, size(px(28.), px(28.)), "{selector}");
    }
    for corner in corners(window.expect_bounds("toggle-review")) {
        let was_open = review_open(&window);
        click_at(&mut window, corner);
        assert_ne!(
            review_open(&window),
            was_open,
            "Review Changes at {corner:?}"
        );
    }
    for corner in corners(window.expect_bounds("browse-session-files")) {
        let was_filled = is_filled(&mut window, "browse-session-files");
        click_at(&mut window, corner);
        assert_ne!(
            is_filled(&mut window, "browse-session-files"),
            was_filled,
            "Browse Files at {corner:?}"
        );
    }
    for corner in corners(window.expect_bounds("close-session")) {
        click_at(&mut window, corner);
        assert!(
            window.cx.has_pending_prompt(),
            "Close Session at {corner:?}"
        );
        window.cx.simulate_prompt_answer("Cancel");
        window.draw();
    }
}

#[gpui::test]
async fn open_in_editor_is_hit_at_the_corners_of_its_box(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window
        .app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "a\n"}))
        .await;
    window.add("/code/app", "first");
    window.draw();
    for index in 0..2 {
        let corner = corners(window.expect_bounds("open-session-folder"))[index];
        click_at(&mut window, corner);
        let opened: Vec<_> = window.cx.update(|_, cx| {
            cx.windows()
                .into_iter()
                .filter_map(|handle| handle.downcast::<MultiWorkspace>())
                .collect()
        });
        assert_eq!(opened.len(), 1, "Open in Editor at {corner:?}");
        for handle in opened {
            handle
                .update(&mut window.cx, |_, window, _| window.remove_window())
                .expect("the code window is open");
        }
        window.cx.run_until_parked();
    }
}

#[gpui::test]
async fn the_panel_buttons_are_filled_while_what_they_show_is_open(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "first");
    window.draw();
    assert!(!is_filled(&mut window, "toggle-review"));
    assert!(!is_filled(&mut window, "browse-session-files"));

    window.click("browse-session-files");
    assert!(is_filled(&mut window, "toggle-review"));
    assert!(is_filled(&mut window, "browse-session-files"));

    window.click("browse-session-files");
    assert!(!is_filled(&mut window, "browse-session-files"));
}

#[gpui::test]
async fn a_click_on_the_title_opens_the_list_of_sessions(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    // The list only opens when there is another session to go to.
    window.add("/code/app", "second");
    window.draw();
    for index in 0..2 {
        let corner = corners(window.expect_bounds("agents-session-header"))[index];
        click_at(&mut window, corner);
        assert!(
            window
                .view
                .read_with(&window.cx, |this, _| this.session_switcher.is_some()),
            "at {corner:?}"
        );
        window.press("escape");
    }
}

#[gpui::test]
async fn a_long_title_ends_before_the_actions_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add(
        "/code/app",
        "a session title long enough to push every control out of a narrow title row",
    );
    window.cx.simulate_resize(size(px(720.), px(440.)));
    window.draw();
    let title = window.expect_bounds("agents-session-header");
    let actions = window.expect_bounds("agents-session-actions");
    assert!(actions.left() - title.right() >= ui::TITLE_ROW_MIN_GAP);
    assert_eq!(actions.right(), px(720.) - ui::TITLE_ROW_EDGE_PADDING);
}

#[gpui::test]
async fn nothing_in_the_title_row_moves_under_the_mouse(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    window.draw();
    let parts = [
        "agents-session-header",
        "agents-session-actions",
        "toggle-review",
        "browse-session-files",
        "open-session-folder",
        "close-session",
    ];
    let at_rest = parts.map(|part| window.expect_bounds(part));
    for part in parts {
        window.hover(part);
        assert_eq!(
            parts.map(|part| window.expect_bounds(part)),
            at_rest,
            "{part}"
        );
    }
}

#[gpui::test]
async fn without_a_session_the_row_has_no_title_and_no_actions(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    let parts = [
        "agents-session-header",
        "agents-session-actions",
        "toggle-review",
        "browse-session-files",
        "open-session-folder",
        "close-session",
    ];
    for part in parts {
        assert!(window.cx.debug_bounds(part).is_none(), "{part}");
    }
    window.add("/code/app", "first");
    window.draw();
    for part in parts {
        assert!(window.cx.debug_bounds(part).is_some(), "{part}");
    }
}

#[gpui::test]
async fn the_buttons_stand_as_far_in_as_those_of_the_code_window(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    window.draw();
    let sidebar = window.expect_bounds("hide-agents-sidebar");
    let new_session = window.expect_bounds("new-agent-session");
    assert_eq!(sidebar.size.width, ui::TITLE_ROW_BUTTON_SIDE);
    assert_eq!(
        new_session.left() - sidebar.right(),
        ui::TITLE_ROW_BUTTON_GAP
    );
    if !cfg!(target_os = "macos") {
        assert_eq!(sidebar.left(), ui::TITLE_ROW_EDGE_PADDING);
    }
    let width = window.cx.update(|window, _| window.viewport_size().width);
    assert_eq!(
        window.expect_bounds("close-session").right(),
        width - ui::TITLE_ROW_EDGE_PADDING
    );
}

#[gpui::test]
async fn the_number_of_changes_moves_no_other_button(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    window.draw();
    let review = window.expect_bounds("toggle-review");
    let others = &BUTTONS[1..];
    let before: Vec<_> = others
        .iter()
        .map(|part| window.expect_bounds(part))
        .collect();
    window.view.update_in(&mut window.cx, |this, _window, cx| {
        let thread = this
            .active_session()
            .expect("the session is shown")
            .thread
            .clone();
        thread.update(cx, |thread, cx| {
            thread.set_changed_texts(&[("/code/app/a.rs", Some("a"), "b")], cx);
        });
    });
    window.cx.run_until_parked();
    window.draw();
    assert!(window.expect_bounds("toggle-review").size.width > review.size.width);
    let after: Vec<_> = others
        .iter()
        .map(|part| window.expect_bounds(part))
        .collect();
    assert_eq!(after, before);
}

#[gpui::test]
async fn only_the_free_room_of_the_title_row_moves_the_window(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    window.draw();
    let handle = window.cx.window_handle();
    let title = window.expect_bounds("agents-session-header");
    let actions = window.expect_bounds("agents-session-actions");
    let free = point((title.right() + actions.left()) / 2., title.center().y);
    let press = |window: &mut TestWindow, position: Point<Pixels>| {
        window
            .cx
            .simulate_mouse_move(position, None, Modifiers::none());
        window
            .cx
            .simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        let moved = position + point(px(4.), px(0.));
        window
            .cx
            .simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
        window
            .cx
            .simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        window.cx.run_until_parked();
    };
    let double_click = |window: &mut TestWindow, position: Point<Pixels>| {
        window
            .cx
            .simulate_mouse_move(position, None, Modifiers::none());
        for click_count in 1..=2 {
            window.cx.simulate_event(MouseDownEvent {
                position,
                button: MouseButton::Left,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            });
            window.cx.simulate_event(MouseUpEvent {
                position,
                button: MouseButton::Left,
                modifiers: Modifiers::none(),
                click_count,
            });
        }
        window.cx.run_until_parked();
    };

    let kept = BUTTONS[..2]
        .iter()
        .map(|part| window.expect_bounds(part).center())
        .chain([title.center()])
        .collect::<Vec<_>>();
    for position in kept {
        press(&mut window, position);
        double_click(&mut window, position);
        assert_eq!(
            window.cx.window_drag_requests(handle),
            (0, 0),
            "{position:?}"
        );
        window.press("escape");
    }
    press(&mut window, free);
    assert_eq!(window.cx.window_drag_requests(handle), (1, 0));
    double_click(&mut window, free);
    assert_eq!(window.cx.window_drag_requests(handle), (1, 1));
}

#[gpui::test]
async fn the_content_below_the_title_row_has_an_outline(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    assert!(is_outlined(&mut window, "agents-window-content"));
    window.add("/code/app", "first");
    window.draw();
    assert!(is_outlined(&mut window, "thread-island"));
}

#[gpui::test]
async fn the_open_session_names_its_agent_beside_the_title(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add("/code/app", "first");
    window.draw();

    assert!(
        window.bounds("agents-session-agent").is_some(),
        "the agent is named in the title row"
    );
    let agent = window.expect_bounds("agents-session-agent");
    let header = window.expect_bounds("agents-session-header");
    assert!(
        header.contains(&agent.center()),
        "the agent stands in the title: {agent:?} in {header:?}"
    );
    assert!(
        agent.size.width > px(20.),
        "the agent's name is painted whole: {agent:?}"
    );
    let labels = accessibility_labels(&mut window);
    assert!(
        labels.contains("Kiro CLI"),
        "the agent's name is the text in the title row: {labels}"
    );
}

#[gpui::test]
async fn the_open_claude_code_session_names_claude_code(cx: &mut TestAppContext) {
    let app_state = crate::saved_sessions_tests::app(cx).await;
    let launcher =
        crate::saved_sessions_tests::agent(crate::harness::Harness::ClaudeCode, |_, _| false);
    let mut window = crate::saved_sessions_tests::open(app_state, launcher, cx);
    crate::tests::window::add_session(
        &window.view,
        crate::harness::Harness::ClaudeCode,
        "first",
        &mut window.cx,
    );
    window.draw();

    let labels = accessibility_labels(&mut window);
    assert!(
        labels.contains("Claude Code"),
        "the agent's name is the text in the title row: {labels}"
    );
    assert!(!labels.contains("Kiro CLI"), "{labels}");
}

#[gpui::test]
async fn the_agent_name_stays_in_the_title_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add(
        "/code/app",
        "a session title long enough to push every control out of a narrow title row",
    );
    window.cx.simulate_resize(size(px(720.), px(440.)));
    window.draw();

    assert!(
        window.bounds("agents-session-agent").is_some(),
        "the agent is still named in a narrow window"
    );
    let agent = window.expect_bounds("agents-session-agent");
    let header = window.expect_bounds("agents-session-header");
    let actions = window.expect_bounds("agents-session-actions");
    assert!(
        header.contains(&agent.center()),
        "the agent stands in the title: {agent:?} in {header:?}"
    );
    assert!(
        agent.size.width > px(28.),
        "the agent's name stays readable at 720px: {agent:?}"
    );
    assert!(
        actions.left() - agent.right() >= ui::TITLE_ROW_MIN_GAP,
        "the agent ends before the actions: {agent:?} vs {actions:?}"
    );
}

#[gpui::test]
async fn the_agent_name_stays_readable_beside_a_long_title(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add(
        "/code/app",
        "a session title long enough to push every control out of a narrow title row and keep going",
    );
    window.draw();

    let agent = window.expect_bounds("agents-session-agent");
    assert!(
        agent.size.width > px(35.),
        "the agent's name stays readable beside a long title: {agent:?}"
    );
    let labels = accessibility_labels(&mut window);
    assert!(labels.contains("Kiro CLI"), "{labels}");
}

#[gpui::test]
async fn the_agent_name_gives_way_in_a_360px_window(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.add(
        "/code/app",
        "a session title long enough to push every control out of a narrow title row",
    );
    window.click("hide-agents-sidebar");
    window.cx.simulate_resize(size(px(360.), px(440.)));
    window.draw();

    assert!(
        window.bounds("agents-session-agent").is_some(),
        "the agent stands in the title row"
    );
    let agent = window.expect_bounds("agents-session-agent");
    let header = window.expect_bounds("agents-session-header");
    let actions = window.expect_bounds("agents-session-actions");
    assert!(
        header.contains(&agent.center()),
        "the agent is not pushed out of the title: {agent:?} in {header:?}"
    );
    assert!(
        agent.right() <= actions.left() - ui::TITLE_ROW_MIN_GAP,
        "the agent ends before the actions: {agent:?} vs {actions:?}"
    );
}
