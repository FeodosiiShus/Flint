//! Two cards for the same file under the same prompt text must not share a
//! row: the unprompted burst after the first "fix it" and the prompted turn
//! for the second "fix it" key apart, so opening one never opens the other.

use super::*;

fn silent_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

fn row_bounds(cx: &mut VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
    draw(cx);
    let mut rows: Vec<_> = cx
        .debug_bounds_with_prefix("turn-files-row-")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .collect();
    rows.sort_by(|left, right| {
        left.top()
            .partial_cmp(&right.top())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn click_row(cx: &mut VisualTestContext, row: usize) {
    let rows = row_bounds(cx);
    let bounds = rows.get(row).copied().expect("the card row is painted");
    let position = bounds.left_center() + gpui::point(px(4.), px(0.));
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn diff_card_count(cx: &mut VisualTestContext) -> usize {
    draw(cx);
    cx.debug_bounds_with_prefix("diff-card")
        .into_iter()
        .filter(|(name, _)| name.as_str() == "diff-card")
        .count()
}

fn last_prompt_id(launcher: &Arc<FakeLauncher>) -> Value {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("the agent received a prompt")
}

/// Turns the file `path` over through the session's own machinery and
/// leaves its card under the turn ending at the current last entry.
fn deliver_card(view: &Entity<ThreadView>, cx: &mut VisualTestContext, path: &str) {
    let file = ComputedDiff::new(FileDiff {
        path: PathBuf::from(path),
        old_text: Some("before the turn 🎉\n".to_string()),
        new_text: "after the turn 🚀\n".to_string(),
    });
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            let end = thread.entries.len().saturating_sub(1);
            thread.entries.set_turn_files(end, vec![file]);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
async fn an_unprompted_card_and_a_later_turn_with_the_same_prompt_do_not_share_a_row(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = silent_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    let path = "/code/app/сбой 🎉.txt";

    // The first "fix it": a prompted turn that ends with its answer.
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("fix it 🎉".into(), cx));
    });
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "First answer 🎉"}}),
    );
    cx.run_until_parked();
    agent.respond(
        &last_prompt_id(&launcher),
        json!({"stopReason": "end_turn"}),
    );
    cx.run_until_parked();
    deliver_card(&view, cx, path);
    assert_eq!(row_bounds(cx).len(), 1, "the prompted turn's card");

    // Unprompted work the agent begins by itself, after that prompt: it
    // borrows the first prompt and ends at once on its result report.
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "run",
            "kind": "execute", "status": "in_progress"}),
    );
    cx.run_until_parked();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Working on my own 🚀"}}),
    );
    cx.run_until_parked();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "usage_update", "used": 12, "size": 100,
            "_meta": {"_claude/origin": {"kind": "task-notification"}}}),
    );
    cx.run_until_parked();
    deliver_card(&view, cx, path);
    assert_eq!(
        row_bounds(cx).len(),
        2,
        "the unprompted card joins the first"
    );

    // The same words sent again: a second prompted turn, its own card.
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("fix it 🎉".into(), cx));
    });
    cx.run_until_parked();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Second answer 🎉"}}),
    );
    cx.run_until_parked();
    agent.respond(
        &last_prompt_id(&launcher),
        json!({"stopReason": "end_turn"}),
    );
    cx.run_until_parked();
    deliver_card(&view, cx, path);

    // All three cards are on screen, the last card at the end of the
    // transcript where the list follows it.
    let rows = row_bounds(cx);
    assert_eq!(rows.len(), 3, "one card row per turn: {rows:?}");
    assert_eq!(diff_card_count(cx), 0, "every row starts folded");

    // Opening the unprompted card (the middle row) unfolds only it.
    click_row(cx, 1);
    assert_eq!(
        diff_card_count(cx),
        1,
        "opening the unprompted row unfolds only that row"
    );
    // Folding it again leaves the other two folded.
    click_row(cx, 1);
    assert_eq!(diff_card_count(cx), 0, "folding it again folds only it");

    // Opening the second prompted turn's card unfolds only it.
    click_row(cx, 2);
    assert_eq!(
        diff_card_count(cx),
        1,
        "opening the later prompted row unfolds only that row"
    );
    click_row(cx, 2);
    assert_eq!(diff_card_count(cx), 0, "folding it again folds only it");

    // And the first prompted turn's card still opens on its own.
    click_row(cx, 0);
    assert_eq!(
        diff_card_count(cx),
        1,
        "opening the first prompted row unfolds only that row"
    );
}
