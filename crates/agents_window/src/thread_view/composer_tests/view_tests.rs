//! The conversation's parts are drawn only for their own changes, and the bugs the parts had.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2277 lines")
)]

use editor::Editor;
use gpui::{Modifiers, MouseButton};
use workspace::MultiWorkspace;

use super::super::pulse::PULSE_STEP;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Renders {
    timeline: usize,
    composer: usize,
    inspector: usize,
}

fn renders(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Renders {
    view.read_with(cx, |view, cx| Renders {
        timeline: view.timeline.read(cx).renders,
        composer: view.composer_area.read(cx).renders,
        inspector: view
            .inspector
            .as_ref()
            .map_or(0, |inspector| inspector.read(cx).renders),
    })
}

pub(super) fn show_inspector(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
}

/// Draws until every part is kept from the frame before and the editors have hidden their
/// scrollbars.
fn settle(cx: &mut VisualTestContext) {
    steps_of_time(cx, Duration::from_secs(1), 2);
    for _ in 0..3 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }
}

fn steps_of_time(cx: &mut VisualTestContext, step: Duration, count: usize) {
    for _ in 0..count {
        cx.executor().advance_clock(step);
        cx.run_until_parked();
    }
}

fn set_status(view: &Entity<ThreadView>, cx: &mut VisualTestContext, status: ThreadStatus) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = status;
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// Messages do not fold into one line as steps do, so enough of them make the conversation scroll.
fn many_messages(count: usize) -> Vec<ThreadEntry> {
    (0..count)
        .map(|index| user(&format!("message {index}")))
        .collect()
}

/// Opens a menu, which takes the focus only frames later.
pub(super) fn open_popover(cx: &mut VisualTestContext, selector: &str) {
    click_at(cx, selector);
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
}

pub(super) fn user(text: &str) -> ThreadEntry {
    ThreadEntry::User {
        text: text.to_string().into(),
    }
}

pub(super) fn read_tool(id: usize, status: ToolCallStatus) -> ThreadEntry {
    ThreadEntry::Tool(tool_entry(
        &format!("read-{id}"),
        &format!("Read file {id}"),
        ToolKind::Read,
        status,
        None,
        None,
        None,
    ))
}

pub(super) fn edit_tool(id: &str, path: &str, lines: usize) -> ThreadEntry {
    let mut tool = tool_entry(
        id,
        &format!("Edit {path}"),
        ToolKind::Edit,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    let new_text = (0..lines)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    tool.diffs = vec![crate::thread::ComputedDiff::new(FileDiff {
        path: PathBuf::from(path),
        old_text: None,
        new_text,
    })];
    ThreadEntry::Tool(tool)
}

/// The messages the transcript shows as sent.
pub(super) fn sent_messages(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::User { text } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    })
}

pub(super) fn queued_messages(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .queue()
            .iter()
            .map(|queued| queued.message.text.to_string())
            .collect()
    })
}

pub(super) fn answer(text: &str, cx: &mut VisualTestContext) -> ThreadEntry {
    let markdown = cx.update(|_, cx| {
        cx.new(|cx| markdown::Markdown::new(text.to_string().into(), None, None, cx))
    });
    ThreadEntry::Assistant {
        text: text.to_string(),
        markdown,
    }
}

fn toggle_entry(view: &Entity<ThreadView>, index: usize, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.toggle_entry(index, cx))
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn typing_draws_neither_the_transcript_nor_the_inspector(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1920.), px(900.)));
    push_entries(
        &view,
        cx,
        (0..40)
            .map(|id| read_tool(id, ToolCallStatus::Completed))
            .collect(),
    );
    show_inspector(&view, cx);
    // The first key after the mouse draws the whole window, to show the focus.
    cx.simulate_input("a");
    settle(cx);
    let before = renders(&view, cx);

    // Stays on one line: a field that grows moves the transcript, which draws it again.
    for character in "abcdefghi ".repeat(7).chars() {
        cx.simulate_input(&character.to_string());
    }
    let after = renders(&view, cx);

    assert_eq!(composer_text(&view, cx).len(), 71);
    assert_eq!(
        after.composer,
        before.composer + 70,
        "every character is drawn, and only once"
    );
    assert_eq!(after.timeline, before.timeline);
    assert_eq!(after.inspector, before.inspector);
}

#[gpui::test]
async fn the_blinking_caret_draws_neither_the_transcript_nor_the_inspector(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![read_tool(0, ToolCallStatus::Completed)]);
    show_inspector(&view, cx);
    cx.update(|window, _| window.activate_window());
    cx.simulate_input("a");
    settle(cx);
    let before = renders(&view, cx);

    steps_of_time(cx, Duration::from_millis(500), 10);

    let after = renders(&view, cx);
    assert!(
        after.composer > before.composer,
        "the caret blinks: {before:?} {after:?}"
    );
    assert_eq!(after.timeline, before.timeline);
    assert_eq!(after.inspector, before.inspector);
}

#[gpui::test]
async fn running_icons_breathe_without_drawing_any_part_again(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![
            read_tool(0, ToolCallStatus::Completed),
            read_tool(1, ToolCallStatus::InProgress),
        ],
    );
    set_status(
        &view,
        cx,
        ThreadStatus::Working {
            since: Instant::now(),
        },
    );
    show_inspector(&view, cx);
    // An unfocused composer has no caret to blink.
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.pulses.len()),
        1,
        "only the running tool's icon breathes"
    );
    let before = renders(&view, cx);
    let shell_before = view.read_with(cx, |view, _| view.renders);

    steps_of_time(cx, PULSE_STEP, 20);

    let shell_after = view.read_with(cx, |view, _| view.renders);
    assert!(
        shell_after >= shell_before + 15,
        "the icon is painted again for each step: {shell_before} {shell_after}"
    );
    assert_eq!(renders(&view, cx), before);

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            if let Some(ThreadEntry::Tool(tool)) = thread.entries.last_mut() {
                tool.status = ToolCallStatus::Completed;
            }
            thread.status = ThreadStatus::Idle;
            cx.notify();
        })
    });
    settle(cx);
    steps_of_time(cx, PULSE_STEP, 2);
    assert_eq!(view.read_with(cx, |view, _| view.pulses.len()), 0);
    let shell_before = view.read_with(cx, |view, _| view.renders);
    steps_of_time(cx, PULSE_STEP, 20);
    assert_eq!(
        view.read_with(cx, |view, _| view.renders),
        shell_before,
        "nothing is drawn once nothing runs"
    );
}

#[gpui::test]
async fn a_hidden_window_stops_running_icons_until_it_is_shown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![read_tool(0, ToolCallStatus::InProgress)]);
    set_status(
        &view,
        cx,
        ThreadStatus::Working {
            since: Instant::now(),
        },
    );
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    assert_eq!(view.read_with(cx, |view, _| view.pulses.len()), 1);
    cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    steps_of_time(cx, PULSE_STEP, 2);
    let hidden = view.read_with(cx, |view, _| view.renders);
    steps_of_time(cx, PULSE_STEP, 20);
    assert_eq!(
        view.read_with(cx, |view, _| view.renders),
        hidden,
        "a hidden window does not animate"
    );
    cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
    steps_of_time(cx, PULSE_STEP, 2);
    assert!(
        view.read_with(cx, |view, _| view.renders) > hidden,
        "showing the window resumes the animation"
    );
    assert_eq!(view.read_with(cx, |view, _| view.pulses.len()), 1);
}

#[gpui::test]
async fn reduced_motion_keeps_running_icons_still(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.update(|window, cx| {
        cx.set_reduce_motion(true);
        window.blur(cx);
    });
    push_entries(&view, cx, vec![read_tool(0, ToolCallStatus::InProgress)]);
    set_status(
        &view,
        cx,
        ThreadStatus::Working {
            since: Instant::now(),
        },
    );
    settle(cx);
    let before = view.read_with(cx, |view, _| (view.renders, view.pulses.len()));
    assert_eq!(before.1, 1, "the icon is still painted");
    steps_of_time(cx, PULSE_STEP, 20);
    assert_eq!(
        view.read_with(cx, |view, _| (view.renders, view.pulses.len())),
        before
    );
}

#[gpui::test]
async fn a_streaming_transcript_draws_the_composer_a_few_times_a_second(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    let agent = launcher.agent();
    let earlier = (0..500)
        .map(|id| read_tool(id, ToolCallStatus::Completed))
        .collect();
    push_entries(&view, cx, earlier);
    let chunk = |text: &str| json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": text}});
    agent.update("session-1", chunk("first "));
    cx.run_until_parked();
    show_inspector(&view, cx);
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    steps_of_time(cx, Duration::from_millis(300), 2);
    settle(cx);
    let before = renders(&view, cx);
    let rows_synced = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.timeline.read(cx).rows_synced)
    };
    let synced_before = rows_synced(cx);

    for _ in 0..50 {
        agent.update("session-1", chunk("more "));
        cx.run_until_parked();
    }

    let after = renders(&view, cx);
    assert!(
        after.timeline >= before.timeline + 50,
        "every chunk shows at once: {before:?} {after:?}"
    );
    assert_eq!(
        rows_synced(cx),
        synced_before + 50,
        "a chunk touches its own row and none of the 500 before it"
    );
    assert_eq!(after.composer, before.composer);
    assert_eq!(after.inspector, before.inspector);

    steps_of_time(cx, Duration::from_millis(300), 1);
    assert!(
        renders(&view, cx).composer > before.composer,
        "the numbers under the composer still follow"
    );
}

#[gpui::test]
async fn a_growing_composer_moves_the_transcript_in_the_same_frame(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, many_messages(80));
    settle(cx);
    let (list, layout, composer) = view.read_with(cx, |view, cx| {
        (
            view.timeline.read(cx).list.clone(),
            view.layout.clone(),
            view.composer.clone(),
        )
    });
    let height_before = layout.composer_height.get();
    let room_above_the_composer = || {
        let last_row = list
            .bounds_for_item(list.item_count() - 1)
            .expect("the last row is on screen");
        list.viewport_bounds().bottom() - layout.composer_height.get() - last_row.bottom()
    };
    let room_before = room_above_the_composer();

    let room_after = cx.update(|window, cx| {
        composer.update(cx, |editor, cx| {
            editor.insert("one\ntwo\nthree", window, cx)
        });
        layout.measured_for.set(None);
        window.refresh();
        window.draw(cx).clear(cx);
        room_above_the_composer()
    });

    let grown = layout.composer_height.get() - height_before;
    assert!(grown > px(20.), "the composer grew by {grown:?}");
    assert_eq!(room_after, room_before);
}

#[gpui::test]
async fn option_menus_are_built_when_they_open(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([]),
        json!([{
            "id": "mode", "name": "Mode", "category": "mode", "type": "select",
            "currentValue": "ask",
            "options": [{"value": "ask", "name": "Ask"}, {"value": "code", "name": "Code"}],
        }]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let menus_built = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer_area.read(cx).menus_built.get())
    };
    cx.simulate_input("some text");
    settle(cx);
    assert_eq!(menus_built(&view, cx), 0);

    open_popover(cx, "thread-option-mode");
    assert_eq!(menus_built(&view, cx), 1);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    let set = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"]["value"].clone())
        .collect::<Vec<_>>();
    assert_eq!(set, [json!("code")]);
}

#[gpui::test]
async fn opened_entries_stay_open_when_the_entries_before_them_change(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![
            user("change a file"),
            edit_tool("edit-a", "/code/app/a.rs", 3),
            edit_tool("edit-b", "/code/app/b.rs", 3),
        ],
    );
    click_at(cx, "thread-steps-1");
    draw(cx);
    click_at(cx, "thread-tool-2");
    draw(cx);
    assert!(has_bounds(cx, "thread-tool-body-2"));
    assert!(!has_bounds(cx, "thread-tool-body-1"));

    // As when an agent rewinds the conversation past an entry.
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.remove(0);
            cx.notify();
        })
    });
    cx.run_until_parked();
    draw(cx);
    assert!(has_bounds(cx, "thread-tool-body-1"), "b.rs is still open");
    assert!(!has_bounds(cx, "thread-tool-body-0"));

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.remove(thread.entries.len() - 1);
            cx.notify();
        })
    });
    cx.run_until_parked();
    push_entries(&view, cx, vec![edit_tool("edit-c", "/code/app/c.rs", 3)]);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-tool-body-1"),
        "another tool in the same place starts closed"
    );
}

#[gpui::test]
async fn only_open_tools_have_bodies_and_only_shown_diff_lines_are_drawn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        (0..10)
            .map(|index| edit_tool(&format!("edit-{index}"), "/code/app/a.rs", 390))
            .collect(),
    );
    let open_bodies = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.timeline.read(cx).tools.open_bodies())
    };
    draw(cx);
    assert_eq!(open_bodies(&view, cx), 0);

    click_at(cx, "thread-steps-0");
    draw(cx);
    click_at(cx, "thread-tool-9");
    draw(cx);
    assert_eq!(open_bodies(&view, cx), 1);
    let rows = cx.debug_bounds_with_prefix("diff-row-").len();
    assert!(
        (1..100).contains(&rows),
        "{rows} of 390 lines are drawn, those on screen"
    );

    toggle_entry(&view, 9, cx);
    draw(cx);
    assert_eq!(open_bodies(&view, cx), 0);
}

#[gpui::test]
async fn send_and_stop_are_both_there_while_a_turn_runs(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("first");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(has_bounds(cx, "ICON-Stop"));
    assert!(!has_bounds(cx, "ICON-ArrowUp"), "there is nothing to send");
    assert!(!has_bounds(cx, "ICON-QueueMessage"));

    cx.simulate_input("second");
    draw(cx);
    assert!(
        !has_bounds(cx, "ICON-ArrowUp"),
        "this agent takes no messages into a running turn"
    );
    let send = assert_bounds(cx, "ICON-QueueMessage");
    let stop = assert_bounds(cx, "ICON-Stop");
    assert!(send.right() <= stop.left());
    cx.simulate_click(send.center(), Modifiers::none());
    draw(cx);
    assert_eq!(composer_text(&view, cx), "");
    view.read_with(cx, |view, cx| {
        assert!(view.thread.read(cx).status.is_running())
    });
    assert_eq!(sent_messages(&view, cx), ["first"]);
    assert_eq!(
        queued_messages(&view, cx),
        ["second"],
        "it is in the transcript once the agent has it"
    );

    click_at(cx, "ICON-Stop");
    let cancelled = launcher
        .agent()
        .received
        .lock()
        .iter()
        .any(|message| method(message) == Some("session/cancel"));
    assert!(cancelled);
}

fn ask_form(fields: usize) -> Value {
    let properties = (0..fields)
        .map(|index| {
            (
                format!("field{index}"),
                json!({"type": "string", "title": format!("Field {index}")}),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    json!({"mode": "form", "sessionId": "session-1", "message": "Tell me",
        "requestedSchema": {"type": "object", "properties": properties}})
}

/// An agent that asks `form` as soon as it is prompted.
fn asking_agent(form: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask("ask-1", "elicitation/create", form.clone()),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn enter_submits_a_form_and_tab_moves_between_its_fields(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_agent(ask_form(2));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    let editors = view.read_with(cx, |view, cx| {
        let card = view.composer_area.read(cx).elicitation_cards[0].read(cx);
        card.text_editors
            .iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
    });
    cx.update(|window, cx| window.focus(&editors[0].focus_handle(cx), cx));
    cx.simulate_input("one");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("two");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("!");
    cx.simulate_keystrokes("shift-tab");
    cx.simulate_input("?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let answers = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| message["id"] == "ask-1")
        .map(|message| message["result"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        answers,
        [json!({"action": "accept", "content": {"field0": "one!", "field1": "two?"}})]
    );
    let composer_is_focused = view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    });
    assert!(
        composer_is_focused,
        "the focus does not vanish with the card"
    );
}

#[gpui::test]
async fn enter_goes_to_the_next_unanswered_question_before_it_submits(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_agent(ask_form(3));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    let card = view.read_with(cx, |view, cx| {
        view.composer_area.read(cx).elicitation_cards[0].clone()
    });
    let submit_label = |cx: &mut VisualTestContext| {
        card.read_with(cx, |card, cx| card.submit_label(cx).to_string())
    };
    let answers = |launcher: &Arc<FakeLauncher>| {
        launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| message["id"] == "ask-1")
            .map(|message| message["result"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(submit_label(cx), "Submit, 3 unanswered");
    click_at(cx, "elicitation-text-1");
    cx.simulate_input("two");
    click_at(cx, "elicitation-text-0");
    cx.simulate_input("one");
    assert_eq!(submit_label(cx), "Submit, 1 unanswered");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(answers(&launcher), Vec::<Value>::new());
    cx.simulate_input("three");
    assert_eq!(submit_label(cx), "Submit");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher),
        [json!({"action": "accept",
            "content": {"field0": "one", "field1": "two", "field2": "three"}})]
    );
}

#[gpui::test]
async fn enter_submits_a_form_whose_open_questions_need_no_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut form = ask_form(3);
    form["requestedSchema"]["required"] = json!(["field1"]);
    let launcher = asking_agent(form);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    let answers = |launcher: &Arc<FakeLauncher>| {
        launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| message["id"] == "ask-1")
            .map(|message| message["result"].clone())
            .collect::<Vec<_>>()
    };
    click_at(cx, "elicitation-text-0");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher),
        Vec::<Value>::new(),
        "the last question comes before the form is sent"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = answers(&launcher);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["action"], "accept");
    assert_eq!(sent[0]["content"]["field1"], "two");
}

#[gpui::test]
async fn typing_takes_the_error_of_a_form_away(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut form = ask_form(1);
    form["requestedSchema"]["properties"]["field0"]["minLength"] = json!(3);
    let launcher = asking_agent(form);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    click_at(cx, "elicitation-text-0");
    cx.simulate_input("a");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_bounds(cx, "elicitation-error");
    cx.simulate_input("b");
    draw(cx);
    assert!(!has_bounds(cx, "elicitation-error"));
}

#[gpui::test]
async fn tall_cards_scroll_and_leave_the_composer_and_transcript_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    {
        let launcher = asking_agent(ask_form(30));
        let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        draw(cx);

        let island = assert_bounds(cx, "thread-island");
        let column = assert_bounds(cx, "thread-composer-column");
        let composer = assert_bounds(cx, "thread-composer");
        let cards = assert_bounds(cx, "thread-composer-cards");
        assert!(column.size.height <= island.size.height * 0.71);
        assert!(composer.bottom() <= island.bottom());
        assert!(cards.size.height > px(100.));
        assert!(cards.bottom() <= composer.top());

        let scrolled = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| {
                view.composer_area.read(cx).cards_scroll.offset().y
            })
        };
        assert_eq!(scrolled(&view, cx), px(0.));
        scroll_wheel(cx, cards.center(), 0., -200.);
        assert_eq!(scrolled(&view, cx), px(-200.));
    }

    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({
                "a.rs": "", "b.rs": "", "c.rs": "", "d.rs": "", "e.rs": "",
                "f.rs": "", "g.rs": "", "h.rs": "", "i.rs": "", "j.rs": "",
            }),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1180.), px(620.)));
    cx.run_until_parked();
    for _ in 0..9 {
        cx.simulate_input("message");
        cx.simulate_keystrokes("shift-enter");
    }
    cx.simulate_input("message @");
    cx.run_until_parked();
    cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    let island = assert_bounds(cx, "thread-island");
    let footer = assert_bounds(cx, "session-footer");
    let composer = assert_bounds(cx, "thread-composer");
    let send = assert_bounds(cx, "ICON-ArrowUp");
    let suggestions = assert_bounds(cx, "SURFACE-Popup");
    let first = assert_bounds(cx, "suggestion-0");
    let second = assert_bounds(cx, "suggestion-1");
    assert!(
        footer.bottom() <= island.bottom() && footer.top() >= island.top(),
        "the footer ends inside the island: {footer:?} in {island:?}"
    );
    assert!(
        composer.top() >= island.top()
            && composer.bottom() <= island.bottom()
            && composer.left() >= island.left()
            && composer.right() <= island.right(),
        "the whole composer is visible: {composer:?} in {island:?}"
    );
    assert!(
        send.top() >= composer.top() && send.bottom() <= composer.bottom(),
        "the send button is in the composer: {send:?} in {composer:?}"
    );
    assert!(
        suggestions.bottom() <= composer.top(),
        "the list stays above the composer: {suggestions:?} {composer:?}"
    );
    assert!(
        second.top() < suggestions.bottom() && second.top() > first.top(),
        "the list is taller than one row: {suggestions:?} {first:?} {second:?}"
    );
    assert_eq!(
        suggested(&view, cx).len(),
        10,
        "the list has at least eight items"
    );

    for _ in 0..9 {
        cx.simulate_keystrokes("down");
    }
    draw(cx);
    assert_eq!(selected(&view, cx), Some(9));
    let last = assert_bounds(cx, "suggestion-9");
    assert!(
        last.top() >= suggestions.top() && last.bottom() <= suggestions.bottom() + px(1.),
        "the selected row stays in view: {last:?} in {suggestions:?}"
    );
}

#[gpui::test]
async fn messages_with_keywords_are_set_like_the_others(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let message = |word: &str| user(&format!("{word} about this, please. ").repeat(20));
    push_entries(
        &view,
        cx,
        vec![user("first"), message("ultrathonk"), message("ultrathink")],
    );
    draw(cx);
    let plain = assert_bounds(cx, "timeline-row-content-1");
    let keyword = assert_bounds(cx, "timeline-row-content-2");
    assert!(plain.size.height > px(80.), "the message wraps: {plain:?}");
    assert_eq!(plain.size, keyword.size);
}

#[gpui::test]
async fn a_message_with_a_keyword_in_front_of_a_link_is_drawn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let message = |word: &str| user(&format!("{word} on https://zed.dev/docs and more"));
    push_entries(
        &view,
        cx,
        vec![user("first"), message("ultrathonk"), message("ultrathink")],
    );
    draw(cx);
    let plain = assert_bounds(cx, "message-text-1");
    let keyword = assert_bounds(cx, "message-text-2");
    assert_eq!(plain.size, keyword.size);
}

#[gpui::test]
async fn the_way_back_to_the_end_shows_while_rows_below_are_unmeasured(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, many_messages(400));
    draw(cx);
    assert!(!has_bounds(cx, "thread-jump-to-latest"));

    view.update(cx, |view, cx| {
        view.timeline.update(cx, |timeline, cx| {
            timeline.list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            cx.notify();
        })
    });
    draw(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.timeline.read(cx).list.is_scrolled_to_end(),
            None,
            "the rows between here and the end were never measured"
        );
    });
    click_at(cx, "thread-jump-to-latest");
    draw(cx);
    assert!(!has_bounds(cx, "thread-jump-to-latest"));
    assert_eq!(painted_rows(cx).last(), Some(&400));

    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., 300.);
    draw(cx);
    let button = assert_bounds(cx, "thread-jump-to-latest");
    let covers_the_text = cx.update(|window, _| {
        let scale = window.scale_factor();
        window.painted_quads().iter().any(|quad| {
            (quad.bounds.size.width.0 - button.size.width.as_f32() * scale).abs() < 1.
                && (quad.bounds.origin.y.0 - button.top().as_f32() * scale).abs() < 1.
                && quad
                    .background
                    .as_solid()
                    .is_some_and(|color| color.is_opaque())
        })
    });
    assert!(covers_the_text, "the transcript does not show through");
}

#[gpui::test]
async fn the_wheel_over_an_open_diff_scrolls_the_transcript(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![edit_tool("edit", "/code/app/a.rs", 200)]);
    toggle_entry(&view, 0, cx);
    view.update(cx, |view, cx| {
        view.timeline.update(cx, |timeline, cx| {
            timeline.list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            cx.notify();
        })
    });
    draw(cx);
    let before = scroll_top(&view, cx);
    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., -120.);
    draw(cx);
    let after = scroll_top(&view, cx);
    assert_eq!((after.0, after.1 - before.1), (0, px(120.)));
}

#[gpui::test]
async fn a_question_folds_the_plan_until_it_is_answered(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    set_plan(
        &view,
        cx,
        vec![PlanItem {
            content: "Step".into(),
            status: PlanEntryStatus::InProgress,
        }],
    );
    draw(cx);
    assert_bounds(cx, "thread-plan-items");

    launcher.agent().ask(
        "ask-1",
        "elicitation/create",
        json!({"mode": "form", "sessionId": "session-1", "message": "Which one?",
            "requestedSchema": {"type": "object", "properties": {
                "value": {"type": "string", "enum": ["a", "b"]}}}}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "elicitation-card");
    assert_bounds(cx, "thread-plan-header");
    assert!(!has_bounds(cx, "thread-plan-items"));

    click_at(cx, "thread-plan-header");
    draw(cx);
    assert_bounds(cx, "thread-plan-items");
    click_at(cx, "thread-plan-header");
    draw(cx);
    assert!(!has_bounds(cx, "thread-plan-items"));

    click_at(cx, "elicitation-pick-0");
    draw(cx);
    assert_bounds(cx, "thread-plan-items");
}

#[gpui::test]
async fn a_long_plan_step_ends_inside_a_narrow_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(360.), px(700.)));
    set_plan(
        &view,
        cx,
        vec![PlanItem {
            content: "Update the three dependencies in a draft worktree and run every check".into(),
            status: PlanEntryStatus::InProgress,
        }],
    );
    draw(cx);

    let row = assert_bounds(cx, "thread-plan-item-0");
    let text = assert_bounds(cx, "thread-plan-item-text-0");
    assert!(text.right() <= row.right(), "{text:?} {row:?}");
}

#[gpui::test]
async fn the_wheel_over_a_long_plan_scrolls_only_the_plan(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(900.), px(700.)));
    push_entries(&view, cx, many_messages(60));
    let steps = |count: usize| {
        (0..count)
            .map(|step| PlanItem {
                content: format!("Step {step}").into(),
                status: PlanEntryStatus::Pending,
            })
            .collect::<Vec<_>>()
    };
    set_plan(&view, cx, steps(30));
    view.update(cx, |view, cx| {
        view.timeline.update(cx, |timeline, cx| {
            timeline.list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            cx.notify();
        })
    });
    draw(cx);
    let before = scroll_top(&view, cx);
    let first_step = assert_bounds(cx, "thread-plan-item-0");
    let plan = assert_bounds(cx, "thread-plan-items");

    scroll_wheel(cx, plan.center(), 0., -60.);
    draw(cx);
    let moved_step = assert_bounds(cx, "thread-plan-item-0");
    assert_eq!(first_step.top() - moved_step.top(), px(60.));
    assert_eq!(
        scroll_top(&view, cx),
        before,
        "the conversation behind the plan stays where it is"
    );

    scroll_wheel(cx, plan.center(), 0., -5000.);
    scroll_wheel(cx, plan.center(), 0., -60.);
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        before,
        "it does not take over at the end of the plan either"
    );

    set_plan(&view, cx, steps(2));
    draw(cx);
    let short_plan = assert_bounds(cx, "thread-plan-items");
    scroll_wheel(cx, short_plan.center(), 0., -60.);
    draw(cx);
    assert_ne!(
        scroll_top(&view, cx),
        before,
        "a plan with nothing to scroll leaves the wheel to the conversation"
    );
}

pub(super) fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text())
}

/// Moves over the content whose copy button's selector starts with `prefix`, and clicks it.
pub(super) fn click_copy(cx: &mut VisualTestContext, prefix: &str) {
    draw(cx);
    let button = cx
        .debug_bounds_with_prefix(prefix)
        .into_iter()
        .map(|(_, bounds)| bounds)
        .next()
        .expect("a copy button");
    cx.simulate_mouse_move(button.center(), None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
async fn answers_output_and_diffs_can_be_copied(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let mut shell = tool_entry(
        "shell",
        "ls",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    shell.output = Some("a.rs\nb.rs".into());
    let entries = vec![
        answer("An **answer**.", cx),
        ThreadEntry::Tool(shell),
        edit_tool("edit", "/code/app/a.rs", 2),
    ];
    push_entries(&view, cx, entries);
    toggle_entry(&view, 1, cx);
    toggle_entry(&view, 2, cx);

    click_copy(cx, "copy-answer-");
    assert_eq!(copied(cx).as_deref(), Some("An **answer**."));
    click_copy(cx, "copy-tool-shell-");
    assert_eq!(copied(cx).as_deref(), Some("a.rs\nb.rs"));
    click_copy(cx, "copy-tool-edit-");
    let diff = copied(cx).expect("the diff is copied");
    assert!(diff.contains("+line 0\n+line 1\n"), "{diff}");
}

#[gpui::test]
async fn a_file_link_in_a_thought_opens_the_editor_at_its_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({"src": {"main.rs": "one\ntwo\nthree\nfour\n"}}),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let thought = ThreadEntry::Thought {
        text: "[wide wide wide wide wide link](src/main.rs:3)".to_string(),
        started: Instant::now(),
        duration: Some(Duration::from_secs(1)),
    };
    push_entries(&view, cx, vec![thought]);
    toggle_entry(&view, 0, cx);
    draw(cx);
    let body = assert_bounds(cx, "thread-thought-body-0");
    let on_the_link = gpui::point(body.left() + px(30.), body.center().y);
    cx.simulate_mouse_move(on_the_link, None::<MouseButton>, Modifiers::none());
    cx.simulate_click(on_the_link, Modifiers::none());
    cx.run_until_parked();

    let editor_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<MultiWorkspace>())
        .expect("an editor window opened");
    let (title, row) = editor_window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let editor = workspace
                .active_item_as::<Editor>(cx)
                .expect("the file is open");
            let title = editor.read(cx).title(cx).to_string();
            let row = editor.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                editor
                    .selections
                    .newest::<language::Point>(&snapshot.display_snapshot)
                    .head()
                    .row
            });
            (title, row)
        })
        .expect("the window is open");
    assert_eq!(title, "main.rs");
    assert_eq!(row, 2, "the third line");
}

#[gpui::test]
async fn a_file_link_in_an_answer_opens_the_editor_at_its_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({"src": {"main.rs": "one\ntwo\nthree\nfour\n"}}),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let link = answer("[wide wide wide wide wide link](src/main.rs:3)", cx);
    push_entries(&view, cx, vec![link]);
    draw(cx);
    let row = assert_bounds(cx, "timeline-row-content-0");
    let on_the_link = on_the_first_word(row);
    cx.simulate_mouse_move(on_the_link, None::<MouseButton>, Modifiers::none());
    cx.simulate_click(on_the_link, Modifiers::none());
    cx.run_until_parked();

    let editor_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<MultiWorkspace>())
        .expect("an editor window opened");
    let (title, row) = editor_window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let editor = workspace
                .active_item_as::<Editor>(cx)
                .expect("the file is open");
            let title = editor.read(cx).title(cx).to_string();
            let row = editor.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                editor
                    .selections
                    .newest::<language::Point>(&snapshot.display_snapshot)
                    .head()
                    .row
            });
            (title, row)
        })
        .expect("the window is open");
    assert_eq!(title, "main.rs");
    assert_eq!(row, 2, "the third line");
}

/// The name of the file the editor shows, and the row of its cursor, counted from 0.
pub(super) fn opened_editor(cx: &mut VisualTestContext) -> (String, u32) {
    let editor_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<MultiWorkspace>())
        .expect("an editor window opened");
    editor_window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let editor = workspace
                .active_item_as::<Editor>(cx)
                .expect("the file is open");
            let title = editor.read(cx).title(cx).to_string();
            let row = editor.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                editor
                    .selections
                    .newest::<language::Point>(&snapshot.display_snapshot)
                    .head()
                    .row
            });
            (title, row)
        })
        .expect("the window is open")
}

/// Where the first word of a row of one line is: under the gap that parts it from the row above.
fn on_the_first_word(row: gpui::Bounds<gpui::Pixels>) -> gpui::Point<gpui::Pixels> {
    gpui::point(row.left() + px(24.), row.bottom() - px(11.))
}

/// Clicks the first word of a row, which is drawn before and after the files it names were
/// looked up.
fn click_first_word(cx: &mut VisualTestContext, row: usize) {
    draw(cx);
    draw(cx);
    let row = assert_bounds(cx, &format!("timeline-row-content-{row}"));
    let word = on_the_first_word(row);
    cx.simulate_mouse_move(word, None::<MouseButton>, Modifiers::none());
    cx.simulate_click(word, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
async fn a_file_in_backticks_opens_the_editor_at_its_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({"src": {"main.rs": "one\ntwo\nthree\nfour\n"}}),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let named = answer("`src/main.rs:3` has it.", cx);
    push_entries(&view, cx, vec![named]);
    click_first_word(cx, 0);
    assert_eq!(
        opened_editor(cx),
        ("main.rs".to_string(), 2),
        "the third line"
    );
}

#[gpui::test]
async fn code_that_names_no_file_is_not_a_link(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"src": {"main.rs": ""}, "build": ""}))
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let windows = cx.windows().len();
    let texts = [
        "`src/gone.rs:3` is gone.",
        "`localhost:3000` is up.",
        "`127.0.0.1:3000` is up.",
        "`build` is a command here.",
        "`./src/` is a folder.",
    ];
    let answers = texts.map(|text| answer(text, cx));
    push_entries(&view, cx, answers.into());
    for (row, text) in texts.iter().enumerate() {
        click_first_word(cx, row);
        assert_eq!(cx.windows().len(), windows, "{text}");
        assert!(!cx.has_pending_prompt(), "{text}");
        assert_eq!(cx.opened_url(), None, "{text}");
    }
}

#[gpui::test]
async fn a_file_in_backticks_is_a_link_once_the_agent_wrote_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({"src": {}})).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let windows = cx.windows().len();
    let plan = answer("`src/new.rs:2` comes next.", cx);
    push_entries(&view, cx, vec![plan]);
    click_first_word(cx, 0);
    assert_eq!(cx.windows().len(), windows);

    fs.insert_file("/code/app/src/new.rs", b"one\ntwo\n".to_vec())
        .await;
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click_first_word(cx, 0);
    assert_eq!(opened_editor(cx), ("new.rs".to_string(), 1));
}

#[gpui::test]
async fn the_model_list_opens_on_the_model_in_use(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = (0..6)
        .map(|index| json!({"value": format!("model-{index}"), "name": format!("Model {index}")}))
        .collect::<Vec<_>>();
    let launcher = agent(
        json!([]),
        json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "model-3", "options": options}]),
    );
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_popover(cx, "thread-model-picker");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let set = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"]["value"].clone())
        .collect::<Vec<_>>();
    assert_eq!(set, [json!("model-4")]);

    open_popover(cx, "thread-model-picker");
    cx.simulate_keystrokes("pagedown enter");
    cx.run_until_parked();
    let set = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"]["value"].clone())
        .collect::<Vec<_>>();
    assert_eq!(set, [json!("model-4"), json!("model-5")]);
}

#[gpui::test]
async fn a_failed_step_says_why_on_its_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let step = |output: &str, failure: Option<crate::thread::ToolFailure>| {
        let ThreadEntry::Tool(mut tool) = read_tool(1, ToolCallStatus::Failed) else {
            panic!("a tool is expected");
        };
        tool.output = Some(output.to_string().into());
        tool.failure = failure;
        ThreadEntry::Tool(tool)
    };
    let mut reason = |entry: ThreadEntry| {
        push_entries(&view, cx, vec![entry]);
        view.read_with(cx, |view, cx| {
            let thread = view.thread.read(cx);
            let Some(ThreadEntry::Tool(tool)) = thread.entries.iter().last() else {
                panic!("the tool was just added");
            };
            super::super::tool_body::ToolCache::default()
                .prepare(None, super::super::tool_body::ToolLook::Plain, tool, false)
                .summary
                .detail
                .clone()
        })
    };
    assert_eq!(
        reason(step("```\n\nNo such file: a.rs\nTry again\n```", None)).as_deref(),
        Some("No such file: a.rs")
    );
    assert_eq!(
        reason(step(&"long ".repeat(40), None)).map(|reason| reason.chars().count()),
        Some(80)
    );
    assert_eq!(reason(step("   ", None)), None);
    assert_eq!(
        reason(step(
            "The turn was interrupted",
            Some(crate::thread::ToolFailure::Cancelled)
        ))
        .as_deref(),
        Some("Stopped"),
        "nothing else on the row says that it was stopped"
    );
    assert_eq!(
        reason(step("No", Some(crate::thread::ToolFailure::Denied))).as_deref(),
        Some("Denied")
    );
}

#[test]
fn a_failed_kiro_command_says_why_without_kiros_own_lines() {
    use super::super::tool_body::{ToolCache, ToolLook};

    let detail = |printed: &str| {
        let ThreadEntry::Tool(mut tool) = read_tool(0, ToolCallStatus::Failed) else {
            panic!("a step");
        };
        tool.kind = ToolKind::Execute;
        tool.raw_input = Some(json!({"command": "ls /nonexistent-dir"}));
        tool.raw_output = Some(json!(printed));
        tool.output = Some(printed.to_string().into());
        ToolCache::default()
            .prepare(None, ToolLook::Kiro, &tool, false)
            .summary
            .detail
            .clone()
    };
    assert_eq!(
        detail("Output:\nls: /nonexistent-dir: No such file or directory\n\n\nExit Code: 1")
            .as_deref(),
        Some("exit 1")
    );
    assert_eq!(
        detail("Output:\nThe user rejected this tool call.\n\nExit Code: -1").as_deref(),
        Some("The user rejected this tool call.")
    );
}

/// What the line of a step says beside its label.
fn step_detail(view: &Entity<ThreadView>, id: &str, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, cx| {
        let tool = view.thread.read(cx).tool(id).expect("the step");
        super::super::tool_body::ToolCache::default()
            .prepare(None, super::super::tool_body::ToolLook::Plain, tool, false)
            .summary
            .detail
            .as_ref()
            .map(ToString::to_string)
    })
}

#[gpui::test]
async fn a_step_the_user_stopped_says_so(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.update(
                "session-1",
                json!({"sessionUpdate": "tool_call", "toolCallId": "build", "title": "make",
                    "kind": "execute", "status": "in_progress"}),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(step_detail(&view, "build", cx), None, "it runs");
    draw(cx);
    click_at(cx, "thread-tool-header-1");
    draw(cx);
    assert!(!has_bounds(cx, "thread-tool-detail-1"));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(step_detail(&view, "build", cx).as_deref(), Some("Stopped"));
    draw(cx);
    assert_bounds(cx, "thread-tool-detail-1");

    // The agent has its own words for it, which read like an error.
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "build", "status": "failed",
            "content": [{"type": "content",
                "content": {"type": "text", "text": "Exit code 137"}}]}),
    );
    cx.run_until_parked();
    assert_eq!(step_detail(&view, "build", cx).as_deref(), Some("Stopped"));
}

#[gpui::test]
async fn a_step_the_user_rejected_says_so(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "danger", "title": "rm -rf target",
                        "kind": "execute", "status": "pending"},
                    "options": [
                        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "no", "name": "Reject", "kind": "reject_once"}],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let refused = |text: &str| {
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "danger", "status": "failed",
            "content": [{"type": "content", "content": {"type": "text", "text": text}}]})
    };
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    click_at(cx, "permission-option-0-1");
    launcher
        .agent()
        .update("session-1", refused("The user doesn't want to proceed"));
    cx.run_until_parked();
    assert_eq!(step_detail(&view, "danger", cx).as_deref(), Some("Denied"));
}

#[gpui::test]
async fn a_step_the_user_allowed_fails_with_its_reason(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "danger", "title": "rm -rf target",
                        "kind": "execute", "status": "pending"},
                    "options": [
                        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "no", "name": "Reject", "kind": "reject_once"}],
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    click_at(cx, "permission-option-0-0");
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "danger", "status": "failed",
            "content": [{"type": "content",
                "content": {"type": "text", "text": "No such directory"}}]}),
    );
    cx.run_until_parked();
    assert_eq!(
        step_detail(&view, "danger", cx).as_deref(),
        Some("No such directory")
    );
}

#[gpui::test]
async fn a_stopped_edit_says_so_beside_its_line_counts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let mut stopped = edit_tool("stopped", "/code/app/a.rs", 2);
    if let ThreadEntry::Tool(tool) = &mut stopped {
        tool.status = ToolCallStatus::Failed;
        tool.failure = Some(crate::thread::ToolFailure::Cancelled);
    }
    let done = edit_tool("done", "/code/app/b.rs", 2);
    push_entries(&view, cx, vec![stopped, done]);
    draw(cx);
    click_at(cx, "thread-steps-0");
    draw(cx);
    let word = assert_bounds(cx, "thread-tool-detail-0");
    assert!(assert_bounds(cx, "thread-tool-header-0").contains(&word.center()));
    assert!(!has_bounds(cx, "thread-tool-detail-1"));
}

#[gpui::test]
async fn coloured_output_reads_and_copies_as_plain_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    for delta in [
        "10%\r100%\n",
        "\u{1b}[1;3",
        "1merror\u{1b}[0m: no such file\n",
    ] {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "cmd", "title": "make",
                "kind": "execute", "status": "failed",
                "_meta": {"terminal_output_delta": {"data": delta, "terminal_id": "cmd"}}}),
        );
    }
    cx.run_until_parked();
    assert_eq!(step_detail(&view, "cmd", cx).as_deref(), Some("100%"));
    click_at(cx, "thread-tool-header-0");
    click_copy(cx, "copy-tool-cmd-");
    assert_eq!(copied(cx).as_deref(), Some("100%\nerror: no such file\n"));
}

/// A picture of one colour, as agents send it.
fn picture(width: u32, height: u32) -> Value {
    use base64::Engine as _;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a picture can be written");
    json!({"type": "image", "mimeType": "image/png",
        "data": base64::engine::general_purpose::STANDARD.encode(png.into_inner())})
}

fn assert_is_twice_as_wide_as_high(picture: gpui::Bounds<gpui::Pixels>) {
    let ratio = picture.size.width / picture.size.height;
    assert!(
        (ratio - 2.).abs() < 0.05,
        "it is not distorted: {picture:?}"
    );
}

#[gpui::test]
async fn a_step_shows_the_picture_it_returned(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(900.)));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "shot", "title": "Take a screenshot",
            "kind": "other", "status": "in_progress"}),
    );
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "shot", "status": "completed",
            "content": [{"type": "content", "content": picture(2400, 1200)}]}),
    );
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "tool-shot-0-picture-0"));

    click_at(cx, "thread-tool-header-0");
    draw(cx);
    let shown = assert_bounds(cx, "tool-shot-0-picture-0");
    assert!(
        shown.size.width > px(300.),
        "it can be recognized: {shown:?}"
    );
    assert!(
        shown.size.height <= px(400.),
        "it is made smaller: {shown:?}"
    );
    assert_is_twice_as_wide_as_high(shown);
    assert_bounds(cx, "tool-shot-0-picture-0-ready");

    cx.simulate_resize(gpui::size(px(500.), px(900.)));
    draw(cx);
    let row = assert_bounds(cx, "timeline-row-content-0");
    let shown = assert_bounds(cx, "tool-shot-0-picture-0");
    assert!(shown.right() <= row.right(), "{shown:?} in {row:?}");
    assert_is_twice_as_wide_as_high(shown);

    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert!(!has_bounds(cx, "tool-shot-0-picture-0"));
}

#[gpui::test]
async fn a_picture_that_cannot_be_read_says_so(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "shot", "title": "Take a screenshot",
            "kind": "other", "status": "completed", "content": [
                {"type": "content",
                    "content": {"type": "image", "data": "AA==", "mimeType": "image/png"}},
                {"type": "content", "content": picture(20, 10)}]}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert_bounds(cx, "tool-shot-0-picture-0-unreadable");
    let small = assert_bounds(cx, "tool-shot-0-picture-1");
    assert_eq!(
        small.size,
        gpui::size(px(20.), px(10.)),
        "it is not blown up"
    );
}

#[gpui::test]
async fn an_answer_shows_its_picture_between_its_texts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    for content in [
        json!({"type": "text", "text": "Here is the chart:"}),
        picture(400, 200),
        json!({"type": "text", "text": "It goes up."}),
    ] {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "agent_message_chunk", "content": content}),
        );
    }
    cx.run_until_parked();
    steps_of_time(cx, Duration::from_millis(100), 5);
    draw(cx);
    let first = assert_bounds(cx, "timeline-row-content-0");
    let shown = assert_bounds(cx, "answer-0-picture-0");
    assert_is_twice_as_wide_as_high(shown);
    assert!(shown.top() > first.top() + px(15.), "below the first text");
    let second = assert_bounds(cx, "timeline-row-content-1");
    assert!(second.top() >= shown.bottom(), "above the second text");

    let copy_first = cx
        .debug_bounds_with_prefix("copy-answer-")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .min_by_key(|bounds| bounds.top())
        .expect("the text has a copy button");
    cx.simulate_mouse_move(copy_first.center(), None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(copy_first.center(), Modifiers::none());
    assert_eq!(copied(cx).as_deref(), Some("Here is the chart:"));
}

#[gpui::test]
async fn an_answer_can_be_only_a_picture(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": picture(400, 200)}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "answer-0-picture-0");
    assert!(
        cx.debug_bounds_with_prefix("copy-answer-").is_empty(),
        "there is no text to copy"
    );
}

#[gpui::test]
async fn an_unchanged_tool_is_worked_out_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![edit_tool("edit", "/code/app/a.rs", 5)]);
    let summary = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let timeline = view.timeline.read(cx);
            let thread = view.thread.read(cx);
            let tool = thread.tool("edit").expect("the tool");
            timeline
                .tools
                .prepare(None, super::super::tool_body::ToolLook::Plain, tool, false)
                .summary
        })
    };
    let first = summary(&view, cx);
    push_entries(&view, cx, vec![user("more")]);
    assert!(std::rc::Rc::ptr_eq(&first, &summary(&view, cx)));

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            let mut entries = thread.entries.take();
            entries[0] = edit_tool("edit", "/code/app/b.rs", 5);
            thread.entries.replace(entries);
            cx.notify();
        })
    });
    let changed = summary(&view, cx);
    assert!(!std::rc::Rc::ptr_eq(&first, &changed));
    assert!(changed.label.contains("b.rs"));
}

#[test]
fn omp_output_is_built_only_for_open_changed_tools() {
    use super::super::tool_body::{ToolCache, ToolLook};
    let tool = tool_entry(
        "bash",
        "$ ls",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("bash"),
        Some(json!({"command": "ls"})),
        Some(json!({
            "content": [{"type": "text", "text": "line\n".repeat(200)}],
            "details": {"exitCode": 0}
        })),
    );
    crate::thread::omp::reset_result_text_calls();
    let cache = ToolCache::default();
    let closed = cache.prepare(None, ToolLook::Omp, &tool, false);
    assert!(closed.sections.is_none());
    assert_eq!(
        crate::thread::omp::result_text_calls(),
        0,
        "a closed row does not build the output"
    );
    let opened = cache.prepare(None, ToolLook::Omp, &tool, true);
    assert!(opened.sections.is_some());
    assert_eq!(
        crate::thread::omp::result_text_calls(),
        1,
        "an open row builds the output once"
    );
    let again = cache.prepare(None, ToolLook::Omp, &tool, true);
    assert_eq!(
        crate::thread::omp::result_text_calls(),
        1,
        "an unchanged tool keeps its body"
    );
    assert!(std::rc::Rc::ptr_eq(
        opened.sections.as_ref().expect("the body"),
        again.sections.as_ref().expect("the body")
    ));
    let mut changed = tool.clone();
    changed.raw_output = Some(json!({
        "content": [{"type": "text", "text": "line\n".repeat(201)}],
        "details": {"exitCode": 0}
    }));
    let rebuilt = cache.prepare(None, ToolLook::Omp, &changed, true);
    assert_eq!(
        crate::thread::omp::result_text_calls(),
        2,
        "a changed tool builds its body again"
    );
    assert!(!std::rc::Rc::ptr_eq(
        opened.sections.as_ref().expect("the body"),
        rebuilt.sections.as_ref().expect("the body")
    ));
    crate::thread::omp::reset_result_text_calls();
    let header = crate::thread::omp::tool_header(&tool).expect("a known tool");
    assert!(header.has_body);
    assert_eq!(
        crate::thread::omp::result_text_calls(),
        0,
        "the header does not build the output"
    );
}

const TRANSCRIPTS: &str =
    "/nonexistent/agents-window-test-home/.omp/agent/sessions/-code-app/2026-01-01_session-1";

pub(super) fn two_running_subagents() -> ThreadEntry {
    ThreadEntry::Tool(tool_entry(
        "task",
        "task",
        ToolKind::Other,
        ToolCallStatus::InProgress,
        Some("task"),
        None,
        Some(json!({"details": {"progress": [
            {"index": 0, "id": "Scanner", "agent": "scout", "status": "running",
                "assignment": "List the files", "currentToolIntent": "Listing",
                "recentTools": [{"tool": "bash", "args": "ls"}],
                "recentOutput": ["second", "first"], "toolCount": 2, "durationMs": 0},
            {"index": 1, "id": "Reader", "agent": "scout", "status": "running",
                "assignment": "Read the readme"}
        ]}})),
    ))
}

fn transcript_line(message: Value) -> String {
    format!("{}\n", json!({"type": "message", "message": message}))
}

fn scroll_top(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> (usize, gpui::Pixels) {
    view.read_with(cx, |view, cx| {
        let top = view.timeline.read(cx).list.logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    })
}

#[gpui::test]
async fn an_omp_subagent_opens_to_what_it_writes_and_back_keeps_the_place(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &agent(json!([]), json!([])), &app_state, cx);
    let mut written = format!("{}\n", json!({"type": "session", "id": "subagent"}));
    written.push_str(&transcript_line(json!({"role": "user",
        "content": [{"type": "text", "text": "Complete assignment"}]})));
    written.push_str(&transcript_line(json!({"role": "assistant", "content": [
        {"type": "thinking", "thinking": "Look around."},
        {"type": "text", "text": "Listing the files."},
        {"type": "toolCall", "id": "call-1", "name": "read",
            "arguments": {"path": "README.md"}}]})));
    written.push_str(&transcript_line(
        json!({"role": "toolResult", "toolCallId": "call-1",
        "toolName": "read", "content": [{"type": "text", "text": "# Readme"}],
        "isError": false}),
    ));
    let fs = app_state.fs.as_fake();
    fs.insert_tree(TRANSCRIPTS, json!({"Scanner.jsonl": written.clone()}))
        .await;
    let transcript = format!("{TRANSCRIPTS}/Scanner.jsonl");
    let mut entries = (0..60)
        .map(|index| user(&format!("message {index}")))
        .collect::<Vec<_>>();
    entries.push(two_running_subagents());
    push_entries(&view, cx, entries);
    draw(cx);
    let line = assert_bounds(cx, "thread-tool-60");
    assert!(line.size.height < px(40.), "one line: {line:?}");
    assert_bounds(cx, "thread-subagent-row-Scanner");
    assert_bounds(cx, "thread-subagent-row-Reader");

    cx.simulate_keystrokes("pageup");
    draw(cx);
    let place = scroll_top(&view, cx);
    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    assert!(!has_bounds(cx, "thread-scrollbar"), "the conversation left");
    for selector in [
        "subagent-view",
        "thread-composer",
        "thread-subagent-row-open-Scanner",
        "thread-child-task-Scanner",
        "thread-child-said-Scanner-Thought(0)",
        "thread-child-said-Scanner-Message(1)",
        "thread-child-tool-Scanner-2",
    ] {
        assert_bounds(cx, selector);
    }
    assert!(!has_bounds(cx, "subagent-progress-Scanner"));

    let next = transcript_line(json!({"role": "assistant",
        "content": [{"type": "text", "text": "Done."}]}));
    let (beginning, rest) = next.split_at(20);
    for (appended, is_shown) in [(beginning, false), (rest, true)] {
        written.push_str(appended);
        fs.insert_file(&transcript, written.clone().into_bytes())
            .await;
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        draw(cx);
        assert_eq!(
            has_bounds(cx, "thread-child-said-Scanner-Message(3)"),
            is_shown
        );
    }

    click_at(cx, "subagent-back");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert!(!has_bounds(cx, "thread-subagent-row-open-Scanner"));
    assert_eq!(scroll_top(&view, cx), place);

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert_eq!(scroll_top(&view, cx), place);
    view.update_in(cx, |view, window, cx| {
        assert!(view.composer().focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
async fn an_omp_subagent_without_a_transcript_shows_its_progress_until_it_is_gone(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &agent(json!([]), json!([])), &app_state, cx);
    push_entries(&view, cx, vec![two_running_subagents()]);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    for selector in [
        "thread-child-task-Scanner",
        "subagent-progress-activity-Scanner",
        "subagent-progress-tool-Scanner-0",
        "thread-child-report-Scanner",
        "subagent-stats",
    ] {
        assert_bounds(cx, selector);
    }

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.remove(0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert!(!has_bounds(cx, "thread-subagents"));
}

#[gpui::test]
async fn a_claude_code_subagent_opens_from_the_bar_and_the_conversation_and_stops(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                        "title": "Scout", "capabilities": {"cancel": {}},
                        "state": {"background": [], "state": "running"}}),
                );
                agent.update(
                    "child-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Looking."}}),
                );
            }
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(cx);

    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    assert_bounds(cx, "subagent-name");
    assert_bounds(cx, "thread-child-said-child-1-Message(0)");
    launcher.agent().update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read a.rs",
            "kind": "read", "status": "completed"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-child-tool-child-1-1");

    click_at(cx, "stop-subagent-child-1");
    let cancelled = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/cancel"))
        .map(|message| message["params"].clone())
        .collect::<Vec<_>>();
    assert_eq!(cancelled, [json!({"sessionId": "child-1"})]);

    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    click_at(cx, "thread-child-1-child-1");
    draw(cx);
    assert_bounds(cx, "subagent-view");
    click_at(cx, "subagent-back");
    draw(cx);
    assert!(!has_bounds(cx, "subagent-view"));
    assert_bounds(cx, "thread-child-1-child-1");
}

#[gpui::test]
async fn an_opened_subagent_has_the_way_to_its_end_and_the_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1", "title": "Scout",
            "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "session-1", "recipientSessionId": "child-1",
            "content": [{"type": "text", "text": "Read the spec"}]}),
    );
    let report = "A paragraph of the report.\n\n".repeat(80);
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": report}}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-subagent-row-child-1");
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-jump-to-latest"),
        "the end of a running subagent is followed"
    );

    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., 400.);
    click_at(cx, "thread-jump-to-latest");
    draw(cx);
    assert!(!has_bounds(cx, "thread-jump-to-latest"));
    agent.update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "ls", "title": "ls",
            "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "a.rs"}}]}),
    );
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Copy Output");
    assert_eq!(copied(cx).as_deref(), Some("a.rs"));
    let above_the_tool = assert_bounds(cx, "thread-child-tool-child-1-1");
    controls_tests::right_click_at(
        cx,
        gpui::point(above_the_tool.center().x, above_the_tool.top() - px(60.)),
    );
    click_at(cx, "MENU_ITEM-Copy Message");
    assert_eq!(
        copied(cx).as_deref().map(str::trim_end),
        Some(report.trim_end())
    );

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Copy Conversation as Markdown");
    let conversation = copied(cx).expect("the conversation is copied");
    let position = |text: &str| conversation.find(text).expect("it is all there");
    assert!(position("Read the spec") < position("A paragraph of the report."));

    controls_tests::right_click(cx, "thread-child-tool-child-1-1");
    click_at(cx, "MENU_ITEM-Scroll to Top");
    draw(cx);
    assert_bounds(cx, "thread-child-task-child-1");
    assert!(!has_bounds(cx, "thread-child-tool-child-1-1"));
    controls_tests::right_click(cx, "thread-child-task-text-child-1");
    click_at(cx, "MENU_ITEM-Scroll to Bottom");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-child-tool-child-1-1");
    view.read_with(cx, |view, cx| {
        let opened = view.timeline.read(cx).opened.as_ref();
        assert!(opened.is_some_and(|opened| opened.list.is_following_tail()));
    });
}

#[gpui::test]
async fn finished_subagents_stay_in_the_bar_until_the_next_turn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                if message["params"]["prompt"][0]["text"] == "go" {
                    for state in [
                        json!({"background": [], "state": "running"}),
                        json!({"background": [], "state": "idle", "stopReason": "end_turn"}),
                    ] {
                        agent.update(
                            "session-1",
                            json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
                                "title": "Scout", "state": state}),
                        );
                    }
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-subagents-header");
    assert_bounds(cx, "thread-subagent-row-child-1");

    cx.simulate_input("next");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "thread-subagents"));
}
