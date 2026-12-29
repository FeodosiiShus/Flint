use crate::acp::tests::FakeAgentHandle;

use super::*;

fn kiro_line_words(
    view: &Entity<ThreadView>,
    rows: std::ops::Range<usize>,
    cx: &mut VisualTestContext,
) -> super::super::steps::LineText {
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        super::super::steps::line_text(thread.shown_entries(), rows, &thread.directory)
    })
}

fn kiro_read_call(path: &str) -> (Value, Value) {
    let call = json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "read_tooluse_1",
        "title": "Read File",
        "kind": "read",
        "status": "pending",
        "rawInput": {"path": path, "offset": null, "limit": null},
        "locations": [{"path": path}],
    });
    let completed = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": "read_tooluse_1",
        "status": "completed",
        "rawOutput": {
            "message": format!("<file name=\"{path}\" language=\"rust\">\n<content>\nfn main() {{}}\n</content>\n</file>"),
        },
    });
    (call, completed)
}

fn kiro_edit_call(id: &str, path: &str, lines: usize) -> (Value, Value) {
    let call = json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "title": format!("Edit {path}"),
        "kind": "edit",
        "status": "pending",
        "rawInput": {"path": path},
        "locations": [{"path": path}],
    });
    let text = (0..lines)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let completed = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": "completed",
        "content": [{"type": "diff", "path": path, "oldText": "", "newText": text}],
    });
    (call, completed)
}

fn kiro_stream_thought_and_read(agent: &FakeAgentHandle) {
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "I will create one file and change another."},
        }),
    );
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "\n"},
        }),
    );
    let (call, completed) = kiro_read_call("/code/app/first.rs");
    agent.update("session-1", call);
    agent.update("session-1", completed);
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "   "},
        }),
    );
}

fn kiro_stream_edits(agent: &FakeAgentHandle) {
    for (id, path) in [
        ("write_tooluse_1", "/code/app/created.rs"),
        ("edit_tooluse_1", "/code/app/changed.rs"),
    ] {
        let (call, completed) = kiro_edit_call(id, path, 4);
        agent.update("session-1", call);
        agent.update("session-1", completed);
    }
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "Both files are ready."},
        }),
    );
    for text in ["Created", " ", "and ", "changed."] {
        agent.update(
            "session-1",
            json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
            }),
        );
    }
}

#[gpui::test]
async fn kiro_thoughts_and_reads_fold_into_one_line_without_blank_messages(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = super::agent_that_keeps_working();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    cx.simulate_input("Create one file and change another.");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let agent = launcher.agent();
    kiro_stream_thought_and_read(&agent);
    kiro_stream_edits(&agent);
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    draw(cx);

    assert_bounds(cx, "thread-steps-1");
    assert_bounds(cx, "thread-steps-3");
    assert_bounds(cx, "thread-thought-5");
    assert!(!has_bounds(cx, "thread-thought-1"));
    assert!(!has_bounds(cx, "thread-tool-2"));
    assert!(!has_bounds(cx, "timeline-row-content-2"));
    assert!(!has_bounds(cx, "timeline-row-content-4"));

    assert_eq!(
        kiro_line_words(&view, 1..3, cx).text.as_ref(),
        "Read 1 file"
    );
    let edit = kiro_line_words(&view, 3..5, cx);
    assert_eq!(edit.text.as_ref(), "Edited 2 files");
    assert_eq!(edit.counts, Some((8, 0)));
    assert_eq!(kiro_line_words(&view, 5..6, cx).text.as_ref(), "Thought");

    let steps = assert_bounds(cx, "thread-steps-1");
    let edited = assert_bounds(cx, "thread-steps-3");
    let thought = assert_bounds(cx, "thread-thought-5");
    let first_gap = edited.top() - steps.bottom();
    let second_gap = thought.top() - edited.bottom();
    assert!(
        (first_gap.as_f32() - second_gap.as_f32()).abs() <= 1.,
        "the gaps after the thought and the read are larger than after the edit: {first_gap:?} and {second_gap:?}"
    );

    click_at(cx, "thread-steps-1");
    draw(cx);
    assert_bounds(cx, "thread-thought-1");
    assert_bounds(cx, "thread-tool-2");

    let replies = view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .shown_entries()
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(replies, ["Created and changed."]);
}
