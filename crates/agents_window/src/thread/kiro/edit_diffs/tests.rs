use gpui::TestAppContext;
use serde_json::{Value, json};

use crate::thread::{
    ToolEntry,
    kiro::tests::{kiro_agent, session_id, start},
};

const PATH: &str = "/code/app/notes.txt";

fn diff(old_text: &str, new_text: &str) -> Value {
    json!([{"type": "diff", "path": PATH, "oldText": old_text, "newText": new_text}])
}

fn edit_call(id: &str, raw_input: Value, content: Value) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Write File",
        "kind": "edit", "status": "pending", "rawInput": raw_input, "content": content})
}

fn texts(tool: &ToolEntry) -> Vec<(Option<&str>, &str)> {
    tool.diffs
        .iter()
        .map(|diff| (diff.file.old_text.as_deref(), diff.file.new_text.as_str()))
        .collect()
}

#[gpui::test]
async fn a_file_kiro_writes_from_nothing_is_new_and_a_changed_one_is_not(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let agent = launcher.agent();
    agent.update(
        &session_id(),
        edit_call("write-1", json!({"path": PATH, "text": "one\n"}), json!([])),
    );
    agent.update(
        &session_id(),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "write-1",
            "status": "completed", "content": diff("", "one\n")}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("write-1").expect("the write tool");
        assert_eq!(texts(tool), [(None, "one\n")]);
        let changed = thread.changed_diffs();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].file.old_text, None);
    });

    agent.update(
        &session_id(),
        edit_call(
            "write-2",
            json!({"path": PATH, "text": "two\n"}),
            diff("one\n", "two\n"),
        ),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("write-2").expect("the second write");
        assert_eq!(texts(tool), [(Some("one\n"), "two\n")]);
    });
}
