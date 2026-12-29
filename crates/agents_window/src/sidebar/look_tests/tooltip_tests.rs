use std::time::Duration;

use gpui::{Modifiers, Pixels, TestAppContext, px, size};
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

fn open_changes_panel(window: &mut TestWindow) {
    window.click("toggle-review");
    settle(window);
}

fn let_the_tooltip_delay_pass(window: &mut TestWindow) {
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.cx.run_until_parked();
    window.draw();
}

#[gpui::test]
async fn review_tooltip_does_not_appear_after_the_click_opens_the_changes(cx: &mut TestAppContext) {
    let mut window = with_changed_files(cx);
    let anchor = window.expect_bounds("review-changes").center();
    window
        .cx
        .simulate_mouse_move(anchor, None, Modifiers::none());
    window.cx.simulate_click(anchor, Modifiers::none());
    let_the_tooltip_delay_pass(&mut window);
    let after = window.expect_bounds("review-changes");
    assert!(
        !after.contains(&anchor),
        "the click moved the Review button away: {after:?} still holds {anchor:?}"
    );
    window.expect_bounds("inspector-changes");
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the pending Review tooltip does not appear where the button was after the click"
    );
}

#[gpui::test]
async fn expand_panel_tooltip_does_not_appear_after_the_click_expands_the_panel(
    cx: &mut TestAppContext,
) {
    let mut window = with_changed_files(cx);
    open_changes_panel(&mut window);
    let anchor = window.expect_bounds("inspector-expand").center();
    window
        .cx
        .simulate_mouse_move(anchor, None, Modifiers::none());
    window.cx.simulate_click(anchor, Modifiers::none());
    let_the_tooltip_delay_pass(&mut window);
    assert!(
        window.bounds("thread-island").is_none(),
        "the panel fills the window"
    );
    window.expect_bounds("inspector-expand");
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the pending Expand Panel tooltip does not appear after the click expanded the panel"
    );
}

#[gpui::test]
async fn a_tooltip_leaves_when_its_button_moves_out_from_under_the_pointer(
    cx: &mut TestAppContext,
) {
    let mut window = with_changed_files(cx);
    let anchor = show_tooltip_at(&mut window, "review-changes");
    let before = window.expect_bounds("review-changes");
    assert!(before.contains(&anchor));
    window.cx.dispatch_action(crate::ToggleReview);
    settle(&mut window);
    let after = window.expect_bounds("review-changes");
    assert!(
        !after.contains(&anchor),
        "opening the changes moved the Review button away: {after:?} still holds {anchor:?}"
    );
    window.expect_bounds("inspector-changes");
    assert_eq!(
        window.bounds(TOOLTIP),
        None,
        "the tooltip leaves as soon as its button is not under the pointer"
    );
}
