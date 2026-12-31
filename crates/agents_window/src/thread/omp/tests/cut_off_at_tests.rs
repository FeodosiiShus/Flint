use super::*;

#[gpui::test]
async fn a_flint_extension_turn_clears_a_stale_cut_off_prompt(cx: &mut TestAppContext) {
    // A death left the last prompt cut off, so it reads as unanswered.
    // A silent extension turn that then runs must clear that: the stale
    // prompt is not the extension's, and must not come back as unanswered
    // once the extension turn is over.
    let launcher = flint_answer_script(json!({
        "leafId": "leaf-9",
        "entries": [{"id": "e", "depth": 0, "kind": "user", "text": "hi", "label": null, "onPath": true}]
    }));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("answered 🎉".into(), cx);
    });
    cx.run_until_parked();
    // The scripted agent answered that prompt; stream one answer so the
    // turn has an answer entry, then end it as answered.
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done."}}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("lost prompt 🎉".into(), cx);
    });
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        // Seed exactly what `close()` leaves when an agent dies over a
        // turn: the cut-off prompt, with an answered turn before it.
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
            "the cut-off prompt is unanswered before the extension turn"
        );
    });
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            thread.unanswered_messages().is_empty(),
            "a silent extension turn that ran is not the cut-off one: {:?}",
            thread
                .unanswered_messages()
                .iter()
                .map(|message| message.text.to_string())
                .collect::<Vec<_>>()
        );
    });
}
