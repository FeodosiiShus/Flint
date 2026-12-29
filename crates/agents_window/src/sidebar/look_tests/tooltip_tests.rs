use std::time::Duration;

use gpui::{Modifiers, Pixels, TestAppContext, point, px, size};
use workspace::AppState;

use crate::sidebar::tests::TestWindow;

const TOOLTIP: &str = "SURFACE-Tooltip";

fn with_changed_files(cx: &mut TestAppContext) -> TestWindow {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    window.add("/code/app", "one");
    window.view.update(&mut window.cx, |this, cx| {
        let thread = this
            .active_session()
            .expect("the session is shown")
            .thread
            .clone();
        thread.update(cx, |thread, cx| {
            thread.set_changed_texts(&[("/code/app/a.rs", None, "line\n")], cx);
        });
    });
    window.cx.run_until_parked();
    window.draw();
    window
}

fn settle(window: &mut TestWindow) {
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
}

fn show_tooltip_at(window: &mut TestWindow, selector: &str) -> gpui::Point<Pixels> {
    window.draw();
    let anchor = window.expect_bounds(selector).center();
    window
        .cx
        .simulate_mouse_move(anchor, None, Modifiers::none());
    window.draw();
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.cx.run_until_parked();
    window.draw();
    assert!(
        window.bounds(TOOLTIP).is_some(),
        "{selector} shows its tooltip over the pointer"
    );
    anchor
}

fn drift_into_tooltip(window: &mut TestWindow, anchor: gpui::Point<Pixels>) -> gpui::Point<Pixels> {
    let tooltip = window.expect_bounds(TOOLTIP);
    let horizontal = if tooltip.center().x > anchor.x {
        px(2.)
    } else {
        px(-2.)
    };
    let vertical = if tooltip.center().y > anchor.y {
        px(2.)
    } else {
        px(-2.)
    };
    let drifted = anchor + point(horizontal, vertical);
    window
        .cx
        .simulate_mouse_move(drifted, None, Modifiers::none());
    window.draw();
    assert!(
        window.bounds(TOOLTIP).is_some(),
        "a small move within the button keeps the tooltip"
    );
    drifted
}

fn open_changes_panel(window: &mut TestWindow) {
    window.click("toggle-review");
    settle(window);
}

#[gpui::test]
async fn review_tooltip_closes_when_the_click_takes_its_button_away(cx: &mut TestAppContext) {
    let mut window = with_changed_files(cx);
    let anchor = show_tooltip_at(&mut window, "review-changes");
    let click = drift_into_tooltip(&mut window, anchor);
    let before = window.expect_bounds("review-changes");
    assert!(before.contains(&click));
    window.cx.simulate_click(click, Modifiers::none());
    settle(&mut window);
    let after = window.expect_bounds("review-changes");
    assert!(
        !after.contains(&click),
        "opening the changes moved the Review button away: {after:?} still holds {click:?}"
    );
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the Review tooltip does not stay where its button was"
    );
    window.expect_bounds("inspector-changes");
}

#[gpui::test]
async fn expand_panel_tooltip_closes_on_the_click(cx: &mut TestAppContext) {
    let mut window = with_changed_files(cx);
    open_changes_panel(&mut window);
    window.expect_bounds("inspector-expand");
    let anchor = show_tooltip_at(&mut window, "inspector-expand");
    let click = drift_into_tooltip(&mut window, anchor);
    let before = window.expect_bounds("inspector-expand");
    assert!(before.contains(&click));
    window.cx.simulate_click(click, Modifiers::none());
    settle(&mut window);
    window.expect_bounds("inspector-expand");
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the Expand Panel tooltip does not stay on screen after the click"
    );
    assert!(
        window.bounds("thread-island").is_none(),
        "the panel fills the window"
    );
}

#[gpui::test]
async fn a_tooltip_leaves_when_its_button_moves_out_from_under_the_pointer(
    cx: &mut TestAppContext,
) {
    let mut window = with_changed_files(cx);
    open_changes_panel(&mut window);
    let anchor = show_tooltip_at(&mut window, "inspector-expand");
    let before = window.expect_bounds("inspector-expand");
    assert!(before.contains(&anchor));
    window.cx.simulate_resize(size(px(1400.), px(900.)));
    window.draw();
    settle(&mut window);
    let after = window.expect_bounds("inspector-expand");
    assert!(
        !after.contains(&anchor),
        "resizing moved the toggle away from the pointer: {after:?} still holds {anchor:?}"
    );
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the tooltip leaves as soon as its button is not under the pointer"
    );
}
