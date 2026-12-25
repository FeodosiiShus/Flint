//! What a thread tells its listeners, how a streamed answer appears, what the
//! message queue sends, and how much work a long session costs.

use std::{cell::Cell, time::Duration};

use super::{
    child_sessions::ChildState,
    lifecycle_tests::{
        agent, end_turn, held_load, messages, past_session, prompts, requests, send, start,
        start_with,
    },
    message_queue::QueuedMessageId,
    streaming_text::{REVEAL_INTERVAL, REVEAL_TIME},
    tests::{queued_texts, scripted_agent},
    *,
};
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use gpui::{ImageFormat, TestAppContext};
use parking_lot::Mutex;
use serde_json::json;

/// What a listener of a thread hears.
struct Listener {
    events: Rc<RefCell<Vec<ThreadEvent>>>,
    notifications: Rc<Cell<usize>>,
    /// The number of entries at each notification or event, without repeats.
    lengths: Rc<RefCell<Vec<usize>>>,
}

impl Listener {
    fn new(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Self {
        let listener = Self {
            events: Rc::default(),
            notifications: Rc::default(),
            lengths: Rc::default(),
        };
        cx.update(|cx| {
            cx.observe(thread, {
                let notifications = listener.notifications.clone();
                move |_, _| notifications.set(notifications.get() + 1)
            })
            .detach();
            cx.subscribe(thread, {
                let events = listener.events.clone();
                let lengths = listener.lengths.clone();
                move |thread, event: &ThreadEvent, cx| {
                    events.borrow_mut().push(event.clone());
                    let length = thread.read(cx).entries.len();
                    let mut lengths = lengths.borrow_mut();
                    if lengths.last() != Some(&length) {
                        lengths.push(length);
                    }
                }
            })
            .detach();
        });
        listener
    }

    fn take(&self) -> Vec<ThreadEvent> {
        self.events.borrow_mut().drain(..).collect()
    }

    /// The events about entries heard since the last call.
    fn take_entry_events(&self) -> Vec<ThreadEvent> {
        self.take()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    ThreadEvent::NewEntry(_)
                        | ThreadEvent::EntryUpdated(_)
                        | ThreadEvent::EntriesRemoved(_)
                        | ThreadEvent::EntriesReset
                )
            })
            .collect()
    }
}

fn steering_agent(outcome: &'static str) -> Arc<FakeLauncher> {
    agent(move |message, agent| match method(message) {
        Some("initialize") => {
            agent.respond(
                &message["id"],
                json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
            );
            true
        }
        Some("_session/steering") => {
            agent.respond(&message["id"], json!({"outcome": outcome}));
            true
        }
        _ => false,
    })
}

fn say(launcher: &FakeLauncher, text: &str, cx: &mut TestAppContext) {
    launcher.agent().update("session-1", chunk(text));
    cx.run_until_parked();
}

fn chunk(text: &str) -> Value {
    json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
}

fn edit(id: &str, status: &str, new_text: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Edit", "kind": "edit",
        "status": status, "content": [{"type": "diff", "path": format!("/code/app/{id}.rs"),
            "oldText": "a\n", "newText": new_text}]})
}

fn update(launcher: &FakeLauncher, update: Value, cx: &mut TestAppContext) {
    launcher.agent().update("session-1", update);
    cx.run_until_parked();
}

fn answer(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> (Entity<Markdown>, String, String) {
    thread.read_with(cx, |thread, cx| {
        thread
            .entries
            .iter()
            .rev()
            .find_map(|entry| match entry {
                ThreadEntry::Assistant { text, markdown } => Some((
                    markdown.clone(),
                    text.clone(),
                    markdown.read(cx).source().to_string(),
                )),
                _ => None,
            })
            .expect("the agent said something")
    })
}

fn queued_ids(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Vec<QueuedMessageId> {
    thread.read_with(cx, |thread, _| {
        thread.queue().iter().map(|queued| queued.id).collect()
    })
}

fn queued(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Vec<String> {
    thread.read_with(cx, |thread, _| queued_texts(thread))
}

fn sent_texts(launcher: &FakeLauncher) -> Vec<String> {
    prompts(launcher)
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

#[gpui::test]
async fn a_message_sent_mid_sentence_stays_below_it(cx: &mut TestAppContext) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    let part = |id: Option<&str>, text: &str| {
        let mut part = chunk(text);
        if let Some(id) = id {
            part["messageId"] = json!(id);
        }
        part
    };
    send(&thread, "go", cx);
    update(&launcher, part(Some("one"), "Which skill "), cx);
    send(&thread, "also this", cx);
    update(&launcher, part(Some("one"), "do you mean?"), cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            ["> go", "Which skill do you mean?", "> also this"]
        );
    });

    send(&thread, "and that", cx);
    update(&launcher, part(None, "Both."), cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            [
                "> go",
                "Which skill do you mean?",
                "> also this",
                "> and that",
                "Both.",
            ]
        );
    });
}

#[gpui::test]
async fn each_entry_is_told_of_on_its_own(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let listener = Listener::new(&thread, cx);
    send(&thread, "hello", cx);
    assert_eq!(listener.take_entry_events(), [ThreadEvent::NewEntry(0)]);

    let notifications = listener.notifications.get();
    say(&launcher, "on it", cx);
    assert_eq!(listener.take_entry_events(), [ThreadEvent::NewEntry(1)]);
    say(&launcher, " now", cx);
    assert_eq!(listener.take_entry_events(), [ThreadEvent::EntryUpdated(1)]);
    assert_eq!(
        listener.notifications.get(),
        notifications,
        "nothing but the entries changed"
    );

    update(
        &launcher,
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "Run",
            "kind": "execute", "status": "in_progress"}),
        cx,
    );
    assert_eq!(listener.take_entry_events(), [ThreadEvent::NewEntry(2)]);
    say(&launcher, "done", cx);
    listener.take();
    update(
        &launcher,
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1", "status": "completed"}),
        cx,
    );
    assert_eq!(listener.take(), [ThreadEvent::EntryUpdated(2)]);
    assert_eq!(listener.notifications.get(), notifications);

    update(
        &launcher,
        json!({"sessionUpdate": "usage_update", "used": 10, "size": 100}),
        cx,
    );
    assert_eq!(listener.take(), []);
    assert_eq!(listener.notifications.get(), notifications + 1);
}

#[gpui::test]
async fn a_permission_updates_the_entry_of_its_tool(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    let tool =
        json!({"toolCallId": "run-1", "title": "Run", "kind": "execute", "status": "pending"});
    let mut call = tool.clone();
    call["sessionUpdate"] = json!("tool_call");
    update(&launcher, call, cx);
    say(&launcher, "may I?", cx);
    let listener = Listener::new(&thread, cx);
    let ask = |id: &str, cx: &mut TestAppContext| {
        launcher.agent().ask(
            id,
            "session/request_permission",
            json!({"sessionId": "session-1", "toolCall": tool,
                "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}),
        );
        cx.run_until_parked();
    };
    let updated = [ThreadEvent::EntryUpdated(1)];

    ask("permission-1", cx);
    assert_eq!(listener.take_entry_events(), updated, "asked");
    let request = thread.read_with(cx, |thread, _| thread.permissions[0].request_id.clone());
    thread.update(cx, |thread, cx| {
        thread.answer_permission(&request, Some("allow".into()), cx)
    });
    cx.run_until_parked();
    assert_eq!(listener.take_entry_events(), updated, "answered");

    ask("permission-2", cx);
    listener.take();
    launcher.agent().exit();
    cx.run_until_parked();
    assert!(
        listener.take_entry_events().contains(&updated[0]),
        "nobody waits for the answer any more"
    );
}

#[gpui::test]
async fn a_subagent_updates_the_entry_that_shows_it(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start_with(Harness::Codex, None, None, &launcher, cx);
    cx.run_until_parked();
    send(&thread, "hello", cx);
    let state = |child: &str, parent: &str, state: &str| {
        launcher.agent().update(
            parent,
            json!({"sessionUpdate": "subagent_update", "sessionId": child,
                "state": {"state": state}}),
        );
    };
    state("child-1", "session-1", "running");
    cx.run_until_parked();
    say(&launcher, "waiting", cx);
    let listener = Listener::new(&thread, cx);
    launcher.agent().update("child-1", chunk("looking"));
    cx.run_until_parked();
    assert_eq!(listener.take_entry_events(), [ThreadEvent::EntryUpdated(1)]);
    state("child-1", "session-1", "completed");
    cx.run_until_parked();
    assert_eq!(listener.take_entry_events(), [ThreadEvent::EntryUpdated(1)]);
    thread.read_with(cx, |thread, _| {
        let child = thread
            .children
            .get("child-1")
            .expect("the subagent is known");
        assert_ne!(child.state, ChildState::Running);
    });
}

#[gpui::test]
async fn only_changed_options_are_told_of(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let listener = Listener::new(&thread, cx);
    send(&thread, "hello", cx);
    for _ in 0..20 {
        say(&launcher, "word ", cx);
    }
    end_turn(&launcher, cx);
    assert!(!listener.take().contains(&ThreadEvent::OptionsChanged));
    thread.update(cx, |thread, cx| {
        thread.set_option("model", "opus".into(), cx)
    });
    cx.run_until_parked();
    assert!(listener.take().contains(&ThreadEvent::OptionsChanged));
}

#[gpui::test]
async fn a_session_is_told_of_once_it_is_open(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start_with(Harness::ClaudeCode, None, None, &launcher, cx);
    let listener = Listener::new(&thread, cx);
    let changes = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        listener
            .take()
            .into_iter()
            .filter_map(|event| match event {
                ThreadEvent::SessionChanged { session_id, change } => {
                    Some((session_id.to_string(), change))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        changes(cx),
        [("session-1".to_string(), SessionChange::Started)]
    );
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    assert_eq!(
        changes(cx),
        [("session-2".to_string(), SessionChange::Switched)]
    );
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    assert_eq!(
        changes(cx),
        [("earlier".to_string(), SessionChange::Switched)]
    );
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    assert_eq!(changes(cx), [], "it is the same session");
}

#[gpui::test]
async fn a_streamed_answer_appears_evenly_in_one_markdown(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    say(&launcher, "First. ", cx);
    let burst = "ünïcödé ".repeat(100);
    say(&launcher, &burst, cx);
    let (markdown, text, shown) = answer(&thread, cx);
    assert_eq!(text, format!("First. {burst}"), "the entry has all of it");
    assert_eq!(shown, "First. ", "a burst does not show at once");

    cx.executor().advance_clock(REVEAL_INTERVAL);
    cx.run_until_parked();
    let (_, _, shown) = answer(&thread, cx);
    assert!(shown.len() > "First. ".len() && shown.len() < text.len());
    assert!(text.starts_with(&shown));

    for _ in 0..REVEAL_TIME.as_millis() / REVEAL_INTERVAL.as_millis() {
        cx.executor().advance_clock(REVEAL_INTERVAL);
        cx.run_until_parked();
    }
    let (same, _, shown) = answer(&thread, cx);
    assert_eq!(shown, text);
    assert_eq!(same, markdown);

    say(&launcher, "More.", cx);
    cx.executor().advance_clock(REVEAL_TIME * 2);
    cx.run_until_parked();
    let (same, text, shown) = answer(&thread, cx);
    assert_eq!(shown, text);
    assert_eq!(same, markdown, "the markdown is never made anew");
}

#[gpui::test]
async fn an_answer_shows_as_a_whole_when_it_ends(cx: &mut TestAppContext) {
    let ends: [(
        &str,
        fn(&Entity<AgentThread>, &FakeLauncher, &mut TestAppContext),
    ); 5] = [
        ("tool call", |_, launcher, cx| {
            update(launcher, edit("a", "pending", "b\n"), cx)
        }),
        ("turn end", |_, launcher, cx| {
            let id = requests(launcher, "session/prompt")[0]["id"].clone();
            launcher
                .agent()
                .respond(&id, json!({"stopReason": "end_turn"}));
            cx.run_until_parked();
        }),
        ("stop", |thread, _, cx| {
            thread.update(cx, |thread, cx| thread.cancel(cx))
        }),
        ("exit", |_, launcher, cx| {
            launcher.agent().exit();
            cx.run_until_parked();
        }),
        ("another message", |_, launcher, cx| {
            update(
                launcher,
                json!({"sessionUpdate": "agent_message_chunk", "messageId": "next",
                    "content": {"type": "text", "text": "x"}}),
                cx,
            );
        }),
    ];
    for (name, end) in ends {
        let launcher = agent(|_, _| false);
        let thread = start(&launcher, cx);
        send(&thread, "hello", cx);
        say(&launcher, "First. ", cx);
        say(&launcher, "And a lot more.", cx);
        let (markdown, text, shown) = answer(&thread, cx);
        assert_ne!(shown, text, "{name}");
        end(&thread, &launcher, cx);
        markdown.read_with(cx, |markdown, _| {
            assert_eq!(markdown.source(), "First. And a lot more.", "{name}")
        });
    }
}

#[gpui::test]
async fn queued_messages_keep_their_images_and_stay_out_of_the_transcript(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, b"pixels".to_vec()));
    let listener = Listener::new(&thread, cx);
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image.clone()]);
        thread.send("second".into(), cx);
        thread.send("third".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(listener.take(), [ThreadEvent::QueueChanged]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> first"]);
        let images = thread
            .queue()
            .iter()
            .map(|queued| queued.message.images.clone())
            .collect::<Vec<_>>();
        assert_eq!(images, [vec![image], Vec::new()]);
    });

    end_turn(&launcher, cx);
    let events = listener.take();
    let count = |event: ThreadEvent| events.iter().filter(|heard| **heard == event).count();
    assert_eq!(count(ThreadEvent::MessageSent), 1);
    assert_eq!(count(ThreadEvent::QueueChanged), 1);
    let sent = requests(&launcher, "session/prompt");
    assert_eq!(
        sent[1]["params"]["prompt"],
        json!([
            {"type": "text", "text": "second"},
            {"type": "image", "data": "cGl4ZWxz", "mimeType": "image/png"},
        ])
    );
    end_turn(&launcher, cx);
    let sent = requests(&launcher, "session/prompt");
    assert_eq!(
        sent[2]["params"]["prompt"],
        json!([{"type": "text", "text": "third"}])
    );
}

#[gpui::test]
async fn a_queued_message_can_be_removed_and_changed(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    for text in ["first", "second", "third", "fourth"] {
        send(&thread, text, cx);
    }
    let ids = queued_ids(&thread, cx);
    thread.update(cx, |thread, cx| {
        let removed = thread.remove_queued_message(ids[1], cx);
        assert_eq!(removed, Some("third".to_string().into()));
        assert_eq!(thread.remove_queued_message(ids[1], cx), None);
        assert_eq!(
            thread
                .begin_queued_edit(ids[0], cx)
                .map(|message| message.text)
                .as_deref(),
            Some("second")
        );
        assert_eq!(thread.queue().edited(), Some(ids[0]));
    });
    end_turn(&launcher, cx);
    assert_eq!(
        sent_texts(&launcher),
        ["first"],
        "a message being changed holds up the ones behind it"
    );
    thread.update(cx, |thread, cx| {
        thread.finish_queued_edit(Some(" changed ".to_string().into()), cx)
    });
    cx.run_until_parked();
    assert_eq!(sent_texts(&launcher), ["first", "changed"]);
    assert_eq!(queued(&thread, cx), ["fourth"]);

    thread.update(cx, |thread, cx| {
        thread.begin_queued_edit(ids[2], cx);
        thread.finish_queued_edit(None, cx);
    });
    assert_eq!(queued(&thread, cx), ["fourth"], "it was left as it was");
    thread.update(cx, |thread, cx| {
        thread.begin_queued_edit(ids[2], cx);
        thread.finish_queued_edit(Some(" ".to_string().into()), cx);
    });
    assert!(queued(&thread, cx).is_empty());
}

#[gpui::test]
async fn a_message_sent_now_ends_the_turn_and_goes_first(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    for text in ["first", "second", "third"] {
        send(&thread, text, cx);
    }
    let third = queued_ids(&thread, cx)[1];
    for _ in 0..2 {
        thread.update(cx, |thread, cx| thread.send_queued_message_now(third, cx));
        cx.run_until_parked();
    }
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    assert_eq!(sent_texts(&launcher), ["first"], "the turn has not ended");
    let id = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    assert_eq!(sent_texts(&launcher), ["first", "third"]);

    thread.update(cx, |thread, cx| thread.send_queued_message_now(third, cx));
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/cancel").len(),
        1,
        "a message that is gone stops no turn"
    );
    assert_eq!(queued(&thread, cx), ["second"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "third", "second"]);
}

#[gpui::test]
async fn a_failed_turn_is_reported_as_an_error_not_a_finished_turn(cx: &mut TestAppContext) {
    let turns = Arc::new(Mutex::new(0));
    let launcher = agent({
        move |message, agent| {
            if method(message) != Some("session/prompt") {
                return false;
            }
            let mut turns = turns.lock();
            *turns += 1;
            if *turns == 1 {
                agent.fail(&message["id"], "overloaded");
            } else {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
            true
        }
    });
    let thread = start(&launcher, cx);
    let listener = Listener::new(&thread, cx);
    send(&thread, "one", cx);
    thread.read_with(cx, |thread, _| {
        assert!(thread.last_turn_failed());
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
    let events = listener.take();
    assert!(!events.contains(&ThreadEvent::TurnFinished));
    assert!(events.contains(&ThreadEvent::StatusChanged));

    send(&thread, "two", cx);
    thread.read_with(cx, |thread, _| assert!(!thread.last_turn_failed()));
    assert!(listener.take().contains(&ThreadEvent::TurnFinished));
}

#[gpui::test]
async fn a_message_sent_now_joins_a_turn_that_can_be_steered(cx: &mut TestAppContext) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.update(cx, |thread, cx| {
        let mut queue = MessageQueue::default();
        queue.push("second".to_string().into());
        queue.push("third".to_string().into());
        thread.inherit_queue(queue, cx);
    });
    let third = queued_ids(&thread, cx)[1];
    thread.update(cx, |thread, cx| thread.send_queued_message_now(third, cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);
    assert!(requests(&launcher, "session/cancel").is_empty());
    assert_eq!(queued(&thread, cx), ["second"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> first", "> third"]);
    });
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "second"]);

    let launcher = steering_agent("promptRequired");
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.update(cx, |thread, cx| {
        let mut queue = MessageQueue::default();
        queue.push("second".to_string().into());
        queue.push("third".to_string().into());
        thread.inherit_queue(queue, cx);
    });
    let third = queued_ids(&thread, cx)[1];
    thread.update(cx, |thread, cx| thread.send_queued_message_now(third, cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    assert_eq!(queued(&thread, cx), ["third", "second"]);
    thread.read_with(cx, |thread, _| assert_eq!(messages(thread), ["> first"]));
    let first = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher
        .agent()
        .respond(&first, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    assert_eq!(sent_texts(&launcher), ["first", "third"]);
    assert_eq!(queued(&thread, cx), ["second"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "third", "second"]);
}

#[gpui::test]
async fn a_message_the_turn_refuses_goes_back_to_the_queue(cx: &mut TestAppContext) {
    let launcher = steering_agent("promptRequired");
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    say(&launcher, "working", cx);
    let listener = Listener::new(&thread, cx);
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> first", "working", "> second"]);
    });
    launcher.agent().update("session-1", chunk("still"));
    cx.run_until_parked();
    let events = listener.take_entry_events();
    assert_eq!(events.first(), Some(&ThreadEvent::NewEntry(2)));
    assert!(
        events.contains(&ThreadEvent::EntriesRemoved(2..3)),
        "{events:?}"
    );
    assert_eq!(queued(&thread, cx), ["second"]);
    thread.read_with(cx, |thread, _| {
        assert!(!messages(thread).contains(&"> second".to_string()));
    });
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "second"]);
    assert!(queued(&thread, cx).is_empty());
}

#[gpui::test]
async fn queued_messages_wait_for_the_user_after_a_stop_or_a_failure(cx: &mut TestAppContext) {
    for fails in [false, true] {
        let launcher = agent(|_, _| false);
        let thread = start(&launcher, cx);
        send(&thread, "first", cx);
        send(&thread, "second", cx);
        let id = requests(&launcher, "session/prompt")[0]["id"].clone();
        if fails {
            launcher.agent().fail(&id, "overloaded");
        } else {
            thread.update(cx, |thread, cx| thread.cancel(cx));
            launcher
                .agent()
                .respond(&id, json!({"stopReason": "cancelled"}));
        }
        cx.run_until_parked();
        assert_eq!(sent_texts(&launcher), ["first"], "fails: {fails}");
        assert_eq!(queued(&thread, cx), ["second"]);
        thread.read_with(cx, |thread, _| assert!(thread.queue().is_paused()));

        send(&thread, "third", cx);
        thread.read_with(cx, |thread, _| assert!(!thread.queue().is_paused()));
        end_turn(&launcher, cx);
        assert_eq!(sent_texts(&launcher), ["first", "third", "second"]);
    }
}

#[gpui::test]
async fn restore_paused_messages_keeps_them_for_the_user(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, b"pixels".to_vec()));
    thread.update(cx, |thread, cx| {
        thread.restore_paused_messages(
            vec![
                UserMessage::from("first".to_string()),
                UserMessage {
                    text: "second".into(),
                    images: vec![image],
                },
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(sent_texts(&launcher).is_empty());
    thread.read_with(cx, |thread, _| {
        assert!(thread.queue().is_paused());
        let queued = thread.queue().iter().collect::<Vec<_>>();
        assert_eq!(
            queued
                .iter()
                .map(|queued| queued.message.text.to_string())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(queued[1].message.images.len(), 1);
    });
    send(&thread, "third", cx);
    assert_eq!(sent_texts(&launcher), ["third"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["third", "first"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["third", "first", "second"]);
}

#[gpui::test]
async fn unanswered_messages_keep_the_images_of_every_message(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1,
            "agentCapabilities": {"promptCapabilities": {"image": true}},
            "_meta": {"steering": {"supported": true}}}),
        json!({"sessionId": "session-1"}),
        |message, agent| {
            if method(message) == Some("_session/steering") {
                agent.respond(&message["id"], json!({"outcome": "injected"}));
            }
        },
    );
    let thread = start(&launcher, cx);
    let image = Arc::new(Image::from_bytes(ImageFormat::Png, b"pixels".to_vec()));
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image.clone()]);
        thread.send("first".into(), cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let unanswered = thread.unanswered_messages();
        assert_eq!(unanswered.len(), 1);
        assert_eq!(unanswered[0].text, "first");
        assert_eq!(unanswered[0].images.len(), 1);
    });
    thread.update(cx, |thread, cx| {
        thread.attach_images(vec![image]);
        thread.send("second".into(), cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let unanswered = thread.unanswered_messages();
        assert_eq!(
            unanswered
                .iter()
                .map(|message| (message.text.to_string(), message.images.len()))
                .collect::<Vec<_>>(),
            [("first".to_string(), 1), ("second".to_string(), 1)]
        );
    });
    let prompt = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher.agent().respond(
        &prompt,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 1, "outputTokens": 1, "totalTokens": 2}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.unanswered_messages().is_empty());
    });
}

#[gpui::test]
async fn another_session_does_not_get_the_queued_messages(cx: &mut TestAppContext) {
    for fails in [false, true] {
        let (launcher, finish) = held_load(fails);
        let thread = start(&launcher, cx);
        send(&thread, "first", cx);
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, b"pixels".to_vec()));
        thread.update(cx, |thread, cx| {
            thread.attach_images(vec![image]);
            thread.send("second".into(), cx);
        });
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.cancel(cx));
        let id = requests(&launcher, "session/prompt")[0]["id"].clone();
        launcher
            .agent()
            .respond(&id, json!({"stopReason": "cancelled"}));
        cx.run_until_parked();
        thread.update(cx, |thread, cx| {
            thread.resume_session(past_session("earlier"), cx)
        });
        cx.run_until_parked();
        assert!(queued(&thread, cx).is_empty());
        finish(&launcher);
        cx.run_until_parked();
        if fails {
            assert_eq!(queued(&thread, cx), ["second"], "it is the old session");
            thread.read_with(cx, |thread, _| {
                assert!(thread.queue().is_paused());
                assert_eq!(
                    thread
                        .queue()
                        .iter()
                        .map(|queued| queued.message.images.len())
                        .collect::<Vec<_>>(),
                    [1]
                );
            });
        } else {
            assert!(queued(&thread, cx).is_empty());
        }
        assert_eq!(sent_texts(&launcher), ["first"]);
    }
}

#[gpui::test]
async fn a_cleared_conversation_keeps_the_queued_messages(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    send(&thread, "second", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    let first = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher
        .agent()
        .respond(&first, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(queued(&thread, cx), ["second"]);
    thread.read_with(cx, |thread, _| assert!(thread.queue().is_paused()));
    assert_eq!(sent_texts(&launcher), ["first"]);
}

#[gpui::test]
async fn a_command_sent_during_a_turn_waits_for_its_end(cx: &mut TestAppContext) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "status", "description": "Show the status"},
            {"name": "flint-tree", "description": "Flint's own"}]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            thread
                .commands
                .iter()
                .any(|command| command.name == "status")
        );
        assert!(
            !thread
                .commands
                .iter()
                .any(|command| command.name.starts_with("flint-"))
        );
    });
    send(&thread, "first", cx);
    send(&thread, "/status all", cx);
    assert!(requests(&launcher, "_session/steering").is_empty());
    assert_eq!(queued(&thread, cx), ["/status all"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "/status all"]);
}

/// omp 19.8 adds what a keyword asks for only to a message that starts a turn. One that it gets
/// through `_session/steering` stays plain text.
#[gpui::test]
async fn a_message_with_a_keyword_sent_during_a_turn_waits_for_a_turn_of_its_own(
    cx: &mut TestAppContext,
) {
    for (harness, text, has_keyword) in [
        (Harness::Omp, "then orchestrate the tests", true),
        (Harness::Omp, "ultrathink, workflowz and jevify", true),
        (Harness::Omp, "chillax", true),
        (Harness::Omp, "what does `orchestrate` do?", false),
        (Harness::Omp, "Ultrathink", false),
        (Harness::ClaudeCode, "Ultrathink about it", true),
        (Harness::ClaudeCode, "ultracode the rest", true),
        (Harness::ClaudeCode, "think about it", false),
        (Harness::Codex, "ultrathink", false),
    ] {
        let launcher = steering_agent("injected");
        let thread = start_with(harness, None, None, &launcher, cx);
        cx.run_until_parked();
        send(&thread, "first", cx);
        send(&thread, text, cx);
        let joined = requests(&launcher, "_session/steering").len();
        if !has_keyword {
            assert_eq!(joined, 1, "{harness:?} takes {text:?} at once");
            continue;
        }
        assert_eq!(
            joined, 0,
            "{harness:?} would not notice the keyword in {text:?}"
        );
        assert_eq!(queued(&thread, cx), [text]);
        end_turn(&launcher, cx);
        assert_eq!(sent_texts(&launcher), ["first", text]);
    }
}

fn agent_that_steers_late() -> (Arc<FakeLauncher>, Arc<Mutex<Option<Value>>>) {
    let steering = Arc::new(Mutex::new(None));
    let launcher = agent({
        let steering = steering.clone();
        move |message, agent| match method(message) {
            Some("initialize") => {
                agent.respond(
                    &message["id"],
                    json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
                );
                true
            }
            Some("_session/steering") => {
                *steering.lock() = Some(message["id"].clone());
                true
            }
            _ => false,
        }
    });
    (launcher, steering)
}

fn queue_messages(thread: &Entity<AgentThread>, texts: &[&str], cx: &mut TestAppContext) {
    thread.update(cx, |thread, cx| {
        let mut queue = MessageQueue::default();
        for text in texts {
            queue.push(text.to_string().into());
        }
        thread.inherit_queue(queue, cx);
    });
}

#[gpui::test]
async fn stop_outlives_a_message_the_turn_turned_down(cx: &mut TestAppContext) {
    let (launcher, steering) = agent_that_steers_late();
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    queue_messages(&thread, &["second", "third"], cx);
    let second = queued_ids(&thread, cx)[0];
    thread.update(cx, |thread, cx| thread.send_queued_message_now(second, cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    let first = requests(&launcher, "session/prompt")[0]["id"].clone();
    launcher
        .agent()
        .respond(&first, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    let steer = steering.lock().take().expect("the message was handed over");
    launcher
        .agent()
        .respond(&steer, json!({"outcome": "promptRequired"}));
    cx.run_until_parked();
    assert_eq!(sent_texts(&launcher), ["first"], "Stop holds");
    assert_eq!(queued(&thread, cx), ["second", "third"]);
}

#[gpui::test]
async fn a_message_turned_down_late_does_not_stop_the_next_turn(cx: &mut TestAppContext) {
    let (launcher, steering) = agent_that_steers_late();
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    queue_messages(&thread, &["second", "third"], cx);
    let third = queued_ids(&thread, cx)[1];
    thread.update(cx, |thread, cx| thread.send_queued_message_now(third, cx));
    cx.run_until_parked();
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "second"]);
    let steer = steering.lock().take().expect("the message was handed over");
    launcher
        .agent()
        .respond(&steer, json!({"outcome": "promptRequired"}));
    cx.run_until_parked();
    assert!(requests(&launcher, "session/cancel").is_empty());
    assert_eq!(queued(&thread, cx), ["third"]);
    end_turn(&launcher, cx);
    assert_eq!(sent_texts(&launcher), ["first", "second", "third"]);
}

#[gpui::test]
async fn a_queue_moves_to_the_thread_that_replaces_a_closed_one(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let closed = start(&launcher, cx);
    send(&closed, "first", cx);
    send(&closed, "second", cx);
    launcher.agent().exit();
    cx.run_until_parked();
    let queue = closed.update(cx, |thread, cx| thread.take_queue(cx));
    assert!(queued(&closed, cx).is_empty());

    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| thread.inherit_queue(queue, cx));
    cx.run_until_parked();
    assert_eq!(sent_texts(&launcher), ["second"]);
}

#[gpui::test]
async fn a_tool_is_read_once_for_each_update(cx: &mut TestAppContext) {
    thread_local! {
        static READS: Cell<usize> = const { Cell::new(0) };
    }
    fn status(tool: &ToolEntry) -> ToolCallStatus {
        READS.set(READS.get() + 1);
        tool.status
    }
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    for (index, value) in ["pending", "in_progress", "completed"]
        .into_iter()
        .enumerate()
    {
        update(
            &launcher,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "a", "title": "Run",
                "status": value}),
            cx,
        );
        thread.read_with(cx, |thread, _| {
            let tool = thread.tool("a").expect("the tool is known");
            for _ in 0..100 {
                assert_eq!(*tool.reading(status), tool.status);
            }
        });
        assert_eq!(READS.get(), index + 1);
    }
}

#[gpui::test]
async fn an_edit_leaves_the_diffs_of_other_files_alone(cx: &mut TestAppContext) {
    let excerpt = |id: &str, old_text: &str, new_text: &str| {
        json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Edit", "kind": "edit",
            "status": "completed", "content": [{"type": "diff", "path": "/code/app/main.rs",
                "oldText": old_text, "newText": new_text}]})
    };
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    update(&launcher, excerpt("1", "one\n", "1\n"), cx);
    update(&launcher, excerpt("2", "two\n", "2\nnew\n"), cx);
    let main = thread.read_with(cx, |thread, _| thread.changed_diffs()[0].clone());
    assert_eq!((main.added, main.removed), (3, 2));

    update(&launcher, edit("other", "completed", "b\n"), cx);
    thread.read_with(cx, |thread, _| {
        let [kept, other] = thread.changed_diffs() else {
            panic!("two files changed: {:?}", thread.changed_diffs());
        };
        assert!(Arc::ptr_eq(&kept.file, &main.file));
        assert!(Arc::ptr_eq(&kept.lines, &main.lines));
        assert_eq!((other.added, other.removed), (1, 1));
    });

    update(&launcher, excerpt("3", "1\n", "first\n1\n"), cx);
    thread.read_with(cx, |thread, _| {
        let main = &thread.changed_diffs()[0];
        assert_eq!((main.added, main.removed), (4, 2));
        assert_eq!(main.state, DiffState::Ready);
    });
}

const REPLAYED: usize = 10_000;

/// An agent whose stored session holds [`REPLAYED`] entries, each an edit of
/// a file of its own.
fn agent_with_long_session() -> Arc<FakeLauncher> {
    agent(|message, agent: &FakeAgentHandle| {
        if method(message) == Some("session/load") {
            for index in 0..REPLAYED {
                agent.update(
                    "earlier",
                    edit(&format!("edit-{index}"), "completed", "b\nc\n"),
                );
            }
            agent.respond(&message["id"], json!({}));
            return true;
        }
        false
    })
}

#[gpui::test]
async fn a_long_session_is_replayed_in_batches(cx: &mut TestAppContext) {
    let launcher = agent_with_long_session();
    let thread = start(&launcher, cx);
    let listener = Listener::new(&thread, cx);
    let refreshes = thread.read_with(cx, |thread, _| thread.changed_file_refreshes);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();

    let batches = REPLAYED.div_ceil(EVENT_BATCH_SIZE);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.entries.len(), REPLAYED);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.changed_diffs().len(), REPLAYED);
        assert!(
            thread
                .changed_diffs()
                .iter()
                .all(|diff| (diff.added, diff.removed) == (2, 1)),
            "every diff is worked out in the end"
        );
        let refreshes = thread.changed_file_refreshes - refreshes;
        assert!(refreshes <= batches + 10, "{refreshes} refreshes");
    });
    let lengths = listener.lengths.borrow();
    assert!(
        lengths.len() >= batches,
        "the window gets its turn between batches: {} stops",
        lengths.len()
    );
    let notifications = listener.notifications.get();
    assert!(
        notifications <= 3 * batches + 20,
        "{notifications} notifications"
    );
    let events = listener.take();
    let added = events
        .iter()
        .filter(|event| matches!(event, ThreadEvent::NewEntry(_)))
        .count();
    assert_eq!(added, REPLAYED);
    let opened = events
        .iter()
        .position(|event| matches!(event, ThreadEvent::SessionChanged { .. }))
        .expect("the session was opened");
    assert!(
        !events[opened..]
            .iter()
            .any(|event| matches!(event, ThreadEvent::NewEntry(_))),
        "the session counts as open only once all of it is there"
    );
}

#[gpui::test]
async fn output_that_changes_no_file_does_not_compare_changed_files(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "edit", cx);
    update(&launcher, edit("a", "completed", "b\n"), cx);
    let refreshes = thread.read_with(cx, |thread, _| thread.changed_file_refreshes);
    for index in 0..20 {
        launcher.agent().update(
            "session-1",
            json!({
                "sessionUpdate": "tool_call_update", "toolCallId": "a",
                "_meta": {"terminal_output_delta": {"data": format!("line {index}\n")}},
            }),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.changed_file_refreshes, refreshes,
            "an update that streams output does not compare changed files"
        );
        assert!(
            thread
                .tool("a")
                .and_then(|tool| tool.output.as_deref())
                .is_some_and(|output| output.contains("line 19"))
        );
    });
}

#[gpui::test]
async fn a_long_answer_costs_little(cx: &mut TestAppContext) {
    const CHUNKS: usize = 5_000;
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "hello", cx);
    update(&launcher, edit("a", "completed", "b\n"), cx);
    say(&launcher, "start ", cx);
    let (markdown, ..) = answer(&thread, cx);
    let markdown_changes = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let markdown_changes = markdown_changes.clone();
        cx.observe(&markdown, move |_, _| {
            markdown_changes.set(markdown_changes.get() + 1)
        })
        .detach();
    });
    let listener = Listener::new(&thread, cx);
    let refreshes = thread.read_with(cx, |thread, _| thread.changed_file_refreshes);
    for _ in 0..CHUNKS {
        launcher.agent().update("session-1", chunk("word "));
    }
    cx.run_until_parked();
    cx.executor()
        .advance_clock(REVEAL_TIME + Duration::from_millis(50));
    cx.run_until_parked();

    let batches = CHUNKS.div_ceil(EVENT_BATCH_SIZE);
    let updates = listener.take();
    assert!(
        updates
            .iter()
            .all(|event| *event == ThreadEvent::EntryUpdated(2)),
        "{updates:?}"
    );
    assert!(updates.len() <= batches + 5, "{} updates", updates.len());
    assert_eq!(listener.notifications.get(), 0);
    let steps = markdown_changes.get();
    assert!(steps <= 60, "{steps} changes of the markdown");
    let refreshed = thread.read_with(cx, |thread, _| thread.changed_file_refreshes);
    assert_eq!(refreshed, refreshes, "no file changed");
}

fn wait(seconds: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

fn answer_first_prompt(launcher: &FakeLauncher, response: Value, cx: &mut TestAppContext) {
    let id = requests(launcher, "session/prompt")[0]["id"].clone();
    launcher.agent().respond(&id, response);
    cx.run_until_parked();
}

fn speeds(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> Vec<(usize, Option<MessageSpeed>)> {
    thread.read_with(cx, |thread, _| {
        thread
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, ThreadEntry::Assistant { .. }))
            .map(|(index, _)| (index, thread.message_speed(index)))
            .collect()
    })
}

fn speed(tokens: f64, seconds: u64, is_exact: bool) -> Option<MessageSpeed> {
    Some(MessageSpeed {
        tokens,
        generating: Duration::from_secs(seconds),
        is_exact,
    })
}

fn run_tool(id: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Run", "kind": "execute",
        "status": "pending", "rawInput": {"command": "ls"}})
}

fn finished_tool(id: &str) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"})
}

#[gpui::test]
async fn a_response_is_timed_without_the_tools_before_it(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(1, cx);
    update(
        &launcher,
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "t".repeat(40)}}),
        cx,
    );
    wait(1, cx);
    update(&launcher, run_tool("run-1"), cx);
    wait(30, cx);
    update(&launcher, finished_tool("run-1"), cx);
    wait(2, cx);
    say(&launcher, &"a".repeat(80), cx);
    assert_eq!(
        speeds(&thread, cx),
        [(3, None)],
        "it is still being written"
    );

    answer_first_prompt(&launcher, json!({"stopReason": "end_turn"}), cx);
    assert_eq!(speeds(&thread, cx), [(3, speed(20., 2, false))]);
}

#[gpui::test]
async fn each_message_of_a_turn_has_its_own_speed_and_the_exact_tokens_scale_them(
    cx: &mut TestAppContext,
) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(1, cx);
    say(&launcher, &"a".repeat(40), cx);
    update(&launcher, run_tool("run-1"), cx);
    assert_eq!(
        speeds(&thread, cx),
        [(1, speed(12.25, 1, false))],
        "a message in the middle of the turn has its line once its response ended"
    );
    wait(30, cx);
    update(&launcher, finished_tool("run-1"), cx);
    wait(2, cx);
    say(&launcher, &"b".repeat(80), cx);

    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 5, "outputTokens": 129, "totalTokens": 134}}),
        cx,
    );
    assert_eq!(
        speeds(&thread, cx),
        [(1, speed(49., 1, true)), (3, speed(80., 2, true))]
    );
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.generating, Some(Duration::from_secs(3)));
        assert_eq!(turn.tokens_per_second(), Some(43.));
        assert_eq!(turn.estimated_output_tokens, None);
    });
}

#[gpui::test]
async fn an_answer_beside_a_running_command_is_not_timed_with_it(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(4, cx);
    update(&launcher, run_tool("run-1"), cx);
    wait(14, cx);
    say(&launcher, &"a".repeat(40), cx);
    wait(1, cx);
    say(&launcher, &"b".repeat(40), cx);
    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
        "usage": {"inputTokens": 5, "outputTokens": 100, "totalTokens": 105}}),
        cx,
    );
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.generating, Some(Duration::from_secs(5)));
    });
}

#[gpui::test]
async fn an_answer_to_a_steering_message_is_timed_from_when_it_was_taken(cx: &mut TestAppContext) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(4, cx);
    update(&launcher, run_tool("run-1"), cx);
    wait(14, cx);
    send(&thread, "say queued", cx);
    wait(2, cx);
    say(&launcher, "queued", cx);
    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
        "usage": {"inputTokens": 5, "outputTokens": 100, "totalTokens": 105}}),
        cx,
    );
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.generating, Some(Duration::from_secs(6)));
    });
}

#[gpui::test]
async fn an_answer_after_a_steered_tool_ends_is_timed_from_when_the_steering_was_taken(
    cx: &mut TestAppContext,
) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(4, cx);
    update(&launcher, run_tool("run-1"), cx);
    wait(14, cx);
    send(&thread, "say queued", cx);
    wait(1, cx);
    update(&launcher, finished_tool("run-1"), cx);
    wait(1, cx);
    say(&launcher, "queued", cx);
    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
        "usage": {"inputTokens": 5, "outputTokens": 100, "totalTokens": 105}}),
        cx,
    );
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.generating, Some(Duration::from_secs(6)));
    });
}

#[gpui::test]
async fn a_steering_before_a_tool_does_not_stretch_the_answers_time(cx: &mut TestAppContext) {
    let launcher = steering_agent("injected");
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    wait(2, cx);
    send(&thread, "steer early", cx);
    wait(2, cx);
    update(&launcher, run_tool("run-1"), cx);
    wait(10, cx);
    say(&launcher, "queued", cx);
    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
        "usage": {"inputTokens": 5, "outputTokens": 100, "totalTokens": 105}}),
        cx,
    );
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.generating, Some(Duration::from_secs(4)));
    });
}

#[gpui::test]
async fn a_turn_that_used_no_tokens_has_no_line_of_numbers(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    answer_first_prompt(
        &launcher,
        json!({"stopReason": "end_turn", "usage": {"inputTokens": 0, "outputTokens": 0,
            "cachedReadTokens": 0, "cachedWriteTokens": 0, "totalTokens": 0}}),
        cx,
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.last_turn.is_none());
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::TurnEnd(_)))
        );
    });
}

#[gpui::test]
async fn kiro_without_token_counts_gets_estimates(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start_with(Harness::KiroCli, None, None, &launcher, cx);
    cx.run_until_parked();
    send(&thread, "go", cx);
    wait(2, cx);
    say(&launcher, &"ж".repeat(40), cx);
    update(
        &launcher,
        json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
            "kind": "turn_completion", "status": "completed",
            "promptTurnSummaries": [{"usage": 0.5, "unit": "credit", "unitPlural": "credits"}],
        }}}),
        cx,
    );
    answer_first_prompt(&launcher, json!({"stopReason": "end_turn"}), cx);

    assert_eq!(speeds(&thread, cx), [(1, speed(20., 2, false))]);
    thread.read_with(cx, |thread, _| {
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(turn.output_tokens, None);
        assert_eq!(turn.estimated_output_tokens, Some(20));
        assert_eq!(turn.tokens_per_second(), None);
        assert_eq!(turn.estimated_tokens_per_second(), Some(10.));
    });
}

#[gpui::test]
async fn the_live_rate_holds_while_a_tool_runs(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| false);
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    let live =
        |cx: &mut TestAppContext| thread.read_with(cx, |thread, _| thread.live_tokens_per_second());
    wait(2, cx);
    say(&launcher, &"a".repeat(80), cx);
    assert_eq!(live(cx), Some(10.));
    update(
        &launcher,
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "Run",
            "kind": "execute", "status": "in_progress"}),
        cx,
    );
    wait(30, cx);
    assert_eq!(live(cx), Some(10.), "a running tool generates nothing");
    update(&launcher, finished_tool("run-1"), cx);
    say(&launcher, &"b".repeat(4), cx);
    assert_eq!(live(cx), Some(10.), "too little to tell the next rate");
    wait(1, cx);
    say(&launcher, &"b".repeat(156), cx);
    assert_eq!(live(cx), Some(40.));
}

#[gpui::test]
async fn a_replayed_session_shows_no_speed(cx: &mut TestAppContext) {
    let (launcher, finish) = held_load(false);
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.resume_session(past_session("earlier"), cx)
    });
    cx.run_until_parked();
    wait(5, cx);
    finish(&launcher);
    cx.run_until_parked();

    let speeds = speeds(&thread, cx);
    assert!(!speeds.is_empty(), "the session was replayed");
    assert!(speeds.iter().all(|(_, speed)| speed.is_none()));
}

#[gpui::test]
async fn a_speed_stays_with_its_message_when_an_earlier_entry_goes(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if method(message) != Some("initialize") {
            return false;
        }
        agent.respond(
            &message["id"],
            json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
        );
        true
    });
    let thread = start(&launcher, cx);
    send(&thread, "go", cx);
    send(&thread, "also this", cx);
    wait(2, cx);
    say(&launcher, &"a".repeat(40), cx);
    update(
        &launcher,
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "Run",
            "kind": "execute", "status": "in_progress"}),
        cx,
    );
    assert_eq!(speeds(&thread, cx), [(2, speed(10., 2, false))]);

    let id = requests(&launcher, "_session/steering")[0]["id"].clone();
    launcher
        .agent()
        .respond(&id, json!({"outcome": "promptRequired"}));
    cx.run_until_parked();
    assert_eq!(speeds(&thread, cx), [(1, speed(10., 2, false))]);
    thread.read_with(cx, |thread, _| assert_eq!(thread.message_speed(2), None));
}
