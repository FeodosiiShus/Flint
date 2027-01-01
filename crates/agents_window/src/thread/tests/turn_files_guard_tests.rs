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
            .flat_map(|index| thread.turn_files(index).iter())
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

/// A Kiro tangent merge: when the summary turn ends, its closing checkpoint
/// is still being taken, so the switch the merge asks for must wait for it
/// and then happen — with its stored follow-up — instead of being refused
/// and leaving that follow-up behind for the next switch.
#[gpui::test]
async fn a_kiro_merge_waits_for_the_closing_checkpoint_then_switches(cx: &mut TestAppContext) {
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
    let fail_load = Arc::new(Mutex::new(true));
    let launcher = kiro_agent(pending_turn.clone(), fail_load.clone());
    let thread = start_harness(Harness::KiroCli, &launcher, None, None, cx);
    cx.run_until_parked();

    let agent = launcher.agent();
    // A prompt, so the turn has an opening checkpoint; the agent's answer is
    // the summary the merge collects.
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

    // The turn edited a file, so its rows must survive the switch: the
    // switch goes on only after the rows of the turn that ended are stored
    // in the transcript it leaves (which becomes the previous session, and
    // comes back if the switch fails).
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

    // The summary turn ends: its closing checkpoint is still being taken, so
    // the merge switch is asked for while it is pending. The merge is left
    // open, as `merge_kiro_tangent` left it; `finish_turn` then asks for the
    // switch in the same step, when the checkpoint is still pending.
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
    cx.run_until_parked();

    // The merge load fails: the session switched away from comes back with
    // its turn's files intact, and the merge prompt was not sent into it.
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.session_id(),
            Some("session-1"),
            "a failed merge switch returns to the session it left"
        );
        let files: Vec<String> = (0..thread.entries.len())
            .flat_map(|index| thread.turn_files(index).iter())
            .map(|row| row.path().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            files,
            ["/code/app/merge.ts"],
            "the turn that ended keeps its files when the switch away from it fails"
        );
        assert!(
            !thread.entries.iter().any(|entry| matches!(
                entry,
                ThreadEntry::User { text, .. }
                    if text.contains("Merged findings from")
            )),
            "the merge prompt was not sent into the session the switch failed from"
        );
    });

    // It succeeds on the next try: the destination shows the merge prompt.
    *fail_load.lock() = false;
    thread.update(cx, |thread, cx| {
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
        thread.finish_kiro_turn(
            crate::thread::kiro::commands::TurnOutcome::Finished,
            Some(0),
            cx,
        );
    });
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.session_id(),
            Some("root-1"),
            "the merge switch happens once the closing checkpoint lands"
        );
        assert!(
            thread.entries.iter().any(|entry| matches!(
                entry,
                ThreadEntry::User { text, .. }
                    if text.contains("Merging findings from")
            )),
            "the merge prompt is delivered in the destination session"
        );
    });
}
