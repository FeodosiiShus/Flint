//! What a session opened again from History still says, although its agent replays none of it.

use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext as _, Entity, TestAppContext};
use serde_json::{Value, json};

use crate::{
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    harness::Harness,
    thread::{
        AgentThread, StartOptions, ThreadEntry, elicitation::ElicitationResponse,
        sessions::PastSession, transcript_tail::TranscriptTail,
    },
};

fn options(harness: Harness) -> StartOptions {
    StartOptions {
        harness,
        command: AgentCommand {
            program: PathBuf::from("agent"),
            arguments: Vec::new(),
            environment: Vec::new(),
        },
        directory: PathBuf::from("/code/app"),
        model: None,
        effort: None,
        mode: None,
        client_version: "0.0.0".into(),
    }
}

/// An agent that asks a question when asked to, and otherwise works until it is stopped. It
/// replays only what the user wrote.
fn agent(replayed: &'static [&'static str]) -> Arc<FakeLauncher> {
    let prompt = parking_lot::Mutex::new(None::<Value>);
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/load") => {
                for text in replayed {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "user_message_chunk", "messageId": text,
                            "content": {"type": "text", "text": text}}),
                    );
                }
                agent.respond(id, json!({}));
            }
            Some("session/prompt") => {
                *prompt.lock() = Some(id.clone());
                if message["params"]["prompt"][0]["text"] == "ask me" {
                    agent.ask(
                        "form-1",
                        "elicitation/create",
                        json!({"mode": "form", "sessionId": "session-1",
                            "message": "Which colour?",
                            "requestedSchema": {"type": "object", "properties": {"colour": {
                                "type": "string", "oneOf": [
                                    {"const": "r", "title": "Red"},
                                    {"const": "b", "title": "Blue"},
                                ]}}, "required": ["colour"]}}),
                    );
                }
            }
            Some("session/cancel") => {
                if let Some(id) = prompt.lock().take() {
                    agent.respond(&id, json!({"stopReason": "cancelled"}));
                }
            }
            _ => {}
        }
    }))
}

fn start(harness: Harness, prompt: &str, cx: &mut TestAppContext) -> Entity<AgentThread> {
    let launcher = agent(&[]);
    let thread = cx.new(|cx| {
        AgentThread::start(
            options(harness),
            Some(prompt.to_string()),
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

fn reopen(
    harness: Harness,
    thread: &Entity<AgentThread>,
    replayed: &'static [&'static str],
    cx: &mut TestAppContext,
) -> Vec<String> {
    let tail: TranscriptTail = thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept");
    let session = PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let reopened = cx.new(|cx| {
        let mut reopened =
            AgentThread::restore(options(harness), session, agent(replayed), None, cx);
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        said(thread)
    })
}

fn said(thread: &AgentThread) -> Vec<String> {
    thread
        .shown_entries()
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(format!("user: {text}")),
            ThreadEntry::Notice { text, .. } => Some(format!("notice: {text}")),
            ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        })
        .collect()
}

fn a_stopped_turn_stays_stopped(harness: Harness, cx: &mut TestAppContext) {
    let thread = start(harness, "count", cx);
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    let expected = ["user: count", "notice: Stopped."];
    thread.read_with(cx, |thread, _| assert_eq!(said(thread), expected));

    assert_eq!(reopen(harness, &thread, &["count"], cx), expected);
}

#[gpui::test]
async fn a_reopened_codex_turn_still_says_it_was_stopped(cx: &mut TestAppContext) {
    a_stopped_turn_stays_stopped(Harness::Codex, cx);
}

#[gpui::test]
async fn a_reopened_omp_turn_still_says_it_was_stopped(cx: &mut TestAppContext) {
    a_stopped_turn_stays_stopped(Harness::Omp, cx);
}

#[gpui::test]
async fn an_answered_codex_question_stays_in_the_transcript(cx: &mut TestAppContext) {
    let thread = start(Harness::Codex, "ask me", cx);
    thread.update(cx, |thread, cx| {
        let request = thread.elicitations[0].request_id.clone();
        let content = [("colour".to_string(), json!("b"))].into_iter().collect();
        thread.answer_elicitation(&request, ElicitationResponse::Accept(content), cx);
    });
    cx.run_until_parked();
    let expected = [
        "user: ask me",
        "notice: Question: Which colour?\nAnswer: Blue",
    ];
    thread.read_with(cx, |thread, _| assert_eq!(said(thread), expected));

    assert_eq!(reopen(Harness::Codex, &thread, &["ask me"], cx), expected);
}
mod remote_control_notice_tests;
