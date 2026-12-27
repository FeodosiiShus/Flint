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
        let fill = Some(ui::light_fill(ui::PRESSED_FILL_OPACITY, cx));
        let scale = window.scale_factor();
        window.painted_quads().into_iter().any(|quad| {
            quad.background.as_solid() == fill && quad.bounds == bounds.scale(scale)
        })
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
        assert_eq!(bounds.size, size(px(32.), px(28.)), "{selector}");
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
    assert_eq!(actions.right(), px(720.) - ui::SIDEBAR_INSET);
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
async fn without_a_session_everything_keeps_its_place_and_does_nothing(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    let parts = BUTTONS;
    let without = parts.map(|part| window.expect_bounds(part));
    for part in ["agents-session-header", "toggle-review", "close-session"] {
        window.click(part);
        assert!(!window.cx.has_pending_prompt(), "{part}");
        assert!(
            window
                .view
                .read_with(&window.cx, |this, _| this.session_switcher.is_none()),
            "{part}"
        );
    }
    window.add("/code/app", "first");
    window.draw();
    assert_eq!(parts.map(|part| window.expect_bounds(part)), without);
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
    let agent = window.launcher.agents.lock()[0].clone();
    agent.update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/a.rs",
                "oldText": "a", "newText": "b"}]}),
    );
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
async fn zz_probe(cx: &mut TestAppContext) {
    let mut window = active_window(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "first");
    window.draw();
    let state = |window: &mut TestWindow, label: &str| {
        let view = window.view.clone();
        window.cx.update(|window, cx| {
            let focused = window.focused(cx).is_some();
            let active = window.is_window_active();
            let this = view.read(cx);
            eprintln!(
                "PROBE {label}: active {active} focused {focused} session {:?} content {} switcher {} review {}",
                this.active_session,
                this.content_session().is_some(),
                this.session_switcher.is_some(),
                this.active_session().is_some_and(|s| s.view.read(cx).review_open),
            );
        });
    };
    state(&mut window, "start");
    window.click("browse-session-files");
    state(&mut window, "after browse");
    window.click("browse-session-files");
    state(&mut window, "after browse 2");
    window.click("agents-session-header");
    state(&mut window, "after title");
    window.cx.update(|window, cx| {
        window.dispatch_action(Box::new(zed_actions::agents_window::ToggleSessionSwitcher::default()), cx)
    });
    window.draw();
    state(&mut window, "after dispatch");
}
