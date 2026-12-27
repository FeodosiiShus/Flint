//! Where the keyboard goes when the review panel closes.

use super::*;

#[gpui::test]
async fn hiding_the_file_tree_keeps_the_keyboard_in_the_review_panel(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1000., cx).await;
    assert!(!has_bounds(cx, "inspector-filter"));
    click_at(cx, "inspector-find-file");
    draw(cx);
    assert_bounds(cx, "inspector-filter");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    assert!(!has_bounds(cx, "inspector-filter"));
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(
        view.read_with(cx, |view, _| view.review_panel().is_none()),
        "the keys of the window still work"
    );
}

#[gpui::test]
async fn a_wide_panels_file_tree_hides_and_shows_again(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    assert_bounds(cx, "inspector-tree-a.rs");
    click_at(cx, "inspector-find-file");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    assert!(!has_bounds(cx, "inspector-filter"));
    assert!(!has_bounds(cx, "inspector-tree-a.rs"));
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    assert_bounds(cx, "inspector-tree-a.rs");
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(
        view.read_with(cx, |view, _| view.review_panel().is_none()),
        "the keys of the window still work"
    );
}
