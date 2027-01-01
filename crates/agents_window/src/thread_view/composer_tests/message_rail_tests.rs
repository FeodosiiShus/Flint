//! The rail at the right of the conversation: one mark for each of your messages, the one in
//! sight lit, and a click that puts that message at the top.

use super::controls_tests::idle_agent;
use super::view_tests::{answer, two_running_subagents, user};
use super::*;

fn marks(cx: &mut VisualTestContext) -> Vec<(usize, gpui::Bounds<gpui::Pixels>)> {
    cx.debug_bounds_with_prefix("message-mark-")
        .into_iter()
        .filter_map(|(name, bounds)| {
            name.strip_prefix("message-mark-")
                .and_then(|rest| rest.parse::<usize>().ok())
                .map(|index| (index, bounds))
        })
        .collect()
}

/// Five messages, each with a long answer so the conversation is taller than the view, give
/// five marks; the mark of the message in sight is the wide one, and a click on the second
/// puts the second message at the top.
#[gpui::test]
async fn five_messages_give_five_marks_and_a_click_goes_to_the_second(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = (0..5)
        .flat_map(|index| {
            [
                user(&format!("message {index}")),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    let five = marks(cx);
    assert_eq!(
        five.len(),
        5,
        "one mark for each of your messages: {five:?}"
    );
    let rail = assert_bounds(cx, "thread-message-rail");
    let timeline = assert_bounds(cx, "thread-timeline");
    let scrollbar = assert_bounds(cx, "thread-scrollbar");
    assert!(
        rail.right() < scrollbar.left(),
        "the rail stands left of the scrollbar"
    );
    assert!(rail.top() >= timeline.top() && rail.bottom() <= timeline.bottom());
    let mut tops: Vec<_> = five.iter().map(|(_, bounds)| bounds.top()).collect();
    tops.sort();
    assert!(
        tops.windows(2).all(|pair| pair[1] >= pair[0]),
        "the marks stand one above the other"
    );

    // At the end, the last message is in sight and its mark is the lit one.
    let lit: Vec<_> = five
        .iter()
        .filter(|(_, bounds)| bounds.size.width > px(10.))
        .collect();
    assert_eq!(lit.len(), 1, "one mark is lit: {lit:?}");
    assert_eq!(lit[0].0, 4, "the last message is in sight at the end");

    click_at(cx, "message-mark-1");
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (2, px(0.)),
        "the second message is at the top"
    );
    let lit: Vec<_> = marks(cx)
        .into_iter()
        .filter(|(_, bounds)| bounds.size.width > px(10.))
        .collect();
    assert_eq!(lit.len(), 1);
    assert_eq!(lit[0].0, 1, "the lit mark follows the scrolling");

    // Jump to latest still works, and the lit mark goes back to the last message.
    click_at(cx, "thread-jump-to-latest");
    draw(cx);
    assert!(!has_bounds(cx, "thread-jump-to-latest"), "at the end again");
    let lit: Vec<_> = marks(cx)
        .into_iter()
        .filter(|(_, bounds)| bounds.size.width > px(10.))
        .collect();
    assert_eq!(lit.len(), 1);
    assert_eq!(lit[0].0, 4);
}

#[gpui::test]
async fn two_hundred_messages_do_not_overlap_and_keep_the_first_the_last_and_the_one_in_sight(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = (0..200)
        .map(|index| user(&format!("message {index}")))
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    // Put the 100th message at the top.
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(100, cx));
    });
    draw(cx);
    draw(cx);

    let present = marks(cx);
    assert!(!present.is_empty(), "the rail stands");
    assert!(
        present.iter().any(|(index, _)| *index == 0),
        "the first message"
    );
    assert!(
        present.iter().any(|(index, _)| *index == 199),
        "the last message"
    );
    assert!(
        present.iter().any(|(index, _)| *index == 100),
        "the one in sight"
    );
    let mut sorted: Vec<_> = present.iter().map(|(_, bounds)| bounds.top()).collect();
    sorted.sort();
    assert!(
        sorted.windows(2).all(|pair| pair[1] > pair[0]),
        "the marks never overlap"
    );
    let rail = assert_bounds(cx, "thread-message-rail");
    assert!(
        rail.bottom() <= assert_bounds(cx, "thread-timeline").bottom(),
        "the rail is not higher than the conversation"
    );

    // Each shown mark takes the click aimed at it, not the one below it: the boxes touch
    // but never overlap, and a click on a middle mark jumps to that message.
    let mut by_top = present.clone();
    by_top.sort_by_key(|(_, bounds)| bounds.top());
    let mut boxes: Vec<_> = cx
        .debug_bounds_with_prefix("message-mark-hit-")
        .into_iter()
        .collect();
    boxes.sort_by_key(|(_, bounds)| bounds.top());
    assert_eq!(
        boxes.len(),
        present.len(),
        "one click box for each shown mark"
    );
    for pair in boxes.windows(2) {
        let (above, below) = (pair.first(), pair.get(1));
        assert!(
            below.is_some_and(|(_, below)| {
                above.is_some_and(|(_, above)| below.top() >= above.bottom())
            }),
            "the click boxes do not overlap: {pair:?}"
        );
    }
    let middle = by_top.len() / 2;
    let middle_index = by_top.iter().nth(middle).map_or(0, |(index, _)| *index);
    click_at(cx, &format!("message-mark-{middle_index}"));
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        middle_index,
        "a click on a dense mark goes to its own message"
    );
}

#[gpui::test]
async fn no_rail_with_one_message_when_the_conversation_fits_or_when_narrow(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));

    // One message: no rail, even when the conversation scrolls.
    let only = vec![user("only"), answer(&"Some text.\n\n".repeat(200), cx)];
    push_entries(&view, cx, only);
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-message-rail"),
        "one message is enough to read"
    );

    // A second message arrives: the rail appears by itself.
    let second = vec![user("second"), answer(&"More text.\n\n".repeat(200), cx)];
    push_entries(&view, cx, second);
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "thread-message-rail"),
        "two messages and room"
    );

    // Narrow: no room beside the column.
    cx.simulate_resize(gpui::size(px(850.), px(900.)));
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-message-rail"),
        "too narrow for the free room"
    );
    // Wide again: the rail comes back by itself.
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    draw(cx);
    draw(cx);
    assert!(has_bounds(cx, "thread-message-rail"), "wide again");

    // A conversation that fits the view has no rail.
    let (short, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let short_entries = vec![
        user("one"),
        answer("Short.", cx),
        user("two"),
        answer("Short again.", cx),
    ];
    push_entries(&short, cx, short_entries);
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-message-rail"),
        "the conversation fits the view"
    );
}

/// In the view of a subagent there is no rail: the conversation is replaced, and the rail
/// goes with it and comes back with it.
#[gpui::test]
async fn no_rail_in_the_view_of_a_subagent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let mut entries: Vec<_> = (0..5)
        .flat_map(|index| {
            [
                user(&format!("message {index}")),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    entries.push(two_running_subagents());
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "thread-message-rail"),
        "the rail stands in the conversation"
    );

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-message-rail"),
        "the subagent view has no rail"
    );
    assert_bounds(cx, "subagent-view");

    click_at(cx, "subagent-back");
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "thread-message-rail"),
        "the rail comes back with the conversation"
    );
}

#[gpui::test]
async fn jumping_by_the_rail_while_the_agent_writes_does_not_pull_back_to_the_end(
    cx: &mut TestAppContext,
) {
    use std::time::Instant;

    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = (0..5)
        .flat_map(|index| {
            [
                user(&format!("message {index}")),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Working {
                since: Instant::now(),
            };
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    click_at(cx, "message-mark-1");
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (2, px(0.)),
        "the second message is at the top"
    );

    // The agent writes more: the view stays where the jump put it.
    let more = vec![answer(&"Even more text.\n\n".repeat(60), cx)];
    push_entries(&view, cx, more);
    draw(cx);
    draw(cx);
    assert_eq!(scroll_top(&view, cx).0, 2, "still at the second message");
    assert!(
        has_bounds(cx, "thread-jump-to-latest"),
        "the way back is there"
    );

    click_at(cx, "thread-jump-to-latest");
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-jump-to-latest"),
        "jump to latest works as before"
    );
}
