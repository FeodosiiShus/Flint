use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use parking_lot::Mutex;
use serde_json::{Value, json};

#[gpui::test]
async fn a_first_turn_after_a_new_conversation_remembers_its_files(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let launcher = {
        let pending_turn = pending_turn.clone();
        Arc::new(FakeLauncher::new(move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "agentCapabilities": {
                        "promptCapabilities": {"image": true}}}),
                ),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1"}));
                }
                Some("session/prompt") => {
                    let mut pending_turn = pending_turn.lock();
                    if pending_turn.is_none() {
                        *pending_turn = Some(id.clone());
                    } else {
                        agent.respond(
                            id,
                            json!({"stopReason": "end_turn",
                            "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
                        );
                    }
                }
                _ => {}
            }
        }))
    };
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();

    let edit = |agent: &FakeAgentHandle, id: &str, path: &str, old: &str, new: &str| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": path, "oldText": old, "newText": new}]}),
        );
    };
    thread.update(cx, |thread, cx| thread.send("first".into(), cx));
    cx.run_until_parked();
    edit(
        &launcher.agent(),
        "edit-first",
        "/code/app/first.ts",
        "one\n",
        "one\ntwo\n",
    );
    cx.run_until_parked();
    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher.agent().respond(
        &first_turn,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let rows = (0..thread.entries.len())
            .flat_map(|index| thread.turn_files(index).iter())
            .collect::<Vec<_>>();
        assert_eq!(
            rows.iter()
                .map(|row| row.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["/code/app/first.ts"],
            "the first turn of the first session remembers its file"
        );
    });

    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    *pending_turn.lock() = None;
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    edit(
        &launcher.agent(),
        "edit-second",
        "/code/app/second.ts",
        "one\n",
        "one\ntwo\n",
    );
    cx.run_until_parked();
    let second_turn = pending_turn.lock().clone().expect("the second turn runs");
    launcher.agent().respond(
        &second_turn,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let rows = (0..thread.entries.len())
            .flat_map(|index| thread.turn_files(index).iter())
            .collect::<Vec<_>>();
        assert_eq!(
            rows.iter()
                .map(|row| row.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["/code/app/second.ts"],
            "the first turn of the new session remembers its file"
        );
    });
}
