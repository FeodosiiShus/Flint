//! ⌘F in the first message, at the very top of the conversation.

use super::*;

/// A match in the first message sits under the find field while the conversation
/// is at its top. Searching for it must move it clear of the field, and opening
/// and closing the field without searching must not move the text at all.
#[gpui::test]
async fn find_moves_a_match_in_the_first_message_clear_of_the_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let filler = "Some text.\n\n".repeat(80);
    let reply = answer(&filler, cx);
    push_entries(
        &view,
        cx,
        vec![user("Reply with exactly this word only: Привіт 🔍"), reply],
    );
    draw(cx);
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    draw(cx);
    let find = assert_bounds(cx, "thread-find");
    let at_top = assert_bounds(cx, "thread-timeline");
    let before = scroll_top(&view, cx);
    assert_eq!(
        before,
        (0, px(0.)),
        "the conversation is at its top before the search"
    );
    let row_before = assert_bounds(cx, "timeline-row-0");

    cx.simulate_input("Привіт");
    draw(cx);
    draw(cx);
    assert_eq!(find_count(cx).as_deref(), Some("1/1"), "the word is found");

    let (_, active) = painted_matches(cx);
    let [found] = active.as_slice() else {
        panic!("one match is the active one: {active:?}");
    };
    assert!(
        found.top() >= find.bottom(),
        "the match {found:?} is below the find field {find:?}"
    );
    assert!(
        bounds_for(cx, "timeline-row-0").is_some_and(|row| found.top() >= row.top())
            && found.bottom() <= at_top.bottom(),
        "the match {found:?} is still in the first message"
    );
    let row_after = assert_bounds(cx, "timeline-row-0");
    assert!(
        row_after.top() > row_before.top() + px(8.),
        "the first message itself moved down: {row_before:?} -> {row_after:?}"
    );
    assert_eq!(
        row_after.top() - row_before.top(),
        crate::thread_view::find::FIND_BAR_CLEARANCE,
        "the first message moved down by the clearance the search adds at the top"
    );

    cx.simulate_keystrokes("escape");
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-find"),
        "escape closes the find field"
    );
    assert_eq!(
        scroll_top(&view, cx),
        before,
        "closing the field restores where the text was"
    );
}

/// Opening and closing the field without searching does not move the text.
#[gpui::test]
async fn opening_and_closing_find_without_searching_does_not_move_the_text(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let filler = "Some text.\n\n".repeat(80);
    let reply = answer(&filler, cx);
    push_entries(&view, cx, vec![user("Check the build"), reply]);
    draw(cx);
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-find");
    let before = scroll_top(&view, cx);
    let row_before = assert_bounds(cx, "timeline-row-0");

    cx.simulate_keystrokes("escape");
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "thread-find"));
    assert_eq!(scroll_top(&view, cx), before, "nothing moved");
    assert_eq!(
        assert_bounds(cx, "timeline-row-0"),
        row_before,
        "the first message is where it was"
    );
}
