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
        AgentThread, StartOptions, ThreadEntry, TurnStats, elicitation::ElicitationResponse,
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
        // The agent ends the turn it asked in, as a real one does.
        thread.finish_turn(
            Ok(agent_client_protocol_schema::v1::PromptResponse::new(
                agent_client_protocol_schema::v1::StopReason::EndTurn,
            )),
            cx,
        );
    });
    cx.run_until_parked();
    let expected = [
        "user: ask me",
        "notice: Question: Which colour?\nAnswer: Blue",
    ];
    thread.read_with(cx, |thread, _| assert_eq!(said(thread), expected));

    assert_eq!(reopen(Harness::Codex, &thread, &["ask me"], cx), expected);
}

/// What the user sees after the agent has replayed a session: each turn's words, its status
/// messages, its tool calls and the line with time, tokens and cost under its answer.
fn shown(thread: &AgentThread) -> Vec<String> {
    thread
        .shown_entries()
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(format!("user: {text}")),
            ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
            ThreadEntry::Notice { text, .. } => Some(format!("notice: {text}")),
            ThreadEntry::Tool(tool) => Some(format!("tool: {}", tool.id)),
            ThreadEntry::TurnEnd(stats) => Some(format!(
                "turn: {}s {} tok ${:?}",
                stats.duration.as_secs(),
                stats.total_tokens.unwrap_or_default(),
                stats.cost.unwrap_or_default(),
            )),
            ThreadEntry::Thought { .. } | ThreadEntry::Subagent(_) => None,
        })
        .collect()
}

#[gpui::test]
async fn a_reopened_turn_keeps_its_status_message_before_its_tool_call_and_its_numbers(
    cx: &mut TestAppContext,
) {
    let thread = start(Harness::ClaudeCode, "исправь сборку 🚀", cx);
    let answers = cx.new(|cx| markdown::Markdown::new_answer("It builds again.".into(), None, cx));
    let second_answer =
        cx.new(|cx| markdown::Markdown::new_answer("Still broken.".into(), None, cx));
    thread.update(cx, |thread, _| {
        let answers = (answers, second_answer);
        let mut edit = crate::thread::ToolEntry {
            id: "edit".into(),
            title: "Edit".into(),
            kind: agent_client_protocol_schema::v1::ToolKind::Edit,
            status: agent_client_protocol_schema::v1::ToolCallStatus::Completed,
            paths: vec![PathBuf::from("/code/app/src/one.txt")],
            diffs: Vec::new(),
            output: None,
            raw_output: None,
            raw_input: None,
            tool_name: None,
            failure: None,
            background: false,
            line: None,
            images: Vec::new(),
            files: Vec::new(),
            readings: Default::default(),
        };
        edit.paths = vec![PathBuf::from("/code/app/src/one.txt")];
        thread.entries.push(ThreadEntry::Notice {
            text: "Remote Control connected".into(),
            kind: crate::thread::NoticeKind::Info,
        });
        thread.entries.push(ThreadEntry::Tool(edit));
        thread.entries.push(ThreadEntry::Assistant {
            text: "It builds again.".into(),
            markdown: answers.0,
        });
        thread.entries.push(ThreadEntry::TurnEnd(TurnStats {
            duration: std::time::Duration::from_secs(12),
            total_tokens: Some(1200),
            cost: Some(0.42),
            ..TurnStats::default()
        }));
        // A second turn that starts with the same words, without numbers of its own: the
        // line of the first turn must stay in the first turn, once.
        thread.entries.push(ThreadEntry::User {
            text: "исправь сборку 🚀".into(),
        });
        thread.entries.push(ThreadEntry::Assistant {
            text: "Still broken.".into(),
            markdown: answers.1,
        });
        // The turn the setup faked is over, as a real one's end would leave it.
        thread.turn = None;
    });
    cx.run_until_parked();
    let expected = thread.read_with(cx, |thread, _| shown(thread));
    assert_eq!(
        expected,
        [
            "user: исправь сборку 🚀",
            "notice: Remote Control connected",
            "tool: edit",
            "agent: It builds again.",
            "turn: 12s 1200 tok $0.42",
            "user: исправь сборку 🚀",
            "agent: Still broken.",
        ]
    );

    // The agent replays the turn without its status message and without its numbers,
    // with the tool call before the answer a status message would have preceded.
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "исправь сборку 🚀"}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
                        "kind": "edit", "status": "completed",
                        "locations": [{"path": "/code/app/src/one.txt"}]}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "It builds again."}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "исправь сборку 🚀"}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Still broken."}}),
                );
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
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
            AgentThread::restore(options(Harness::ClaudeCode), session, launcher, None, cx);
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        assert_eq!(shown(thread), expected);
    });
}

#[gpui::test]
async fn a_turn_older_than_the_kept_tail_has_no_numbers_line(cx: &mut TestAppContext) {
    // Only the end of a conversation is kept. A turn whose numbers sit in that kept end
    // without its own prompt — it began before the kept window — must not lend its line
    // to the next turn, whose prompt is the first one kept.
    let thread = start(Harness::ClaudeCode, "исправь сборку 🚀", cx);
    let first_answer =
        cx.new(|cx| markdown::Markdown::new_answer("It builds again.".into(), None, cx));
    let second_answer =
        cx.new(|cx| markdown::Markdown::new_answer("Still broken.".into(), None, cx));
    thread.update(cx, |thread, _| {
        let answers = (first_answer, second_answer);
        // The kept window opens mid-turn: its numbers, then the next turn whole. The
        // prompt `start` sent is the older turn's own, which the window has left behind:
        // drop it, so the kept tail really does begin inside that older turn.
        let prompts = thread
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| matches!(entry, ThreadEntry::User { .. }).then_some(index))
            .collect::<Vec<_>>();
        for index in prompts.into_iter().rev() {
            thread.entries.remove(index);
        }
        thread.entries.push(ThreadEntry::Assistant {
            text: "It builds again.".into(),
            markdown: answers.0,
        });
        thread.entries.push(ThreadEntry::TurnEnd(TurnStats {
            duration: std::time::Duration::from_secs(9),
            total_tokens: Some(900),
            cost: Some(0.11),
            ..TurnStats::default()
        }));
        thread.entries.push(ThreadEntry::User {
            text: "исправь сборку 🚀".into(),
        });
        thread.entries.push(ThreadEntry::Assistant {
            text: "Still broken.".into(),
            markdown: answers.1,
        });
        thread.turn = None;
    });
    cx.run_until_parked();
    let expected = thread.read_with(cx, |thread, _| shown(thread));
    assert_eq!(
        expected,
        [
            "agent: It builds again.",
            "turn: 9s 900 tok $0.11",
            "user: исправь сборку 🚀",
            "agent: Still broken.",
        ]
    );

    // The replay tells both turns whole. The older turn's numbers stay with it; nothing
    // is added to the turn that starts the kept window.
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/load") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "исправь сборку 🚀"}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "It builds again."}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "исправь сборку 🚀"}}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Still broken."}}),
                );
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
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
            AgentThread::restore(options(Harness::ClaudeCode), session, launcher, None, cx);
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        // The older turn has no line after reopening: it began before the kept window,
        // so its numbers were never kept, and the younger turn gains none either.
        assert_eq!(
            shown(thread),
            [
                "user: исправь сборку 🚀",
                "agent: It builds again.",
                "user: исправь сборку 🚀",
                "agent: Still broken.",
            ]
        );
    });
}

mod partial_answer_tests;
mod refused_replay;
mod remote_control_notice_tests;
