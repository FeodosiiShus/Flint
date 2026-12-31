use super::*;
use serde_json::json;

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
            launcher.clone(),
            None,
            cx,
        );
        reopened.show_until_loaded(tail, cx);
        reopened
    });
    cx.run_until_parked();
    reopened.read_with(cx, |thread, _| {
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
    let sent: Vec<Value> = launcher
        .agents
        .lock()
        .iter()
        .flat_map(|agent| {
            agent
                .received
                .lock()
                .iter()
                .filter(|m| method(m) == Some("session/prompt"))
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "reopening does not resend a stopped turn's prompt: {sent:?}"
    );
}
