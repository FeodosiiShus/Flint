//! Browse Files beside a wide panel.

use super::*;

#[gpui::test]
async fn a_wide_panel_closes_from_browse_files_and_shows_the_tree_again(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    assert_bounds(cx, "inspector-tree-a.rs");
    click_at(cx, "inspector-find-file");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    settle_motion(cx);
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
