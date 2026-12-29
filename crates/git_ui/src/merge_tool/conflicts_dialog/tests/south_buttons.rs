use gpui::{Bounds, Modifiers, Pixels};
use merge_diff::Side;

use super::*;

const CLOSE_SELECTOR: &str = "conflicts-close";
const ACCEPT_SELECTOR: &str = "conflicts-accept-and-finish";
const REVIEW_SELECTOR: &str = "conflicts-review-or-resolve";
const HEADER_CLOSE_SELECTOR: &str = "CLOSE_BUTTON-dismiss";

fn shown_bounds(open: &mut OpenDialog, selector: &'static str) -> Bounds<Pixels> {
    {
        let mut dialog_cx =
            VisualTestContext::from_window(open.dialog.window.into(), &open.harness.cx);
        dialog_cx.update(|window, cx| window.simulate_next_frame(cx));
        dialog_cx.run_until_parked();
    }
    open.dialog
        .debug_bounds(selector)
        .expect("the south button is drawn")
}

fn assert_same_edges(actual: Bounds<Pixels>, expected: Bounds<Pixels>, what: &str) {
    assert_close(actual.left().as_f32(), expected.left().as_f32(), what);
    assert_close(actual.right().as_f32(), expected.right().as_f32(), what);
}

#[gpui::test]
async fn south_buttons_keep_their_places_and_disable_the_review_button(cx: &mut TestAppContext) {
    let mut open = open_dialog(
        &[
            conflict("a.txt", AUTO_BASE, AUTO_OURS, AUTO_THEIRS),
            conflict("b.txt", AUTO_BASE, AUTO_OURS, AUTO_THEIRS),
        ],
        cx,
    )
    .await;

    select_file(&mut open, "a.txt");
    let close_unresolved = shown_bounds(&mut open, CLOSE_SELECTOR);
    let accept_unresolved = shown_bounds(&mut open, ACCEPT_SELECTOR);
    let review_unresolved = shown_bounds(&mut open, REVIEW_SELECTOR);

    open.dialog.accept(Side::Right);
    let close_before = shown_bounds(&mut open, CLOSE_SELECTOR);
    let accept_before = shown_bounds(&mut open, ACCEPT_SELECTOR);
    let review_before = shown_bounds(&mut open, REVIEW_SELECTOR);
    assert_same_edges(close_before, close_unresolved, "Close edges");
    assert_same_edges(accept_before, accept_unresolved, "Accept and Finish edges");
    assert_same_edges(review_before, review_unresolved, "review button edges");

    select_file(&mut open, "b.txt");
    open.dialog.accept(Side::Right);
    select_file(&mut open, "a.txt");

    let close_after = shown_bounds(&mut open, CLOSE_SELECTOR);
    assert_same_edges(close_after, close_before, "Close edges");
    let accept_after = shown_bounds(&mut open, ACCEPT_SELECTOR);
    assert_same_edges(accept_after, accept_before, "Accept and Finish edges");
    let review_after = shown_bounds(&mut open, REVIEW_SELECTOR);
    assert_same_edges(review_after, review_before, "review button edges");

    let mut dialog_cx = VisualTestContext::from_window(open.dialog.window.into(), &open.harness.cx);
    dialog_cx.simulate_click(review_after.center(), Modifiers::none());
    dialog_cx.run_until_parked();
    assert!(
        find_merge_window(&open).is_none(),
        "the disabled review button opens no merge window"
    );
    assert!(
        is_dialog_open(&open),
        "the disabled review button keeps the dialog open"
    );
}

#[gpui::test]
async fn the_footer_close_button_is_the_only_close_beside_the_window_button(
    cx: &mut TestAppContext,
) {
    let mut open = open_dialog(&[conflict("a.txt", AUTO_BASE, AUTO_OURS, AUTO_THEIRS)], cx).await;

    assert!(
        open.dialog.debug_bounds(HEADER_CLOSE_SELECTOR).is_none(),
        "the header does not repeat the close control"
    );
    let close = open
        .dialog
        .debug_bounds(CLOSE_SELECTOR)
        .expect("the footer has the close button");
    let mut dialog_cx = VisualTestContext::from_window(open.dialog.window.into(), &open.harness.cx);
    dialog_cx.simulate_click(close.center(), Modifiers::none());
    dialog_cx.run_until_parked();
    assert!(
        !is_dialog_open(&open),
        "the footer close button closes the window"
    );
}
