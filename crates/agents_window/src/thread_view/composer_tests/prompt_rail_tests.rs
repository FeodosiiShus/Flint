//! A rail with one mark for each of the user's own messages, to jump through a long
//! conversation. Marks are `prompt-rail-mark-{n}` by their order among the user's messages,
//! the one in sight additionally draws `prompt-rail-active` inside itself, and a mark the
//! keyboard is on draws `prompt-rail-focused` inside itself. The preview popover is
//! `prompt-rail-preview`; its user line is `prompt-rail-preview-user: …` with the shown
//! text's first line, or `Image` for a message of only pictures, and its answer line is
//! `prompt-rail-preview-answer: …` with the first line of the answer that follows, the way
//! a link preview names its text.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext};

use super::controls_tests::idle_agent;
use super::view_tests::{answer, user};
use super::{
    ThreadView, agent, click_at, composer_text, draw, has_bounds, init, open, push_entries,
    scroll_top,
};
use crate::harness::Harness;
use crate::sidebar::tests::TestWindow;
use crate::thread::ThreadStatus;

fn long_conversation(cx: &mut VisualTestContext, count: usize) -> Vec<crate::thread::ThreadEntry> {
    let mut entries = Vec::new();
    for index in 0..count {
        entries.push(user(&format!(
            "question {index} with enough text to read on its own line"
        )));
        entries.push(answer(&format!("answer {index}\n\n").repeat(30), cx));
    }
    entries
}

fn mark_bounds(cx: &mut VisualTestContext, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds_with_prefix(selector)
        .into_iter()
        .find(|(name, _)| name.as_str() == selector)
        .map(|(_, bounds)| bounds)
}

fn mark(cx: &mut VisualTestContext, index: usize) -> gpui::Bounds<gpui::Pixels> {
    draw(cx);
    let selector = format!("prompt-rail-mark-{index}");
    let bounds = mark_bounds(cx, &selector)
        .unwrap_or_else(|| panic!("expected rendered bounds for selector {selector}"));
    let scrollbar = cx.debug_bounds("thread-scrollbar");
    assert!(
        scrollbar.is_none_or(|scrollbar| bounds.center().x < scrollbar.left()),
        "mark {index} at {bounds:?} is not left of the scrollbar"
    );
    bounds
}

fn marks(cx: &mut VisualTestContext, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|index| has_bounds(cx, &format!("prompt-rail-mark-{index}")))
        .collect()
}

fn active_mark_is(cx: &mut VisualTestContext, expected: usize) {
    draw(cx);
    let active = cx
        .debug_bounds("prompt-rail-active")
        .expect("a mark is highlighted");
    for index in 0..=expected {
        let selector = format!("prompt-rail-mark-{index}");
        if let Some(bounds) = mark_bounds(cx, &selector)
            && bounds.contains(&active.center())
        {
            assert_eq!(index, expected, "the highlighted mark is the one in sight");
            return;
        }
    }
    panic!("the highlighted mark is inside no mark");
}

fn hover(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

fn preview_user(cx: &mut VisualTestContext, text: &str) -> bool {
    has_bounds(cx, &format!("prompt-rail-preview-user: {text}"))
}

fn preview_answer(cx: &mut VisualTestContext, text: &str) -> bool {
    has_bounds(cx, &format!("prompt-rail-preview-answer: {text}"))
}

fn composer_has_focus(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    })
}

#[gpui::test]
async fn the_rail_has_one_mark_for_each_message_and_a_click_jumps_to_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    assert!(has_bounds(cx, "prompt-rail"), "the rail is drawn");
    assert_eq!(
        marks(cx, 5),
        [0, 1, 2, 3, 4],
        "one mark for each of the five messages"
    );

    let second = mark(cx, 1);
    cx.simulate_click(second.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        2,
        "a click on the second mark puts the second message at the top"
    );
}

#[gpui::test]
async fn pointing_at_a_mark_previews_its_message_and_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 1).center();
    hover(cx, point);
    assert!(
        has_bounds(cx, "prompt-rail-preview"),
        "the preview is drawn"
    );
    assert!(
        preview_user(cx, "question 1 with enough text to read on its own line"),
        "the beginning of the message is shown"
    );
    assert!(
        preview_answer(cx, "answer 1"),
        "the beginning of its answer is shown"
    );
}

#[gpui::test]
async fn the_highlighted_mark_follows_what_is_on_screen(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    active_mark_is(cx, 4);

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx));
    });
    cx.run_until_parked();
    draw(cx);
    active_mark_is(cx, 0);

    let point = mark(cx, 2).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    active_mark_is(cx, 2);
}

#[gpui::test]
async fn the_rail_selects_marks_when_more_messages_than_fit(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 200);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let rail = cx
        .debug_bounds("prompt-rail")
        .expect("the rail is drawn with many messages");
    let timeline = cx
        .debug_bounds("thread-timeline")
        .expect("the conversation is drawn");
    assert!(
        rail.bottom() - rail.top() <= timeline.bottom() - timeline.top(),
        "the rail is no higher than the conversation: {rail:?} in {timeline:?}"
    );

    let first = mark(cx, 0);
    let last = mark(cx, 199);
    assert!(first.top() < last.top(), "the first mark is above the last");
    let mut previous = None::<gpui::Bounds<gpui::Pixels>>;
    for index in 0..200 {
        let selector = format!("prompt-rail-mark-{index}");
        if let Some(bounds) = mark_bounds(cx, &selector) {
            if let Some(above) = previous {
                assert!(
                    bounds.top() > above.bottom(),
                    "marks {index} do not overlap the one above"
                );
            }
            previous = Some(bounds);
        }
    }
    active_mark_is(cx, 199);
}

#[gpui::test]
async fn the_rail_takes_the_keyboard_and_gives_it_back_with_escape(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 1).center();
    cx.simulate_mouse_move(point, None, Modifiers::none());
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(scroll_top(&view, cx).0, 2, "the click jumps to the message");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "the keyboard is on a mark"
    );
    assert!(
        preview_user(cx, "question 2 with enough text to read on its own line"),
        "down moves to the next mark and previews it"
    );
    assert_eq!(
        scroll_top(&view, cx).0,
        2,
        "moving between marks does not jump yet"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        4,
        "enter jumps to the chosen message"
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(
        composer_has_focus(&view, cx),
        "escape returns the keyboard to the message field"
    );
}

#[gpui::test]
async fn a_message_of_only_pictures_is_previewed_as_a_picture(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = vec![
        user("first question"),
        answer(&"first answer\n\n".repeat(30), cx),
        user("[Image #1]"),
        answer(&"second answer\n\n".repeat(30), cx),
        user("third question with enough text to read"),
        answer(&"third answer\n\n".repeat(30), cx),
    ];
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.set_user_images(
                2,
                vec![Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    b"png".to_vec(),
                ))],
            );
            cx.notify();
        })
    });
    draw(cx);
    draw(cx);
    assert_eq!(marks(cx, 3), [0, 1, 2], "a picture message has a mark too");

    let point = mark(cx, 1).center();
    hover(cx, point);
    assert!(
        has_bounds(cx, "prompt-rail-preview"),
        "the preview is drawn"
    );
    assert!(
        preview_user(cx, "Image"),
        "a message of only pictures previews as a picture"
    );
    assert!(preview_answer(cx, "second answer"));
}

#[gpui::test]
async fn a_conversation_that_fits_or_has_one_message_has_no_rail(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let only = vec![user("only question"), answer("only answer", cx)];
    push_entries(&view, cx, only);
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "prompt-rail"), "one message has no rail");

    let more = vec![
        user("second question"),
        answer("second answer", cx),
        user("third question"),
        answer("third answer", cx),
    ];
    push_entries(&view, cx, more);
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "prompt-rail"),
        "a conversation that fits the view has no rail"
    );

    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "prompt-rail"),
        "once it no longer fits, the rail is there"
    );
}

#[gpui::test]
async fn the_rail_stays_out_of_a_narrow_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    assert!(
        !has_bounds(cx, "prompt-rail"),
        "in a narrow window the rail is not shown and covers nothing"
    );
    let scrollbar = cx
        .debug_bounds("thread-scrollbar")
        .expect("the scrollbar is drawn");
    let timeline = cx
        .debug_bounds("thread-timeline")
        .expect("the conversation is drawn");
    assert!(scrollbar.right() <= timeline.right() + gpui::px(1.));

    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "prompt-rail"),
        "in a wide window the same conversation has a rail"
    );
}

#[gpui::test]
async fn jumping_from_the_rail_while_writing_does_not_follow_the_end(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Working {
                since: std::time::Instant::now(),
            };
            cx.notify();
        })
    });
    draw(cx);
    draw(cx);

    let point = mark(cx, 0).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        0,
        "the jump goes to the first message"
    );

    cx.simulate_keystrokes("shift-pagedown");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        2,
        "shift-page-down still goes to the next own message"
    );
}

#[gpui::test]
async fn a_preview_keeps_cyrillic_and_an_emoji_together(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = vec![
        user("😀 Привіт, це питання?"),
        answer(&"відповідь\n\n".repeat(30), cx),
        user("друге питання з достатньою кількістю тексту"),
        answer(&"друга відповідь\n\n".repeat(30), cx),
        user("третє питання з достатньою кількістю тексту"),
        answer(&"третя відповідь\n\n".repeat(30), cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 0).center();
    hover(cx, point);
    assert!(
        preview_user(cx, "😀 Привіт, це питання?"),
        "the beginning is shown whole, letter by letter safe"
    );
    assert!(preview_answer(cx, "відповідь"));
}

#[gpui::test]
async fn an_unanswered_turn_previews_no_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = vec![
        user("first question with text"),
        crate::thread::ThreadEntry::Notice {
            text: "Tool failed".into(),
            kind: crate::thread::NoticeKind::Error,
        },
        user("second question with text"),
        answer(&"second answer\n\n".repeat(30), cx),
        user("third question with text"),
        answer(&"third answer\n\n".repeat(30), cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 0).center();
    hover(cx, point);
    assert!(
        preview_user(cx, "first question with text"),
        "the beginning of the unanswered message is shown"
    );
    assert!(
        !preview_answer(cx, "second answer"),
        "the next message's answer is not shown for an unanswered turn"
    );
    assert!(
        !preview_answer(cx, "third answer"),
        "no later answer is shown either"
    );
}

#[gpui::test]
async fn the_preview_of_the_last_mark_stays_above_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    // The narrowest window that still has a rail, so the preview overlaps the
    // message field horizontally and must stay above it.
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(900.)));
    let entries = long_conversation(cx, 200);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 199).center();
    hover(cx, point);
    // The hover timer's frame lags a resize behind; let the settled one land.
    draw(cx);
    draw(cx);
    draw(cx);
    let preview = cx
        .debug_bounds("prompt-rail-preview")
        .expect("the preview of the last mark is drawn");
    let answer_line = cx
        .debug_bounds("prompt-rail-preview-answer: answer 199")
        .expect("the answer line of the last mark is drawn");
    assert!(
        preview.bottom() <= answer_line.bottom() + gpui::px(12.),
        "the preview ends just below its answer line: {preview:?} in {answer_line:?}"
    );
    let composer_top = cx
        .debug_bounds("thread-composer")
        .expect("the message field is drawn")
        .top();
    assert!(
        preview.bottom() <= composer_top + gpui::px(1.),
        "the preview stays above the message field: {preview:?} against its top {composer_top:?}"
    );
    assert!(
        preview.top() < point.y,
        "the preview rises beside the last mark instead of starting at it: {preview:?}"
    );
}

#[gpui::test]
async fn narrowing_the_window_gives_the_keyboard_back_to_the_message_field(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 1).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(scroll_top(&view, cx).0, 2, "the click jumps to the message");

    cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(900.)));
    draw(cx);
    draw(cx);
    assert!(
        composer_has_focus(&view, cx),
        "when the rail goes away the keyboard is back in the message field"
    );

    cx.simulate_input("hello");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        composer_text(&view, cx),
        "hello",
        "typing reaches the message field again"
    );
}

#[gpui::test]
async fn opening_and_closing_a_subagent_gives_the_keyboard_back_to_the_message_field(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(serde_json::json!([]), serde_json::json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = {
        let mut entries = long_conversation(cx, 2);
        entries.push(user("a question that starts the scanner"));
        entries.push(answer(&"the answer that starts it\n\n".repeat(30), cx));
        entries.push(user("the last question with enough text"));
        entries.push(answer(&"the last answer\n\n".repeat(30), cx));
        entries
    };
    push_entries(&view, cx, entries);
    let agent = launcher.agent();
    agent.update(
        "session-1",
        serde_json::json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        serde_json::json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "the scanner is reading now"}}),
    );
    agent.update(
        "child-1",
        serde_json::json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    let point = mark(cx, 1).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx).0,
        2,
        "the click jumps to the second message and takes the keyboard"
    );
    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "a mark has the keyboard"
    );

    click_at(cx, "thread-subagent-row-child-1");
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "subagent-back"),
        "the subagent's conversation is open"
    );

    click_at(cx, "subagent-back");
    draw(cx);
    draw(cx);
    assert!(
        composer_has_focus(&view, cx),
        "back from the subagent, the keyboard is in the message field, not on the dead rail"
    );
    assert!(
        !has_bounds(cx, "prompt-rail-focused"),
        "no mark still claims the keyboard"
    );

    cx.simulate_input("hello");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        composer_text(&view, cx),
        "hello",
        "typing lands in the message field"
    );
}

#[gpui::test]
async fn the_rail_stays_inside_the_timeline_with_the_sidebar_shown(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1900.), gpui::px(900.)));
    window.draw();
    // The sidebar must really be there: without it the offset the rail once
    // took from the window's edge could not happen.
    if window.bounds("show-agents-sidebar").is_some() {
        window.click("show-agents-sidebar");
    }
    window.draw();
    assert!(
        window.bounds("agents-window-sidebar").is_some(),
        "the sidebar is shown"
    );

    // The opening prompt is the first user entry, so mark 0 is row 0.
    window.add("/code/app", "one");
    let view = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .view
            .clone()
    });
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    let entries = long_conversation(&mut window.cx, 5);
    thread.update(&mut window.cx, |thread, cx| {
        thread.entries.extend(entries);
        cx.notify();
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    draw(&mut window.cx);
    draw(&mut window.cx);

    let sidebar = window
        .bounds("agents-window-sidebar")
        .expect("the sidebar is drawn");
    let timeline = window
        .bounds("thread-timeline")
        .expect("the conversation is drawn");
    let scrollbar = window
        .bounds("thread-scrollbar")
        .expect("the scrollbar is drawn");
    assert!(
        sidebar.right() <= timeline.left(),
        "the sidebar {sidebar:?} is left of the timeline {timeline:?}"
    );

    let shown: Vec<usize> = (0..30)
        .filter(|index| {
            window
                .bounds(&format!("prompt-rail-mark-{index}"))
                .is_some()
        })
        .collect();
    assert!(shown.len() >= 2, "at least two marks are drawn: {shown:?}");
    let first_index = shown.first().copied().expect("a first mark is shown");
    let last_index = shown.last().copied().expect("a last mark is shown");
    for index in [first_index, last_index] {
        let bounds = window
            .bounds(&format!("prompt-rail-mark-{index}"))
            .expect("the mark is drawn");
        assert!(
            bounds.left() >= timeline.left(),
            "mark {index} at {bounds:?} starts before the timeline {timeline:?}"
        );
        assert!(
            bounds.right() <= timeline.right(),
            "mark {index} at {bounds:?} ends after the timeline {timeline:?}"
        );
        assert!(
            bounds.top() >= timeline.top(),
            "mark {index} at {bounds:?} starts above the timeline {timeline:?}"
        );
        assert!(
            bounds.bottom() <= timeline.bottom(),
            "mark {index} at {bounds:?} ends below the timeline {timeline:?}"
        );
        assert!(
            bounds.center().x < scrollbar.left(),
            "mark {index} at {bounds:?} is not left of the scrollbar {scrollbar:?}"
        );
    }

    window.click(&format!("prompt-rail-mark-{first_index}"));
    draw(&mut window.cx);
    assert_eq!(
        scroll_top(&view, &mut window.cx).0,
        0,
        "a click on the first mark puts the first message at the top"
    );
}

#[gpui::test]
async fn hovering_a_mark_previews_it_even_while_the_keyboard_is_on_another(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 5);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    let point = mark(cx, 1).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "the keyboard is on the clicked mark"
    );
    assert!(
        preview_user(cx, "question 1 with enough text to read on its own line"),
        "the keyboard mark is previewed"
    );

    let hovered_point = mark(cx, 2).center();
    hover(cx, hovered_point);
    assert!(
        preview_user(cx, "question 2 with enough text to read on its own line"),
        "the hovered mark is previewed over the keyboard mark"
    );
    assert!(
        !preview_user(cx, "question 1 with enough text to read on its own line"),
        "the keyboard mark's preview gives way"
    );
    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "the keyboard stays on its mark while a preview is shown"
    );
}

#[gpui::test]
async fn the_focused_mark_is_kept_when_scrolling_away_from_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    let entries = long_conversation(cx, 200);
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    // Mark 57 stands on the rail only while it is the part in sight: at the top
    // the even selection of the endpoints never picks it, however many fit.
    // A mark picked from the selection at the end would be picked again at the
    // top, and the test would pass even if the focused mark were dropped.
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(114, cx));
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    active_mark_is(cx, 57);
    let point = mark(cx, 57).center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "the keyboard is on the clicked mark"
    );

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx));
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    assert!(
        has_bounds(cx, "prompt-rail-focused"),
        "the focused mark is still drawn after scrolling away from it"
    );
    let focused = cx
        .debug_bounds("prompt-rail-focused")
        .expect("the focused mark is drawn");
    let bounds = mark_bounds(cx, "prompt-rail-mark-57")
        .expect("the focused mark is still among the drawn marks");
    assert!(
        bounds.contains(&focused.center()),
        "the focused mark {focused:?} is inside mark 57 at {bounds:?}"
    );
}
