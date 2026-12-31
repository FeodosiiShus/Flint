use super::*;

#[gpui::test]
async fn unprompted_work_clears_a_stale_cut_off_prompt(cx: &mut TestAppContext) {
    // A death left the last prompt cut off, so it reads as unanswered.
    // The agent then says something on its own: that unprompted work
    // begins a fresh turn, and the stale prompt must not come back as
    // unanswered once it is running.
    let launcher = replaying_agent(adapter(CLAUDE_SESSION), turn(""), |_, _| false);
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Opening answer."}}),
    );
    cx.run_until_parked();
    let prompt_id = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("the agent received a prompt");
    launcher
        .agent()
        .respond(&prompt_id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("lost prompt 🎉".into(), cx);
    });
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        let cut_off = thread
            .entries
            .iter()
            .rposition(
                |entry| matches!(entry, ThreadEntry::User { text } if text == "lost prompt 🎉"),
            )
            .expect("the lost prompt is shown");
        thread.cut_off_at = Some(cut_off);
    });
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .unanswered_messages()
                .iter()
                .map(|message| message.text.to_string())
                .collect::<Vec<_>>(),
            ["lost prompt 🎉"],
            "the cut-off prompt is unanswered before the unprompted work"
        );
    });
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Working on it on my own 🎉"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            thread.unanswered_messages().is_empty(),
            "unprompted work that began is not the cut-off turn: {:?}",
            thread
                .unanswered_messages()
                .iter()
                .map(|message| message.text.to_string())
                .collect::<Vec<_>>()
        );
    });
}
