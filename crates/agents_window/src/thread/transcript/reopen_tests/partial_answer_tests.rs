//! A turn that was still streaming when Flint quit: what was shown stays,
//! marked as stopped, even when the agent replays none of it, part of it,
//! or it in chunks.

use std::{path::PathBuf, sync::Arc};

use gpui::TestAppContext;
use serde_json::json;

use super::*;
use crate::acp::tests::FakeLauncher;

fn with_answer(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) {
    let markdown = cx.new(|cx| markdown::Markdown::new_answer(text.into(), None, cx));
    thread.update(cx, |thread, _| {
        thread.entries.push(ThreadEntry::Assistant {
            text: text.to_string(),
            markdown,
        });
    });
    cx.run_until_parked();
}

fn with_user(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) {
    thread.update(cx, |thread, _| {
        thread.entries.push(ThreadEntry::User {
            text: text.to_string().into(),
        });
    });
    cx.run_until_parked();
}

fn tail_of(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> TranscriptTail {
    thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept")
}

fn reopen_with(
    harness: Harness,
    tail: TranscriptTail,
    replayed: &'static [(&'static str, &'static str)],
    cx: &mut TestAppContext,
) -> Vec<String> {
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                // Chunks of one answer share a message id, as a real replay
                // sends them; each user message has its own.
                let mut answer_id: Option<String> = None;
                for (index, (kind, text)) in replayed.iter().enumerate() {
                    let message_id = if *kind == "agent_message_chunk" {
                        answer_id
                            .get_or_insert_with(|| format!("msg-{index}"))
                            .clone()
                    } else {
                        answer_id = None;
                        format!("msg-{index}")
                    };
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": kind, "messageId": message_id,
                            "content": {"type": "text", "text": text}}),
                    );
                }
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
    let session = PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let reopened = cx.new(|cx| {
        let mut reopened = AgentThread::restore(options(harness), session, launcher, None, cx);
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        shown(thread)
    })
}

#[gpui::test]
async fn a_partial_answer_stays_marked_when_the_agent_replays_none_of_it(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401\n402\n403", cx);
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[("user_message_chunk", "Count from 401")],
            cx
        ),
        [
            "user: Count from 401",
            "agent: 401\n402\n403",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_partial_answer_replayed_in_chunks_is_shown_once(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401\n402\n403", cx);
    let tail = tail_of(&thread, cx);
    // The replay arrives as separate chunks that append into one answer.
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "Count from 401"),
                ("agent_message_chunk", "401\n"),
                ("agent_message_chunk", "402\n"),
                ("agent_message_chunk", "403"),
            ],
            cx,
        ),
        [
            "user: Count from 401",
            "agent: 401\n402\n403",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_partial_answer_longer_than_the_replayed_chunk_is_kept(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401\n402\n403\n404", cx);
    let tail = tail_of(&thread, cx);
    // The agent kept only the first chunk; what the user saw beyond it stays.
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "Count from 401"),
                ("agent_message_chunk", "401\n402"),
            ],
            cx,
        ),
        [
            "user: Count from 401",
            "agent: 401\n402\n403\n404",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn every_answer_of_a_stopped_turn_is_kept(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "Here goes.", cx);
    with_answer(&thread, "401\n402", cx);
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[("user_message_chunk", "Count from 401")],
            cx
        ),
        [
            "user: Count from 401",
            "agent: Here goes.",
            "agent: 401\n402",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_partial_answer_before_a_steered_message_is_kept(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401\n402", cx);
    // The user steers a message into the running turn, then Flint quits.
    with_user(&thread, "and in French", cx);
    thread.update(cx, |thread, _| {
        let joining = thread.note_joining_message();
        thread.note_sent_message("and in French");
        // The agent took the message, so it is no longer pending.
        thread.take_joining_message(joining);
    });
    cx.run_until_parked();
    let tail = tail_of(&thread, cx);
    let kept: Vec<String> = tail.messages().map(ToOwned::to_owned).collect();
    assert_eq!(
        kept,
        ["Count from 401", "401\n402", "and in French"],
        "the kept end is the whole running turn, steered message included"
    );
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "Count from 401"),
                ("user_message_chunk", "and in French"),
            ],
            cx,
        ),
        [
            "user: Count from 401",
            "agent: 401\n402",
            "user: and in French",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_stopped_turn_before_a_later_turn_keeps_its_answer(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "401\n402", cx);
    thread.update(cx, |thread, _| thread.push_notice("Stopped.", false));
    cx.run_until_parked();
    with_user(&thread, "second", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.note_sent_message("second");
        if let Some(entry) = thread.sent_messages.last().and_then(|sent| sent.entry) {
            thread.turn_prompt_entries.push(entry);
        }
    });
    cx.run_until_parked();
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "first"),
                ("user_message_chunk", "second"),
            ],
            cx,
        ),
        [
            "user: first",
            "agent: 401\n402",
            "notice: Stopped.",
            "user: second",
        ]
    );
}

#[gpui::test]
async fn a_long_partial_answer_survives_a_truncated_tail(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    let long = (401..=1400)
        .map(|number| number.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    with_answer(&thread, &long, cx);
    let tail = tail_of(&thread, cx);
    let kept: Vec<String> = tail.messages().map(ToOwned::to_owned).collect();
    assert_eq!(kept.first().map(String::as_str), Some("Count from 401"));
    assert_eq!(kept.last().map(String::as_str), Some(long.as_str()));
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[("user_message_chunk", "Count from 401")],
            cx,
        ),
        [
            "user: Count from 401",
            format!("agent: {long}").as_str(),
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_tail_saved_mid_turn_says_the_turn_was_stopped(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401", cx);
    let tail = tail_of(&thread, cx);
    let shown_tail: Vec<String> = cx.update(|cx| {
        tail.clone()
            .into_entries(None, cx)
            .into_iter()
            .map(|entry| match entry {
                ThreadEntry::Notice { text, .. } => format!("notice: {text}"),
                ThreadEntry::Assistant { text, .. } => format!("agent: {text}"),
                ThreadEntry::User { text } => format!("user: {text}"),
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(
        shown_tail,
        ["user: Count from 401", "agent: 401", "notice: Stopped."]
    );
}

#[gpui::test]
async fn a_post_steer_answer_replayed_after_the_join_is_shown_once(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "Count from 401", cx);
    with_answer(&thread, "401\n402", cx);
    with_user(&thread, "and in French", cx);
    thread.update(cx, |thread, _| {
        let joining = thread.note_joining_message();
        thread.note_sent_message("and in French");
        thread.take_joining_message(joining);
    });
    cx.run_until_parked();
    with_answer(&thread, "quatre cent un", cx);
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "Count from 401"),
                ("user_message_chunk", "and in French"),
                ("agent_message_chunk", "quatre cent un"),
            ],
            cx,
        ),
        [
            "user: Count from 401",
            "agent: 401\n402",
            "user: and in French",
            "agent: quatre cent un",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_stopped_turn_after_a_failed_one_keeps_its_own_answer(cx: &mut TestAppContext) {
    // First turn fails (no TurnEnd), second runs and Flint quits during it.
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "first answer", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    with_user(&thread, "second", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("second");
        if let Some(entry) = thread.sent_messages.last().and_then(|sent| sent.entry) {
            thread.turn_prompt_entries.push(entry);
        }
        // Back to a running turn for "second", as run_turn left it.
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "second".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "second answer", cx);
    let tail = tail_of(&thread, cx);
    let kept: Vec<String> = tail.messages().map(ToOwned::to_owned).collect();
    assert_eq!(
        kept,
        ["first", "first answer", "second", "second answer"],
        "the kept end holds both answers under their own prompts"
    );
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "first"),
                ("agent_message_chunk", "first answer"),
                ("user_message_chunk", "second"),
            ],
            cx,
        ),
        [
            "user: first",
            "agent: first answer",
            "user: second",
            "agent: second answer",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_first_stopped_turn_does_not_hide_the_running_ones_stop(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "401", cx);
    thread.update(cx, |thread, _| {
        thread.push_notice("Stopped.", false);
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    with_user(&thread, "second", cx);
    thread.update(cx, |thread, _| {
        thread.note_sent_message("second");
        if let Some(entry) = thread.sent_messages.last().and_then(|sent| sent.entry) {
            thread.turn_prompt_entries.push(entry);
        }
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "second".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "402", cx);
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "first"),
                ("user_message_chunk", "second"),
            ],
            cx,
        ),
        [
            "user: first",
            "agent: 401",
            "notice: Stopped.",
            "user: second",
            "agent: 402",
            "notice: Stopped.",
        ]
    );
}

#[gpui::test]
async fn a_steer_with_the_prompts_own_words_still_keeps_the_partial(cx: &mut TestAppContext) {
    let thread = start(Harness::KiroCli, "continue", cx);
    with_answer(&thread, "401", cx);
    with_user(&thread, "continue", cx);
    thread.update(cx, |thread, _| {
        let joining = thread.note_joining_message();
        thread.note_sent_message("continue");
        thread.take_joining_message(joining);
    });
    cx.run_until_parked();
    let tail = tail_of(&thread, cx);
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            tail,
            &[
                ("user_message_chunk", "continue"),
                ("user_message_chunk", "continue"),
            ],
            cx,
        ),
        [
            "user: continue",
            "agent: 401",
            "user: continue",
            "notice: Stopped.",
        ]
    );
}
