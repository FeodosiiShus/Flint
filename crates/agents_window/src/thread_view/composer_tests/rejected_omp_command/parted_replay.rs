use super::*;
use crate::thread::{ToolFailure, sessions::PastSession};

fn held_load_agent() -> (Arc<FakeLauncher>, Arc<parking_lot::Mutex<Option<Value>>>) {
    let load_id = Arc::new(parking_lot::Mutex::new(None));
    let load_for_agent = load_id.clone();
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true, "sessionCapabilities": {"list": {}}}}),
            ),
            Some("session/load") => *load_for_agent.lock() = Some(id.clone()),
            _ => {}
        }
    }));
    (launcher, load_id)
}

fn replay_user(agent: &crate::acp::tests::FakeAgentHandle, text: &str) {
    agent.update(
        "session-1",
        json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

fn replay_agent(agent: &crate::acp::tests::FakeAgentHandle, text: &str) {
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
}

fn replay_refused_edit(agent: &crate::acp::tests::FakeAgentHandle) {
    let mut call = edit_call("edit-two", "src/сбой-🚀.txt");
    call["status"] = json!("failed");
    call["content"] = json!([{"type": "content", "content":
        {"type": "text", "text": "не удалось записать файл 🚀"}}]);
    agent.update("session-1", call);
}

#[gpui::test]
async fn a_refusal_is_denied_again_when_the_load_is_handed_to_what_ran(cx: &mut TestAppContext) {
    // When the load ends without its usual finish — the session fails to set up
    // while the replay is still coming in — entries run so far take the place
    // of the kept end, and the rest of the replay arrives after that handover,
    // as it does for a long conversation in several parts. The refusal still
    // comes back from what was kept, and so do the notice and the numbers of
    // the turn. The same prompt twice: what is kept belongs to the later turn,
    // whose last part here is answered only after the load itself finished, so
    // its notice and numbers are flushed when the load finishes.
    let app_state = init(cx);
    let (view, cx) = open_thread(Harness::Omp, asking_agent(), &app_state, cx);
    let entries = same_prompt_turns(cx, true);
    push_entries(&view, cx, entries);
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (hold_load, load_id) = held_load_agent();
    let (view, cx) = open_restored(hold_load.clone(), &app_state, tail, cx);
    cx.run_until_parked();
    let agent = hold_load.agent();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(
            thread.stored_tail().is_some(),
            "the replay has not arrived yet"
        );
    });
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.fail("the session could not be set up".into(), cx);
        })
    });
    cx.run_until_parked();
    // The first part of the replay ends inside the first turn: only one of the
    // two equal prompts has arrived, so nothing says yet which turn it is.
    replay_user(&agent, "продолжай 🚀");
    replay_agent(&agent, "First.");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert!(
            thread.stored_tail().is_none(),
            "the first part has taken the place of the kept end"
        );
        assert_eq!(
            shown_of(thread),
            ["user: продолжай 🚀", "agent: First."],
            "the later turn's notice and numbers are not in this turn"
        );
    });
    replay_user(&agent, "продолжай 🚀");
    cx.run_until_parked();
    agent.update("session-1", edit_call("edit-one", "src/файл-🚀.txt"));
    agent.update("session-1", edit_done("edit-one"));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "user: продолжай 🚀",
                "tool: edit-one",
            ],
            "its notice is not placed before its tools have arrived"
        );
    });
    replay_refused_edit(&agent);
    cx.run_until_parked();

    let line = steps_line(&view, cx);
    assert_eq!(line.text.as_ref(), "Edited src/файл-🚀.txt, 1 denied");
    assert!(line.failed_range.is_none(), "a refusal is not a failure");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let tool = thread.tool("edit-two").expect("the replayed call");
        assert_eq!(tool.failure, Some(ToolFailure::Denied));
        assert_eq!(tool.output, None, "the failure is not shown as output");
    });
    // The load ends now, before the answer of the last turn has arrived: its
    // notice and numbers are flushed into that turn.
    let Some(id) = load_id.lock().clone() else {
        panic!("the load was asked for");
    };
    agent.respond(&id, json!({}));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "turn: 3s 300 tok",
                "user: продолжай 🚀",
                "notice: Remote Control connected 🚀",
                "tool: edit-one",
                "tool: edit-two",
                "turn: 12s 1200 tok",
            ],
            "the notice and numbers stand in the later turn"
        );
    });
    replay_agent(&agent, "Done.");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            [
                "user: продолжай 🚀",
                "agent: First.",
                "turn: 3s 300 tok",
                "user: продолжай 🚀",
                "notice: Remote Control connected 🚀",
                "tool: edit-one",
                "tool: edit-two",
                "turn: 12s 1200 tok",
                "agent: Done.",
            ],
            "the first turn keeps its own numbers, and nothing is shown twice"
        );
    });
}

#[gpui::test]
async fn another_session_gets_nothing_of_a_half_replayed_one(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open_thread(Harness::Omp, asking_agent(), &app_state, cx);
    let entries = same_prompt_turns(cx, true);
    push_entries(&view, cx, entries);
    let tail = view
        .read_with(cx, |view, cx| view.thread.read(cx).tail_to_store())
        .expect("the conversation is kept");

    let (hold_load, load_id) = held_load_agent();
    let (view, cx) = open_restored(hold_load.clone(), &app_state, tail, cx);
    cx.run_until_parked();
    let agent = hold_load.agent();
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.fail("the session could not be set up".into(), cx);
        })
    });
    replay_user(&agent, "продолжай 🚀");
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            let other = PastSession {
                id: "session-2".into(),
                cwd: thread.directory.clone(),
                title: None,
                updated_at: None,
            };
            thread.resume_session(other, cx);
        })
    });
    cx.run_until_parked();
    for update in [
        json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text", "text": "продолжай 🚀"}}),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Другое 🚀"}}),
    ] {
        agent.update("session-2", update);
    }
    // The same call id as the previous session's refused edit, and this load is
    // given up on too, so whatever was still kept would be applied here.
    let mut call = edit_call("edit-two", "src/другой-🚀.txt");
    call["status"] = json!("failed");
    agent.update("session-2", call);
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.fail("the session could not be set up".into(), cx);
        })
    });
    let Some(id) = load_id.lock().clone() else {
        panic!("the other session was asked for");
    };
    agent.respond(&id, json!({}));
    cx.run_until_parked();

    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            shown_of(thread),
            ["user: продолжай 🚀", "agent: Другое 🚀", "tool: edit-two"]
        );
        let tool = thread.tool("edit-two").expect("the replayed call");
        assert_eq!(tool.failure, None, "nobody refused this one");
    });
}
