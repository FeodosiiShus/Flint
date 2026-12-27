use std::time::Duration;

use db::kvp::KeyValueStore;
use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, TestAppContext, point, px, size,
};
use ui::IslandMetrics;
use workspace::AppState;

use crate::sidebar::tests::TestWindow;

const HANDLE: &str = "agents-review-resize-handle";
const SHARE_KEY: &str = "agents_window_review_share";

/// A wide window with a session whose changes are open beside the conversation.
fn with_review(cx: &mut TestAppContext) -> TestWindow {
    let mut window = TestWindow::new(cx);
    // Without it no panel opens.
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    let session = window.add("/code/app", "one");
    window.click(&format!("agent-session-row-{session}"));
    window.click("toggle-review");
    settle(&mut window);
    window
}

fn settle(window: &mut TestWindow) {
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
}

fn panel_width(window: &mut TestWindow) -> Pixels {
    settle(window);
    window.expect_bounds("review-slot").size.width
}

fn drag_handle_by(window: &mut TestWindow, distance: Pixels) {
    window.draw();
    let start = window.expect_bounds(HANDLE).center();
    let end = start + point(distance, px(0.));
    window
        .cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    for position in [start + point(px(-8.), px(0.)), end] {
        window
            .cx
            .simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
    }
    window
        .cx
        .simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
async fn dragging_the_divider_resizes_the_changes(cx: &mut TestAppContext) {
    let mut window = with_review(cx);
    let before = panel_width(&mut window);
    drag_handle_by(&mut window, px(-200.));
    let wider = panel_width(&mut window);
    assert!(
        (wider - before - px(200.)).abs() < px(8.),
        "{before:?} became {wider:?}"
    );

    drag_handle_by(&mut window, px(-2000.));
    let widest = panel_width(&mut window);
    let conversation = window.expect_bounds("thread-island").size.width;
    assert_eq!(conversation, px(360.), "the conversation keeps its room");
    assert!(widest > wider);

    let edge = window.expect_bounds(HANDLE).center();
    for click_count in [1, 2] {
        window.cx.simulate_event(MouseDownEvent {
            position: edge,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(MouseUpEvent {
            position: edge,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
    }
    assert_eq!(panel_width(&mut window), before, "a double click resets it");
}

#[gpui::test]
async fn the_chosen_width_of_the_changes_is_remembered(cx: &mut TestAppContext) {
    let mut window = with_review(cx);
    drag_handle_by(&mut window, px(-200.));
    let chosen = panel_width(&mut window);
    assert!(window.stored(SHARE_KEY).is_some(), "it is written");
    window.click("toggle-review");
    settle(&mut window);
    window.click("toggle-review");
    assert_eq!(panel_width(&mut window), chosen);
}

#[gpui::test]
async fn expanding_the_changes_covers_the_conversation(cx: &mut TestAppContext) {
    let mut window = with_review(cx);
    let before = panel_width(&mut window);
    let gap = window
        .cx
        .update(|_, cx| IslandMetrics::current(cx).column_gap);
    let conversation = window.expect_bounds("thread-island").size.width;

    window.click("inspector-expand");
    assert_eq!(panel_width(&mut window), before + gap + conversation);
    assert!(window.bounds("thread-island").is_none());
    assert!(window.bounds(HANDLE).is_none());

    window.click("inspector-expand");
    assert_eq!(panel_width(&mut window), before);
    assert!(window.bounds("thread-island").is_some());
}

#[gpui::test]
async fn hiding_the_sidebar_widens_the_changes(cx: &mut TestAppContext) {
    let mut window = with_review(cx);
    let before = panel_width(&mut window);
    window.click("hide-agents-sidebar");
    settle(&mut window);
    let after = panel_width(&mut window);
    assert!(after > before, "{before:?} became {after:?}");
}

/// As after a restart: nothing of the choice is in memory, only in the store.
#[gpui::test]
async fn a_width_stored_before_the_restart_is_used(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    let store = window.cx.update(|_, cx| KeyValueStore::global(cx));
    futures::executor::block_on(store.write_kvp(SHARE_KEY.to_string(), "0.6".to_string()))
        .expect("the width is written");
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    let session = window.add("/code/app", "one");
    window.click(&format!("agent-session-row-{session}"));
    window.click("toggle-review");

    let width = panel_width(&mut window);
    let gap = window
        .cx
        .update(|_, cx| IslandMetrics::current(cx).column_gap);
    let room = width + gap + window.expect_bounds("thread-island").size.width;
    assert!((width - room * 0.6).abs() < px(1.), "{width:?} of {room:?}");
}
