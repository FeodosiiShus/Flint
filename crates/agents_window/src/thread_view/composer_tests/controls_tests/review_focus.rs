//! Where the keyboard goes when the review panel closes.

use super::*;

async fn open_review_with_tree(
    cx: &mut TestAppContext,
) -> (Entity<ThreadView>, &mut VisualTestContext) {
    let (view, cx) = open_review(1600., cx).await;
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    assert_bounds(cx, "inspector-tree-a.rs");
    (view, cx)
}

#[gpui::test]
async fn closing_the_panel_from_its_filter_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1000., cx).await;
    assert!(!has_bounds(cx, "inspector-filter"));
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    click_at(cx, "inspector-filter");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    settle_motion(cx);
    assert!(view.read_with(cx, |view, _| view.review_panel().is_none()));
    cx.simulate_input("typed");
    assert_eq!(composer_text(&view, cx), "typed");
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(view.read_with(cx, |view, _| view.review_panel().is_some()));
}

#[gpui::test]
async fn a_wide_panel_closes_from_browse_files_and_shows_the_tree_again(cx: &mut TestAppContext) {
    let (view, cx) = open_review_with_tree(cx).await;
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

#[gpui::test]
async fn opening_the_review_panel_again_shows_new_files(cx: &mut TestAppContext) {
    let (_, cx) = open_review_with_tree(cx).await;
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    let app_state = cx.update(|_, cx| AppState::global(cx));
    app_state
        .fs
        .as_fake()
        .insert_file("/code/app/c.rs", b"three\n".to_vec())
        .await;
    cx.simulate_keystrokes("cmd-shift-r");
    draw(cx);
    assert_bounds(cx, "inspector-tree-c.rs");
}

#[gpui::test]
async fn hiding_the_review_panel_gives_the_keyboard_back_to_the_composer(cx: &mut TestAppContext) {
    let (view, cx) = open_review_with_tree(cx).await;
    click_at(cx, "inspector-tree-a.rs");
    for part in [
        "inspector-file-tab-0",
        "inspector-filter",
        "inspector-file-body",
    ] {
        click_at(cx, part);
        cx.simulate_keystrokes("cmd-shift-r");
        settle_motion(cx);
        assert!(!has_bounds(cx, "agents-inspector"));
        cx.simulate_input("typed");
        assert_eq!(composer_text(&view, cx), "typed", "after a click on {part}");
        clear(&view, cx);
        cx.simulate_keystrokes("cmd-shift-r");
        draw(cx);
        assert_bounds(cx, "agents-inspector");
        // Opening the panel shows the changes.
        click_at(cx, "inspector-file-tab-0");
    }
}

#[gpui::test]
async fn closing_a_file_keeps_the_keyboard_in_the_review_panel(cx: &mut TestAppContext) {
    let (view, cx) = open_review_with_tree(cx).await;
    click_at(cx, "inspector-tree-a.rs");
    click_at(cx, "inspector-file-body");
    click_at(cx, "inspector-close-tab-0");
    draw(cx);
    let inspector = shown_inspector(&view, cx);
    cx.update(|window, cx| {
        assert!(inspector.focus_handle(cx).contains_focused(window, cx));
    });
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(
        view.read_with(cx, |view, _| view.review_panel().is_none()),
        "the keys of the window still work"
    );

    cx.simulate_keystrokes("cmd-shift-r");
    click_at(cx, "inspector-tree-b.rs");
    click_at(cx, "inspector-filter");
    click_at(cx, "inspector-close-tab-0");
    cx.simulate_input("b");
    draw(cx);
    assert!(
        !has_bounds(cx, "inspector-tree-a.rs"),
        "the filter still has the keyboard"
    );
}

#[gpui::test]
async fn hiding_the_review_panel_leaves_the_focus_outside_of_it_alone(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    focus_transcript(cx);
    let transcript_is_focused = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, _| {
            view.transcript_focus.is_focused(window)
        })
    };
    assert!(transcript_is_focused(cx));
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    assert!(transcript_is_focused(cx));
    cx.simulate_input("typed");
    assert_eq!(
        composer_text(&view, cx),
        "typed",
        "what is typed in the transcript goes to the message"
    );
}
