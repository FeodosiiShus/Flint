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

fn replay_user(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) {
    let chunk = agent_client_protocol_schema::v1::ContentChunk::new(
        agent_client_protocol_schema::v1::ContentBlock::Text(
            agent_client_protocol_schema::v1::TextContent::new(text.to_string()),
        ),
    );
    thread.update(cx, |thread, _| thread.apply_user_message(chunk));
    cx.run_until_parked();
}

fn tail_of(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> TranscriptTail {
    thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept")
}

/// A reopen whose stored seam is cleared, replaying a failed turn's work,
/// then a turn-end, a genuine prompt and a message steered into it. Returns
/// what the user sees and the conversation kept again afterwards, so a
/// second reopen can show whether the seam saved from the replay itself —
/// the genuine prompt recorded, the steered message not — kept the stopped
/// answer under its own prompt.
fn reopen_cleared_with_work(
    tail: TranscriptTail,
    cx: &mut TestAppContext,
) -> (Vec<String>, TranscriptTail) {
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                for (kind, text) in [
                    ("user_message_chunk", "first"),
                    ("agent_message_chunk", "first answer"),
                    ("session_info_update", "turn_completion"),
                    ("user_message_chunk", "second"),
                    ("agent_message_chunk", "second answer"),
                    ("user_message_chunk", "steered"),
                    ("user_message_chunk", "third"),
                    ("agent_message_chunk", "third answer"),
                ] {
                    let update = if kind == "session_info_update" {
                        json!({"sessionUpdate": kind, "_meta": {"kiro": {"kind": text}}})
                    } else if kind == "user_message_chunk" && text == "steered" {
                        json!({"sessionUpdate": kind, "messageId": text,
                            "_meta": {"kiro": {"messageId": "steer-1", "source": "steer"}},
                            "content": {"type": "text", "text": text}})
                    } else {
                        json!({"sessionUpdate": kind, "messageId": text,
                            "content": {"type": "text", "text": text}})
                    };
                    agent.update("session-1", update);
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
        let mut reopened =
            AgentThread::restore(options(Harness::KiroCli), session, launcher, None, cx);
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        let saved = thread.tail_to_store().expect("kept again");
        (shown(thread), saved)
    })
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
                    let update = if *kind == "session_info_update" {
                        json!({"sessionUpdate": kind, "_meta": {"kiro": {"kind": text}}})
                    } else if *kind == "user_message_chunk" && *text == "steered" {
                        json!({"sessionUpdate": kind, "messageId": text,
                            "_meta": {"kiro": {"messageId": "steer-1", "source": "steer"}},
                            "content": {"type": "text", "text": text}})
                    } else {
                        let message_id = if *kind == "agent_message_chunk" {
                            answer_id
                                .get_or_insert_with(|| format!("msg-{index}"))
                                .clone()
                        } else {
                            answer_id = None;
                            format!("msg-{index}")
                        };
                        json!({"sessionUpdate": kind, "messageId": message_id,
                            "content": {"type": "text", "text": text}})
                    };
                    agent.update("session-1", update);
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
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.note_sent_message("second");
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
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("second");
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
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _| {
        thread.note_sent_message("second");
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

#[gpui::test]
async fn a_stopped_answer_stays_under_its_prompt_after_reopening_twice(cx: &mut TestAppContext) {
    // First turn fails with no TurnEnd, second stops mid-answer. The kept
    // end must still place the stopped answer under "second" when the
    // session is opened again, without any hand-recorded seam.
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "first answer", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("second");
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

    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                for (kind, text) in [
                    ("user_message_chunk", "first"),
                    ("agent_message_chunk", "first answer"),
                    ("user_message_chunk", "second"),
                ] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": kind, "messageId": text,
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
        let mut reopened =
            AgentThread::restore(options(Harness::KiroCli), session, launcher, None, cx);
        reopened.show_until_loaded(tail.clone(), cx);
        reopened
    });
    cx.run_until_parked();
    let first = reopened.read_with(cx, |thread, _| shown(thread));
    assert_eq!(
        first,
        [
            "user: first",
            "agent: first answer",
            "user: second",
            "agent: second answer",
            "notice: Stopped.",
        ]
    );

    // Keeping the shown conversation again, before any new turn, must not
    // move the stopped answer under the earlier prompt.
    let again = reopened
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the shown conversation is kept again");
    let session2 = PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let launcher2 = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                for (kind, text) in [
                    ("user_message_chunk", "first"),
                    ("agent_message_chunk", "first answer"),
                    ("user_message_chunk", "second"),
                ] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": kind, "messageId": text,
                            "content": {"type": "text", "text": text}}),
                    );
                }
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
    let reopened2 = cx.new(|cx| {
        let mut reopened =
            AgentThread::restore(options(Harness::KiroCli), session2, launcher2, None, cx);
        reopened.show_until_loaded(again, cx);
        reopened
    });
    cx.run_until_parked();
    reopened2.read_with(cx, |thread, _| {
        assert_eq!(shown(thread), first);
    });
}

#[gpui::test]
async fn a_tail_whose_turn_start_no_longer_points_at_a_user_is_dropped_not_fatal(
    cx: &mut TestAppContext,
) {
    // A stored tail that still decodes but whose recorded start no longer
    // points at a User must lose that mark, not panic the app. The turn is
    // then found by the scan the marks code falls back to, so the answer
    // survives under its prompt.
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "first answer", cx);
    let good = tail_of(&thread, cx);
    let encoded = good.encode().expect("it can be stored");
    let mut decoded = TranscriptTail::decode(&encoded).expect("it can be read");
    // Point the seam at a non-User entry, as a truncated or hand-edited
    // stored row could.
    cx.update(|_| {
        decoded = {
            let json = zstd::decode_all(encoded.as_slice()).expect("it expands");
            let mut value: serde_json::Value = serde_json::from_slice(&json).expect("it reads");
            if let Some(prompts) = value.get_mut("turn_prompts").and_then(|v| v.as_array_mut()) {
                for prompt in prompts.iter_mut() {
                    *prompt = serde_json::json!(1);
                }
            }
            let json = serde_json::to_vec(&value).expect("it writes");
            let encoded = zstd::encode_all(json.as_slice(), 3).expect("it compresses");
            TranscriptTail::decode(&encoded).expect("it can be read")
        };
    });
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            decoded,
            &[("user_message_chunk", "first")],
            cx
        ),
        ["user: first", "agent: first answer", "notice: Stopped.",]
    );
}

#[gpui::test]
async fn a_later_stopped_turn_stays_under_its_prompt_when_an_earlier_stopped_turn_is_restored(
    cx: &mut TestAppContext,
) {
    // "first" fails with no TurnEnd and the agent replays none of its
    // answer. "second" stops mid-answer; "third" then runs and Flint
    // quits during it. On reopen the kept "second" answer and its notice
    // are inserted before "third", shifting where "third" stands — only
    // the rebuilt seam keeps "third" a turn start for the next save.
    let thread = start(Harness::KiroCli, "first", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("second");
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "second".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "second answer", cx);
    thread.update(cx, |thread, _| thread.push_notice("Stopped.", false));
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    replay_user(&thread, "third", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("third");
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "third".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "third answer", cx);
    let tail = tail_of(&thread, cx);

    // The agent replays no answer for "first" or "second": both kept
    // answers come only from the tail, inserted before "third".
    let first = reopen_with(
        Harness::KiroCli,
        tail.clone(),
        &[
            ("user_message_chunk", "first"),
            ("user_message_chunk", "second"),
            ("user_message_chunk", "third"),
        ],
        cx,
    );
    assert_eq!(
        first,
        [
            "user: first",
            "user: second",
            "agent: second answer",
            "notice: Stopped.",
            "user: third",
            "agent: third answer",
            "notice: Stopped.",
        ]
    );

    // Reopen once more, from a tail kept off that reopen's shown
    // conversation: "third" must still be a recorded turn start at its
    // shifted place, so its stopped answer stays under it.
    let session = PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                for (kind, text) in [
                    ("user_message_chunk", "first"),
                    ("user_message_chunk", "second"),
                    ("user_message_chunk", "third"),
                ] {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": kind, "messageId": text,
                            "content": {"type": "text", "text": text}}),
                    );
                }
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
    let reopened = cx.new(|cx| {
        let mut reopened = AgentThread::restore(
            options(Harness::KiroCli),
            session.clone(),
            launcher,
            None,
            cx,
        );
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    let again = reopened
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("kept again");
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            again,
            &[
                ("user_message_chunk", "first"),
                ("user_message_chunk", "second"),
                ("user_message_chunk", "third"),
            ],
            cx,
        ),
        first
    );
}

#[gpui::test]
async fn a_cleared_stored_seam_keeps_the_replay_recorded_starts(cx: &mut TestAppContext) {
    // A tail saved before seams were recorded, or cleared on restore:
    // "first" fails with no TurnEnd, "second" stops mid-answer and a
    // message steered into it. The replay shows the failed turn's work,
    // ends it, then the genuine prompt and the steered message. The
    // saved seam must record "second" and not "steered", so the stopped
    // answer stays under its own prompt on the next reopen.
    let thread = start(Harness::KiroCli, "first", cx);
    with_answer(&thread, "first answer", cx);
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    replay_user(&thread, "second", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("second");
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "second".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "second answer", cx);
    with_user(&thread, "steered", cx);
    thread.update(cx, |thread, _| {
        let joining = thread.note_joining_message();
        thread.note_sent_message("steered");
        thread.take_joining_message(joining);
    });
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.turn = None;
        thread.sent_messages.clear();
    });
    cx.run_until_parked();
    // A later turn, which Flint quits during: its prompt stands after the
    // stopped turn's kept answer, so a seam saved off the reopen must
    // remap it past the inserted answer and notice.
    replay_user(&thread, "third", cx);
    thread.update(cx, |thread, _cx| {
        thread.note_sent_message("third");
        let mut turn =
            crate::thread::activity::RunningTurn::new(None, crate::thread::MidTurnMessages::Join);
        turn.message = Some(crate::thread::message_queue::UserMessage::from(
            "third".to_string(),
        ));
        thread.turn = Some(turn);
    });
    cx.run_until_parked();
    with_answer(&thread, "third answer", cx);
    let mut tail = tail_of(&thread, cx);
    // Clear the stored seam, as a tail saved before seams were recorded
    // or cleared on restore would arrive.
    {
        let encoded = tail.encode().expect("it can be stored");
        let json = zstd::decode_all(encoded.as_slice()).expect("it expands");
        let mut value: serde_json::Value = serde_json::from_slice(&json).expect("it reads");
        if let Some(prompts) = value.get_mut("turn_prompts").and_then(|v| v.as_array_mut()) {
            prompts.clear();
        }
        if let Some(object) = value.as_object_mut() {
            object.insert("stopped_at".into(), serde_json::Value::Null);
        }
        let json = serde_json::to_vec(&value).expect("it writes");
        let encoded = zstd::encode_all(json.as_slice(), 3).expect("it compresses");
        tail = TranscriptTail::decode(&encoded).expect("it can be read");
    }
    let (first, again) = reopen_cleared_with_work(tail, cx);
    assert_eq!(
        first,
        [
            "user: first",
            "agent: first answer",
            "user: second",
            "agent: second answer",
            "user: steered",
            "user: third",
            "agent: third answer",
            "notice: Stopped.",
        ]
    );
    // Opening that kept conversation again, replaying everything but the
    // last turn's answer, must show the same conversation: the seam saved
    // off the first reopen kept "third answer" under "third", at its
    // shifted place past the replayed steered message.
    assert_eq!(
        reopen_with(
            Harness::KiroCli,
            again,
            &[
                ("user_message_chunk", "first"),
                ("agent_message_chunk", "first answer"),
                ("session_info_update", "turn_completion"),
                ("user_message_chunk", "second"),
                ("agent_message_chunk", "second answer"),
                ("user_message_chunk", "steered"),
                ("user_message_chunk", "third"),
            ],
            cx,
        ),
        first
    );
}
