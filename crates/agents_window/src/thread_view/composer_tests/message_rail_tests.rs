//! The rail at the right of the conversation: one mark for each of your messages, the one in
//! sight lit, a click that puts that message at the top, and the keyboard that does the same.

use super::controls_tests::idle_agent;
use super::view_tests::{answer, two_running_subagents, user};
use super::*;

fn rail_is_focused(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |view, window, cx| {
        view.timeline.read(cx).rail_is_focused(window)
    })
}

fn composer_is_focused(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    })
}

fn focus_rail(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        let rail_focus = view.timeline.read(cx).rail_focus.clone();
        window.focus(&rail_focus, cx);
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

fn rail_entries(cx: &mut VisualTestContext) -> Vec<crate::thread::ThreadEntry> {
    (0..5)
        .flat_map(|index| {
            [
                user(&format!("question {index} about the build")),
                answer(&format!("answer {index} says it passes"), cx),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect()
}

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

fn point_at(cx: &mut VisualTestContext, selector: &str) {
    let hit = format!(
        "message-mark-hit-{}",
        selector.rsplit('-').next().unwrap_or("0")
    );
    let centre = assert_bounds(cx, &hit).center();
    cx.simulate_mouse_move(centre, None, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    cx.simulate_mouse_move(centre, None, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

/// Pointing at a mark shows the beginning of its message and of its answer beside the rail;
/// pointing at the next mark replaces it, leaving the rail takes it away, and a click takes
/// it away too.
#[gpui::test]
async fn pointing_at_a_mark_previews_its_message_and_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = (0..5)
        .flat_map(|index| {
            [
                user(&format!("question {index} about the build")),
                answer(&format!("answer {index} says it passes"), cx),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "message-preview-3"),
        "no preview before pointing"
    );

    point_at(cx, "message-mark-1");
    let preview = assert_bounds(cx, "message-preview-3");
    let rail = assert_bounds(cx, "thread-message-rail");
    let mark = assert_bounds(cx, "message-mark-hit-1");
    assert!(
        preview.top() >= mark.top() - px(2.) && preview.top() <= mark.top() + px(2.),
        "the preview stands at its mark: {preview:?} {mark:?}"
    );
    assert!(
        preview.right() <= rail.left(),
        "the preview stands beside the rail: {preview:?} {rail:?}"
    );
    assert!(has_bounds(cx, "message-preview-3-text-0"), "the message");
    assert!(has_bounds(cx, "message-preview-3-text-1"), "its answer");

    point_at(cx, "message-mark-2");
    assert!(
        !has_bounds(cx, "message-preview-3"),
        "the next mark replaces the preview"
    );
    assert_bounds(cx, "message-preview-6");

    cx.simulate_mouse_move(gpui::point(px(0.), px(0.)), None, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "message-preview-6"),
        "leaving the rail takes the preview away"
    );

    point_at(cx, "message-mark-1");
    assert_bounds(cx, "message-preview-3");
    click_at(cx, "message-mark-1");
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "message-preview-3"),
        "a click takes the preview away"
    );
}

/// A message made only of pictures says "Image", a message without an answer shows only
/// itself, and a long one is cut on a whole character, Cyrillic letters and emoji included.
#[gpui::test]
async fn a_preview_says_image_for_pictures_only_a_lone_message_and_a_long_one(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let long = format!("привет 🎉{}", "abc ".repeat(80));
    let entries = vec![
        user("[Image #1]"),
        answer("I see it.", cx),
        user("a lone question"),
        user(&long),
        answer(&"Some text.\n\n".repeat(30), cx),
    ];
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.set_user_images(
                0,
                vec![Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    b"pixels".to_vec(),
                ))],
            );
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    point_at(cx, "message-mark-0");
    assert_bounds(cx, "message-preview-0-text-0");
    assert!(has_bounds(cx, "message-preview-0-text-1"), "and its answer");

    point_at(cx, "message-mark-1");
    assert_bounds(cx, "message-preview-2-text-0");
    assert!(
        !has_bounds(cx, "message-preview-2-text-1"),
        "no answer follows the lone message"
    );

    point_at(cx, "message-mark-2");
    assert_bounds(cx, "message-preview-3-text-0");
    assert!(has_bounds(cx, "message-preview-3-text-1"), "and its answer");
    let preview = assert_bounds(cx, "message-preview-3");
    let text = assert_bounds(cx, "message-preview-3-text-0");
    assert!(
        text.bottom() <= preview.bottom(),
        "the long text is cut inside the popover: {text:?} {preview:?}"
    );
}

/// An answer that begins with a picture has no text in its first entry; the preview still
/// shows the text that follows it in the same answer.
#[gpui::test]
async fn a_preview_skips_an_empty_answer_entry_before_the_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = vec![
        user("look at this"),
        answer("", cx),
        answer("the text after the picture", cx),
        user("second question"),
        answer(&"Some text.\n\n".repeat(30), cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    point_at(cx, "message-mark-0");
    assert_bounds(cx, "message-preview-0-text-0");
    assert!(
        has_bounds(cx, "message-preview-0-text-1"),
        "the answer text after the empty entry"
    );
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

/// The rail takes the keyboard: the arrows begin at the mark in sight and stop at the ends,
/// `Enter` jumps to the chosen message, and `Esc` gives the keyboard back to the message field.
#[gpui::test]
async fn the_rail_uses_the_keyboard_beginning_at_the_mark_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = rail_entries(cx);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-message-rail");
    assert!(
        !has_bounds(cx, "message-preview-9"),
        "no preview says the rail really has the keyboard"
    );

    focus_rail(&view, cx);
    assert!(rail_is_focused(&view, cx), "the rail is focused");
    // The second message is at the top: its mark is the highlighted one the arrows begin at.
    click_at(cx, "message-mark-1");
    draw(cx);
    focus_rail(&view, cx);

    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-0");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-0");
    assert!(
        !has_bounds(cx, "message-preview-3"),
        "the first mark stops the way up"
    );

    cx.simulate_keystrokes("down down");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-6");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (6, px(0.)),
        "the third message is at the top"
    );
    assert_bounds(cx, "message-preview-6");
    assert!(rail_is_focused(&view, cx), "the keyboard stays on the rail");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-9");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        composer_is_focused(&view, cx),
        "Esc returns to the message field"
    );
    assert!(
        !has_bounds(cx, "message-preview-9"),
        "Esc takes the preview away"
    );
    assert_eq!(scroll_top(&view, cx), (6, px(0.)), "Esc does not jump");
}

/// While the rail is focused, an entry before the chosen mark being removed — as when a
/// queued message is steered into the running turn — keeps the keyboard on its message:
/// the preview stays there and `Enter` jumps there, not to the message in sight.
#[gpui::test]
async fn removing_an_entry_before_the_chosen_mark_keeps_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = rail_entries(cx);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    // The second message is at the top; step down to the third, so the chosen mark is not
    // the one in sight, and remember the row it stands at.
    click_at(cx, "message-mark-1");
    draw(cx);
    focus_rail(&view, cx);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-6");

    // An entry before the chosen prompt goes away, as a steered queued message does.
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.remove(0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(rail_is_focused(&view, cx), "the keyboard stays on the rail");
    assert_bounds(cx, "message-preview-5");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (5, px(0.)),
        "Enter jumps to the chosen message, now one entry up"
    );
}

/// With more messages than fit the rail, scrolling while the rail is focused takes the
/// keyboard's mark out of the shown set; the preview then stands at the message in sight, and
/// `Enter` jumps to that message, not back to the stale one.
#[gpui::test]
async fn enter_jumps_to_the_previewed_message_when_the_rail_is_dense(cx: &mut TestAppContext) {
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

    // The second message is at the top: its mark is the highlighted one the arrows begin at.
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(1, cx));
    });
    draw(cx);
    draw(cx);
    focus_rail(&view, cx);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    let keyboard = view.read_with(cx, |view, cx| view.timeline.read(cx).focused_prompt);
    assert!(
        keyboard.is_some_and(|index| index > 1),
        "the chosen mark: {keyboard:?}"
    );
    let keyboard = keyboard.unwrap_or_default();
    assert_bounds(cx, &format!("message-preview-{keyboard}"));

    // ⇧PageDown while the rail is focused scrolls to the next of your messages, and a
    // shorter window then picks fewer marks: the keyboard's mark is no longer shown.
    cx.simulate_keystrokes("shift-pagedown");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    cx.simulate_keystrokes("shift-pagedown");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let scrolled_to = scroll_top(&view, cx).0;
    cx.simulate_resize(gpui::size(px(1500.), px(500.)));
    draw(cx);
    draw(cx);
    assert!(
        !marks(cx).iter().any(|(index, _)| *index == keyboard),
        "the chosen mark is no longer shown"
    );
    let scrolled_to = scroll_top(&view, cx).0.max(scrolled_to);
    let mut shown: Vec<usize> = cx
        .debug_bounds_with_prefix("message-preview-")
        .into_iter()
        .filter_map(|(name, _)| {
            name.strip_prefix("message-preview-")?
                .split('-')
                .next()?
                .parse::<usize>()
                .ok()
        })
        .collect();
    shown.sort();
    shown.dedup();
    assert_eq!(shown.len(), 1, "one preview stands: {shown:?}");
    let previewed = shown[0];
    assert_eq!(
        previewed, scrolled_to,
        "the preview stands at the message in sight"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (previewed, px(0.)),
        "Enter jumps to the message whose preview stands"
    );
}

/// Tabbing reaches the rail and shows it, and Tab again leaves it for the next control.
#[gpui::test]
async fn tabbing_reaches_the_rail_and_shows_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = rail_entries(cx);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-message-rail");
    assert!(composer_is_focused(&view, cx), "the field starts focused");

    // As in the conversation itself: a click there takes the keyboard off the field, and
    // Tab then goes through the controls, the rail among them.
    let timeline = assert_bounds(cx, "thread-timeline");
    cx.simulate_click(
        timeline.left_center() + gpui::point(px(3.), px(0.)),
        gpui::Modifiers::none(),
    );
    draw(cx);

    let mut tabbed = false;
    for _ in 0..24 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        if rail_is_focused(&view, cx) {
            tabbed = true;
            break;
        }
    }
    draw(cx);
    draw(cx);
    assert!(tabbed, "tabbing reaches the rail");
    assert_bounds(cx, "thread-message-rail");

    // In this window the rail is the only tab stop, so Tab wraps back to it; what it must
    // not do is step through the marks as ↑ and ↓ do.
    let before = view.read_with(cx, |view, cx| view.timeline.read(cx).focused_prompt);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let after = view.read_with(cx, |view, cx| view.timeline.read(cx).focused_prompt);
    assert_eq!(
        after, before,
        "Tab does not step through the marks; it leaves the rail"
    );
}

/// When the rail goes away under the keyboard, the focus goes to the message field.
#[gpui::test]
async fn a_rail_that_goes_away_gives_the_focus_to_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    let entries = rail_entries(cx);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-message-rail");

    focus_rail(&view, cx);
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "message-preview-9");

    cx.simulate_resize(gpui::size(px(850.), px(900.)));
    draw(cx);
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-message-rail"),
        "too narrow for the rail"
    );
    assert!(
        composer_is_focused(&view, cx),
        "the focus goes to the message field"
    );
    assert!(
        !has_bounds(cx, "message-preview-9"),
        "and no preview stands"
    );
}
