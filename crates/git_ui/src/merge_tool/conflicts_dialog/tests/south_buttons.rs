use gpui::Modifiers;
use merge_diff::Side;

use super::*;

const CLOSE_SELECTOR: &str = "conflicts-close";
const ACCEPT_SELECTOR: &str = "conflicts-accept-and-finish";
const REVIEW_SELECTOR: &str = "conflicts-review-or-resolve";
const HEADER_CLOSE_SELECTOR: &str = "CLOSE_BUTTON-dismiss";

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
    open.dialog.accept(Side::Right);
    let close_before = open
        .dialog
        .debug_bounds(CLOSE_SELECTOR)
        .expect("Close is drawn");
    let accept_before = open
        .dialog
        .debug_bounds(ACCEPT_SELECTOR)
        .expect("Accept and Finish is drawn");
    let review_before = open
        .dialog
        .debug_bounds(REVIEW_SELECTOR)
        .expect("the review button is drawn while b.txt is unresolved");

    select_file(&mut open, "b.txt");
    open.dialog.accept(Side::Right);
    select_file(&mut open, "a.txt");

    let mut dialog_cx = VisualTestContext::from_window(open.dialog.window.into(), &open.harness.cx);
    dialog_cx.update(|window, cx| window.simulate_next_frame(cx));
    dialog_cx.run_until_parked();

    let close_after = open
        .dialog
        .debug_bounds(CLOSE_SELECTOR)
        .expect("Close is drawn after every file is reviewed");
    assert_close(
        close_after.left().as_f32(),
        close_before.left().as_f32(),
        "Close left edge",
    );
    let accept_after = open
        .dialog
        .debug_bounds(ACCEPT_SELECTOR)
        .expect("Accept and Finish is drawn after every file is reviewed");
    assert_close(
        accept_after.left().as_f32(),
        accept_before.left().as_f32(),
        "Accept and Finish left edge",
    );
    assert_close(
        accept_after.right().as_f32(),
        accept_before.right().as_f32(),
        "Accept and Finish right edge",
    );
    let review_after = open
        .dialog
        .debug_bounds(REVIEW_SELECTOR)
        .expect("the review button stays in the row when nothing is left to review");
    assert_close(
        review_after.left().as_f32(),
        review_before.left().as_f32(),
        "review button left edge",
    );
    assert_close(
        review_after.right().as_f32(),
        review_before.right().as_f32(),
        "review button right edge",
    );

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
