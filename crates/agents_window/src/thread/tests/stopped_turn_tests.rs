use super::*;
use serde_json::json;

/// An agent that can load a stored session and replays only the user
/// prompt: the answer and its end are the agent's to leave out, so what
/// the kept end knows has to carry the turn's end into the replay.
fn replaying_agent(replayed: &'static str, extra: Option<&'static str>) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/load") => {
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "user_message_chunk", "messageId": "prompt-1",
                        "content": {"type": "text", "text": replayed}}),
                );
                if let Some(extra) = extra {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "user_message_chunk", "messageId": "extra-1",
                            "content": {"type": "text", "text": extra}}),
                    );
                }
                agent.respond(id, json!({}));
            }
            Some("session/prompt") => {}
            Some("session/cancel") => {}
            _ => {}
        }
    }))
}

#[gpui::test]
async fn a_stopped_turn_without_usage_is_recorded_as_ended(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("stop me 🎉".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    let prompt = requests(&launcher, "session/prompt");
    assert_eq!(prompt.len(), 1);
    launcher
        .agent()
        .respond(&prompt[0]["id"], json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(50));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            thread.unanswered_messages().is_empty(),
            "a stopped no-answer turn is ended, not unanswered: {:?}",
            thread
                .unanswered_messages()
                .iter()
                .map(|m| m.text.to_string())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            thread.entries.last_answered_end(),
            Some(thread.entries.len().saturating_sub(1)),
            "the answered end is the turn's last entry"
        );
    });
    // Reopening the stored session must not resend the stopped prompt:
    // store the tail, restore a thread that shows it, replay only the
    // prompt, and assert nothing is queued or unanswered afterwards.
    let tail = thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept");
    let session = sessions::PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let reopened_launcher = replaying_agent("stop me 🎉", None);
    let reopened = cx.new(|cx| {
        let mut reopened = AgentThread::restore(
            StartOptions {
                harness: Harness::KiroCli,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            session,
            reopened_launcher.clone(),
            None,
            cx,
        );
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(
            thread.stored_tail().is_none(),
            "the replay has arrived: {:?}",
            thread.shown_entries().len()
        );
        let shown: Vec<String> = thread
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
            .collect();
        assert_eq!(
            shown,
            ["user: stop me 🎉", "notice: Stopped."],
            "the replayed transcript carries the stopped end"
        );
        assert_eq!(
            thread.entries.last_answered_end(),
            Some(thread.entries.len().saturating_sub(1)),
            "the replay's own Stopped. notice is recorded as the turn's end"
        );
        assert!(
            thread.unanswered_messages().is_empty(),
            "a reopened stopped prompt is not unanswered: {:?}",
            thread
                .unanswered_messages()
                .iter()
                .map(|m| m.text.to_string())
                .collect::<Vec<_>>()
        );
    });
    assert_eq!(
        requests(&reopened_launcher, "session/load").len(),
        1,
        "the stored session really loaded"
    );
    assert_eq!(
        requests(&reopened_launcher, "session/prompt").len(),
        0,
        "reopening does not resend a stopped turn's prompt"
    );
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
}

#[gpui::test]
async fn a_claude_code_turn_whose_replay_says_stopped_is_not_resent_on_reopen(
    cx: &mut TestAppContext,
) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("stop me 🎉".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    let prompt = requests(&launcher, "session/prompt");
    assert_eq!(prompt.len(), 1);
    launcher
        .agent()
        .respond(&prompt[0]["id"], json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    let tail = thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept");
    let stored: Vec<String> = tail.messages().map(ToString::to_string).collect();
    assert!(
        thread.read_with(cx, |thread, _| {
            thread.shown_entries().iter().any(
                |entry| matches!(entry, ThreadEntry::Notice { text, .. } if text == "Stopped."),
            )
        }),
        "the stored end says Stopped. (prompts kept: {stored:?})"
    );
    let session = sessions::PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let reopened_launcher = replaying_agent("stop me 🎉", Some("[Request interrupted by user]"));
    let reopened = cx.new(|cx| {
        let mut reopened = AgentThread::restore(
            StartOptions {
                harness: Harness::ClaudeCode,
                command: AgentCommand {
                    program: PathBuf::from("claude"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            session,
            reopened_launcher.clone(),
            None,
            cx,
        );
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(
            thread.stored_tail().is_none(),
            "the replay has arrived: {:?}",
            thread.shown_entries().len()
        );
        let shown: Vec<String> = thread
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
            .collect();
        assert_eq!(
            shown,
            ["user: stop me 🎉", "notice: Stopped."],
            "the replay's own Stopped. is the one shown"
        );
        assert!(
            thread.unanswered_messages().is_empty(),
            "a reopened stopped prompt is not unanswered: {:?}",
            thread
                .unanswered_messages()
                .iter()
                .map(|m| m.text.to_string())
                .collect::<Vec<_>>()
        );
    });
    assert_eq!(
        requests(&reopened_launcher, "session/load").len(),
        1,
        "the stored session really loaded"
    );
    assert_eq!(
        requests(&reopened_launcher, "session/prompt").len(),
        0,
        "reopening does not resend a stopped turn's prompt"
    );
}

/// A refusal ends a turn the way a stop does: a stored refusal notice whose
/// replay carries only the prompt must still leave the prompt answered.
#[gpui::test]
async fn a_reopened_refused_turn_is_not_resent(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("refuse me 🎉".into(), cx));
    cx.run_until_parked();
    let prompt = requests(&launcher, "session/prompt");
    assert_eq!(prompt.len(), 1);
    launcher
        .agent()
        .respond(&prompt[0]["id"], json!({"stopReason": "refusal"}));
    cx.run_until_parked();
    let tail = thread
        .read_with(cx, |thread, _| thread.tail_to_store())
        .expect("the conversation is kept");
    let session = sessions::PastSession {
        id: "session-1".into(),
        cwd: PathBuf::from("/code/app"),
        title: None,
        updated_at: None,
    };
    let reopened_launcher = replaying_agent("refuse me 🎉", None);
    let reopened = cx.new(|cx| {
        let mut reopened = AgentThread::restore(
            StartOptions {
                harness: Harness::KiroCli,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            session,
            reopened_launcher.clone(),
            None,
            cx,
        );
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
        assert!(thread.stored_tail().is_none(), "the replay has arrived");
        assert_eq!(
            thread.entries.last_answered_end(),
            Some(thread.entries.len().saturating_sub(1)),
            "the refused turn's end is recorded"
        );
        assert!(
            thread.unanswered_messages().is_empty(),
            "a reopened refused prompt is not unanswered: {:?}",
            thread.unanswered_messages()
        );
    });
    assert_eq!(
        requests(&reopened_launcher, "session/prompt").len(),
        0,
        "reopening does not resend a refused turn's prompt"
    );
}
