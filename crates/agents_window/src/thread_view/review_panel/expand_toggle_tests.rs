use std::time::Duration;

use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, TestAppContext, px, size,
};
use workspace::AppState;

use crate::sidebar::tests::TestWindow;

fn open_changes_through_shortcut(cx: &mut TestAppContext) -> TestWindow {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    window.add("/code/app", "one");
    window.draw();
    window.press("cmd-shift-r");
    settle_expand_click(&mut window);
    window
}

fn settle_expand_click(window: &mut TestWindow) {
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
}

fn changes_panel_width(window: &mut TestWindow) -> Pixels {
    settle_expand_click(window);
    window.expect_bounds("review-slot").size.width
}

fn point_at_expand_and_click(window: &mut TestWindow) -> gpui::Point<Pixels> {
    let position = window.expect_bounds("inspector-expand").center();
    window
        .cx
        .simulate_mouse_move(position, None, Modifiers::none());
    window.draw();
    window.cx.simulate_click(position, Modifiers::none());
    settle_expand_click(window);
    position
}

#[gpui::test]
async fn a_second_click_at_expand_restores_the_panel_instead_of_closing_it(
    cx: &mut TestAppContext,
) {
    let mut window = open_changes_through_shortcut(cx);
    let before = changes_panel_width(&mut window);
    let toggle_position = point_at_expand_and_click(&mut window);
    assert!(
        window.bounds("thread-island").is_none(),
        "the panel expands"
    );

    window.cx.simulate_click(toggle_position, Modifiers::none());
    settle_expand_click(&mut window);

    assert!(
        window.bounds("agents-inspector").is_some(),
        "the panel stays open"
    );
    assert!(
        window.bounds("thread-island").is_some(),
        "the conversation is back beside the panel"
    );
    assert_eq!(changes_panel_width(&mut window), before);
}

#[gpui::test]
async fn double_clicking_expand_restores_the_panel_instead_of_closing_it(cx: &mut TestAppContext) {
    let mut window = open_changes_through_shortcut(cx);
    let before = changes_panel_width(&mut window);
    let toggle_position = window.expect_bounds("inspector-expand").center();
    window
        .cx
        .simulate_mouse_move(toggle_position, None, Modifiers::none());
    window.draw();

    for click_count in [1, 2] {
        window.cx.simulate_event(MouseDownEvent {
            position: toggle_position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(MouseUpEvent {
            position: toggle_position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
        settle_expand_click(&mut window);
    }

    assert!(
        window.bounds("agents-inspector").is_some(),
        "the panel stays open"
    );
    assert!(
        window.bounds("thread-island").is_some(),
        "the conversation is back beside the panel"
    );
    assert_eq!(changes_panel_width(&mut window), before);
}

#[gpui::test]
async fn expanding_keeps_the_toggle_in_place_with_close_beside_it(cx: &mut TestAppContext) {
    let mut window = open_changes_through_shortcut(cx);
    let toggle = window.expect_bounds("inspector-expand");

    point_at_expand_and_click(&mut window);

    let restore = window.expect_bounds("inspector-expand");
    let close = window.expect_bounds("inspector-close");
    assert_eq!(restore, toggle, "the toggle stays at its place");
    assert!(
        close.right() <= restore.left() || restore.right() <= close.left(),
        "the close button is beside the toggle, not under it: {close:?} and {restore:?}"
    );
}
