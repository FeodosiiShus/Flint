//! Find counts and reveals only what the conversation shows.

use super::*;

#[gpui::test]
async fn find_brings_a_match_deep_in_a_message_into_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let lines = "a line of the log\n".repeat(80);
    let paragraphs = "Some text.\n\n".repeat(80);
    let entries = vec![
        user(&format!("{lines}a needle\n{lines}")),
        answer(&format!("{paragraphs}A needle.\n\n{paragraphs}"), cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    assert_eq!(painted_rows(cx).first(), Some(&1), "the end is in sight");

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(find_count(cx).as_deref(), Some("2/2"));
    assert_match_in_sight(cx, "in the answer");
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
    assert_match_in_sight(cx, "in the message that was folded");
}

#[gpui::test]
async fn find_follows_what_the_agent_writes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    push_entries(&view, cx, vec![user("one word")]);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("word");
    assert_eq!(find_count(cx).as_deref(), Some("1/1"));

    let more = answer("Another word, and a last word.", cx);
    push_entries(&view, cx, vec![more]);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/3"),
        "the match the user is at stays the active one"
    );
}

#[gpui::test]
async fn an_open_find_bar_draws_nothing_while_nothing_changes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    push_entries(&view, cx, vec![user("one word and another word")]);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("word");
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
    let let_time_pass = |cx: &mut VisualTestContext| {
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
    };
    let renders =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.timeline.read(cx).renders);
    let_time_pass(cx);
    let before = renders(cx);
    let_time_pass(cx);
    assert_eq!(renders(cx), before);
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
}
