use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use parking_lot::Mutex;
use serde_json::{Value, json};

fn kiro_agent(
    pending_turn: Arc<Mutex<Option<Value>>>,
    fail_load: Arc<Mutex<bool>>,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true,
                    "promptCapabilities": {"image": true},
                    "sessionCapabilities": {"list": {}, "close": {}, "delete": {}, "fork": {}}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
            }
            Some("session/load") => {
                if *fail_load.lock() {
                    agent.fail(id, "the stored session is gone");
                } else {
                    agent.respond(id, json!({"sessionId": "root-1"}));
                }
            }
            Some("session/prompt") => {
                let mut pending = pending_turn.lock();
                if pending.is_none() {
                    *pending = Some(id.clone());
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
}

/// Ticks one task at a time until the switch and its merge prompt have
/// both landed, asserting the dropped closing checkpoint had not
/// finished at that moment: parking would let its random delays elapse
/// and hide a switch (or a follow-up) that waits for it. Fails if either
/// never lands within the bound.
fn tick_until_switched_and_delivered_while_pending(
    thread: &gpui::Entity<crate::thread::AgentThread>,
    cx: &mut TestAppContext,
) {
    let finished_at_start = thread.read_with(cx, |thread, _| {
        thread.turn_files_snapshots_finished_for_test()
    });
    for _ in 0..500 {
        let (finished, switched, delivered) = thread.read_with(cx, |thread, _| {
            (
                thread.turn_files_snapshots_finished_for_test(),
                thread.session_id() == Some("root-1"),
                thread.entries.iter().any(|entry| {
                    matches!(
                        entry,
                        crate::thread::ThreadEntry::User { text, .. }
                            if text.contains("Merging findings from")
                    )
                }),
            )
        });
        if switched && delivered {
            assert_eq!(
                finished, finished_at_start,
                "the switch and its prompt landed only after the dropped closing checkpoint finished"
            );
            return;
        }
        cx.executor().tick();
    }
    panic!("the merge switch and its prompt never landed");
}

#[gpui::test]
async fn unprompted_work_keeps_its_files_when_a_prompt_replaces_it(cx: &mut TestAppContext) {
    // With an fs and a repository the closing checkpoint really is taken, so
    // the prompt waits for it instead of starting in the no-snapshot path.
    let app_state = cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state.clone(), cx);
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({".git": {}, "unprompted.ts": "one\n"}))
        .await;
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

    // Work the agent took up without a prompt, with one edit in it.
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Working on my own"}}),
    );
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-unprompted",
            "title": "Edit", "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/unprompted.ts",
                "oldText": "one\n", "newText": "one\ntwo\n"}]}),
    );
    cx.run_until_parked();
    // The unprompted edit reaches the fake filesystem too, after the opening
    // checkpoint of that work has been taken.
    for _ in 0..500 {
        let ready = thread.read_with(cx, |thread, _| thread.turn_files_opening_ready_for_test());
        if ready {
            break;
        }
        cx.run_until_parked();
        cx.executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    app_state
        .fs
        .as_fake()
        .insert_file(
            std::path::Path::new("/code/app/unprompted.ts"),
            b"one\ntwo\n".to_vec(),
        )
        .await;
    cx.run_until_parked();

    // A prompt gives way to the unprompted work, but its files stay with it.
    thread.update(cx, |thread, cx| thread.send("a prompt".into(), cx));
    cx.run_until_parked();
    let prompt_turn = pending_turn.lock().clone().expect("the prompt runs");
    launcher.agent().respond(
        &prompt_turn,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
    );
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        let paths: Vec<String> = (0..thread.entries.len())
            .flat_map(|index| thread.turn_files(index).1.iter())
            .map(|row| row.path().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            paths,
            ["/code/app/unprompted.ts"],
            "the unprompted work remembers its file when a prompt replaces it"
        );
    });
}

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
            .flat_map(|index| thread.turn_files(index).1.iter())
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
            .flat_map(|index| thread.turn_files(index).1.iter())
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

/// Ends the merge prompt running in `root-1`, then shows the next
/// session starts a turn of its own at once.
fn next_session_starts_a_turn(
    thread: &gpui::Entity<crate::thread::AgentThread>,
    launcher: &Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) {
    // The next session can start a turn at once. The merge prompt is
    // the turn running in root now; ending it frees the session for
    // this message, which must then go out: the closing checkpoint of
    // the turn left behind was dropped on leaving (its task's
    // generation no longer matches), so nothing is left waiting for
    // it to clear the flag.
    cx.run_until_parked();
    let root_turn = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .filter_map(|message| {
            let texts: Vec<String> = message["params"]["prompt"]
                .as_array()?
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str).map(ToOwned::to_owned))
                .collect();
            texts
                .iter()
                .any(|text| text.contains("Merged findings from"))
                .then(|| message["id"].clone())
        })
        .next_back()
        .expect("the merge prompt runs in the destination session");
    launcher.agent().respond(
        &root_turn,
        json!({"stopReason": "end_turn",
        "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
    );
    cx.run_until_parked();
    assert!(
        !thread.read_with(cx, |th, _| th.turn_files_snapshot_pending_for_test()),
        "leaving the session cleared the dropped snapshot, so the next session is not held by it"
    );
    thread.update(cx, |thread, cx| thread.send("next in root".into(), cx));
    // The message goes out once this turn's own closing
    // checkpoint lands; tick bounded until it is sent, then park.
    let mut sent = false;
    for _ in 0..500 {
        let prompts = requests(&launcher, "session/prompt");
        if prompts.iter().any(|prompt| {
            serde_json::to_string(&prompt["params"]["prompt"])
                .is_ok_and(|text| text.contains("next in root"))
        }) {
            sent = true;
            break;
        }
        cx.executor().tick();
    }
    assert!(sent, "the next message never went out");
    cx.run_until_parked();
}

/// A Kiro tangent merge right after a turn: the switch goes on at once,
/// while the closing checkpoint of the summary turn is still being taken,
/// and delivers its prompt in the destination. The files of that turn are
/// dropped with the session left behind, and the next session can start a
/// turn at once.
#[gpui::test]
async fn a_kiro_merge_right_after_a_turn_switches_at_once_and_delivers_its_prompt(
    cx: &mut TestAppContext,
) {
    let app_state = cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state.clone(), cx);
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({".git": {}, "a.rs": "one\n"}))
        .await;
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let fail_load = Arc::new(Mutex::new(false));
    let launcher = kiro_agent(pending_turn.clone(), fail_load.clone());
    let thread = start_harness(Harness::KiroCli, &launcher, None, None, cx);
    cx.run_until_parked();

    let agent = launcher.agent();
    thread.update(cx, |thread, cx| thread.send("check the cache".into(), cx));
    cx.run_until_parked();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "The cache is fine."}}),
    );
    cx.run_until_parked();
    for _ in 0..500 {
        let ready = thread.read_with(cx, |thread, _| thread.turn_files_opening_ready_for_test());
        if ready {
            break;
        }
        cx.run_until_parked();
        cx.executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-merge",
            "title": "Edit", "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/merge.ts",
                "oldText": "one\n", "newText": "one\ntwo\n"}]}),
    );
    cx.run_until_parked();
    app_state
        .fs
        .as_fake()
        .insert_file(
            std::path::Path::new("/code/app/merge.ts"),
            b"one\ntwo\n".to_vec(),
        )
        .await;
    cx.run_until_parked();

    // The summary turn ends with a merge waiting: `finish_turn` asks for
    // the switch in the same step, while the closing checkpoint is still
    // being taken. On the restored code the switch goes on at once.
    thread.update(cx, |thread, _cx| {
        if let Some(kiro) = thread.kiro.as_mut() {
            kiro.merge = Some(crate::thread::kiro::commands::Merge {
                request_entry: 0,
                destination: crate::thread::kiro::commands::KiroSession {
                    id: "root-1".into(),
                    title: "root".into(),
                    parent: None,
                    created_at: None,
                    updated_at: None,
                },
                source_label: "tangent \"ddb\"".into(),
                branch: None,
            });
        }
    });
    let turn = pending_turn.lock().clone().expect("the turn runs");
    launcher.agent().respond(
        &turn,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 10, "outputTokens": 20, "totalTokens": 30}}),
    );
    // Tick one task at a time until the switch happens, asserting the
    // snapshot is still pending at every step (see the helper): parking
    // would let the checkpoint's random delays elapse and hide a switch
    // that waits for it.
    tick_until_switched_and_delivered_while_pending(&thread, cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.session_id(),
            Some("root-1"),
            "the merge switch happens at once, without waiting for the closing checkpoint"
        );
        assert!(
            thread.entries.iter().any(|entry| matches!(
                entry,
                ThreadEntry::User { text, .. }
                    if text.contains("Merging findings from")
            )),
            "the merge prompt is delivered in the destination session"
        );
        let files: Vec<String> = (0..thread.entries.len())
            .flat_map(|index| thread.turn_files(index).1.iter())
            .map(|row| row.path().to_string_lossy().into_owned())
            .collect();
        assert!(
            files.is_empty(),
            "the files of the turn left behind are dropped with its session, got {files:?}"
        );
    });

    next_session_starts_a_turn(&thread, &launcher, cx);
}
