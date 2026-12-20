use super::*;
use parking_lot::Mutex;
use std::sync::Arc;

#[gpui::test]
async fn compacting_clears_when_the_request_fails(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/session/compact") {
            agent.fail(&message["id"], "cannot compact");
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert!(!kiro.compacting);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: true }
                if text.contains("cannot compact")
        )));
    });
}

#[gpui::test]
async fn compacting_clears_when_the_agent_refuses(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/session/compact") {
            agent.respond(
                &message["id"],
                json!({"success": false, "message": "busy right now"}),
            );
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert!(!kiro.compacting);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: true } if text == "busy right now"
        )));
    });
}

#[gpui::test]
async fn last_turn_credits_retain_previous_credits_when_a_turn_reports_none(cx: &mut TestAppContext) {
    let turns = Arc::new(Mutex::new(0usize));
    let turn_counter = turns.clone();
    let launcher = kiro_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let mut count = turn_counter.lock();
        *count += 1;
        let turn = *count;
        drop(count);
        if turn == 1 {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                    "kind": "turn_completion",
                    "promptTurnSummaries": [
                        {"usage": 0.5, "unit": "credit", "unitPlural": "credits"}
                    ],
                    "tokenUsage": {"inputTokens": 10, "outputTokens": 5},
                }}}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.kiro().expect("kiro state").last_turn_credits.len(), 1);
    });
    send(&thread, "second", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert_eq!(kiro.last_turn_credits.len(), 1);
    });
}

#[gpui::test]
async fn rewind_blocks_sending_while_the_fork_is_in_flight(cx: &mut TestAppContext) {
    let fork_id = Arc::new(Mutex::new(None::<Value>));
    let pending_fork = fork_id.clone();
    let launcher = kiro_agent(move |message, agent| {
        match method(message) {
            Some("session/prompt") => {
                let assigned = fixture(fixtures::PROMPT_FAILED)[0].clone();
                agent.update(&session_id(), assigned["params"]["update"].clone());
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
            Some("session/fork") => {
                *pending_fork.lock() = Some(message["id"].clone());
            }
            Some("session/load") => {
                agent.respond(&message["id"], json!({}));
            }
            _ => {}
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.read_with(cx, |thread, _| assert!(thread.can_rewind_kiro(0)));
    thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting);
    });
    thread.update(cx, |thread, cx| thread.send("queued".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    let fork = fork_id.lock().take().expect("fork pending");
    launcher.agent().respond(&fork, fixture(fixtures::FORK));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}
