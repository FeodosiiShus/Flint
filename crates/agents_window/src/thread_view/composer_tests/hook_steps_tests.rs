use super::*;

const HOOK_SESSION: &str = "session-1";
const HOOK_LINT: &str = "lint-on-save";
const HOOK_POLICY: &str = "check-policy";

fn send_kiro_hook_update(launcher: &FakeLauncher, name: &str, operation: &str, status: &str) {
    launcher.agent().update(
        HOOK_SESSION,
        json!({
            "sessionUpdate": "session_info_update",
            "_meta": {"kiro": {
                "kind": "hook_update",
                "hook": {
                    "hookId": format!("/code/app/.kiro/hooks/{name}.json#hook-0"),
                    "operationId": operation,
                    "name": name,
                    "status": status,
                    "actionType": "runCommand",
                },
            }},
        }),
    );
}

fn send_hook_prompt(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn finish_hook_turn(
    launcher: &FakeLauncher,
    ordinal: usize,
    answer: &str,
    cx: &mut VisualTestContext,
) {
    launcher.agent().update(
        HOOK_SESSION,
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": answer},
        }),
    );
    let prompt_id = {
        let agent = launcher.agent();
        let received = agent.received.lock();
        received
            .iter()
            .filter(|message| method(message) == Some("session/prompt"))
            .nth(ordinal)
            .map(|message| message["id"].clone())
            .expect("the session prompt")
    };
    launcher
        .agent()
        .respond(&prompt_id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
}

fn hook_fold_selectors(cx: &mut VisualTestContext) -> Vec<String> {
    draw(cx);
    let mut selectors = cx
        .debug_bounds_with_prefix("thread-steps-")
        .into_iter()
        .map(|(selector, _)| selector)
        .collect::<Vec<_>>();
    selectors.sort();
    selectors.dedup();
    selectors
}

fn hook_accessibility(cx: &mut VisualTestContext) -> (Vec<String>, Vec<String>) {
    cx.update(|window, cx| {
        let nodes = window.read_accessibility_tree(cx);
        let values = nodes
            .iter()
            .filter_map(|node| node.value().map(str::to_string))
            .collect::<Vec<_>>();
        let labels = nodes
            .iter()
            .filter_map(|node| node.label().map(str::to_string))
            .collect::<Vec<_>>();
        (values, labels)
    })
}

fn hook_entry_count(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, cx| view.thread.read(cx).shown_entries().len())
}

fn hook_expanded_text(cx: &mut VisualTestContext) -> String {
    let (mut values, labels) = hook_accessibility(cx);
    values.extend(labels);
    values.join(" ")
}

fn assert_hook_names_are_folded(values: &[String], labels: &[String]) {
    let folded_away = !values
        .iter()
        .chain(labels)
        .any(|text| text.contains(HOOK_LINT) || text.contains(HOOK_POLICY));
    assert!(
        folded_away,
        "hooks stay inside their fold until clicked: values={values:?} labels={labels:?}"
    );
}

#[gpui::test]
async fn kiro_hooks_fold_into_one_line_and_update_each_hook_in_place(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_hook_prompt(cx, "first message");
    assert_eq!(
        hook_entry_count(&view, cx),
        1,
        "the user's message starts the turn"
    );
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "running");
    cx.run_until_parked();
    assert_eq!(
        hook_entry_count(&view, cx),
        2,
        "one entry for the running hook"
    );
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "completed");
    cx.run_until_parked();
    assert_eq!(
        hook_entry_count(&view, cx),
        2,
        "the same hook entry changes from running to completed"
    );
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-1", "completed");
    cx.run_until_parked();
    assert_eq!(
        hook_entry_count(&view, cx),
        3,
        "a second hook has one entry of its own"
    );
    finish_hook_turn(&launcher, 0, "Done.", cx);
    draw(cx);

    let folds = hook_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        1,
        "the hooks of a turn fold into one line: {folds:?}"
    );
    let (values, labels) = hook_accessibility(cx);
    assert!(
        labels.iter().any(|label| label == "Ran 2 hooks"),
        "the fold says how many hooks ran: labels={labels:?}"
    );
    assert_hook_names_are_folded(&values, &labels);

    click_at(cx, &folds[0]);
    draw(cx);
    let shown = hook_expanded_text(cx);
    let shown_lower = shown.to_lowercase();
    assert!(shown.contains(HOOK_LINT), "{shown:?}");
    assert!(shown.contains(HOOK_POLICY), "{shown:?}");
    assert!(shown_lower.contains("completed"), "{shown:?}");
    assert!(
        !shown_lower.contains("running"),
        "each hook shows only its latest status: {shown:?}"
    );
}

#[gpui::test]
async fn a_failed_kiro_hook_is_visible_without_unfolding(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_hook_prompt(cx, "first message");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "running");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "completed");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-1", "running");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-1", "failed");
    cx.run_until_parked();
    assert_eq!(
        hook_entry_count(&view, cx),
        3,
        "a failed hook keeps the one entry it had while running"
    );
    finish_hook_turn(&launcher, 0, "Done.", cx);
    draw(cx);

    let folds = hook_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        1,
        "the hooks of a turn fold into one line: {folds:?}"
    );
    let (values, labels) = hook_accessibility(cx);
    assert!(
        labels.iter().any(|label| label == "Ran 2 hooks, 1 failed"),
        "a failed hook is visible without unfolding: labels={labels:?}"
    );
    assert_hook_names_are_folded(&values, &labels);

    click_at(cx, &folds[0]);
    draw(cx);
    let shown = hook_expanded_text(cx);
    let shown_lower = shown.to_lowercase();
    assert!(shown.contains(HOOK_LINT), "{shown:?}");
    assert!(shown.contains(HOOK_POLICY), "{shown:?}");
    assert!(shown_lower.contains("completed"), "{shown:?}");
    assert!(shown_lower.contains("failed"), "{shown:?}");
    assert!(!shown_lower.contains("running"), "{shown:?}");
}

#[gpui::test]
async fn kiro_hooks_get_one_folded_line_per_turn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_hook_prompt(cx, "first message");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "running");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-1", "completed");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-1", "running");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-1", "completed");
    finish_hook_turn(&launcher, 0, "First answer.", cx);
    assert_eq!(
        hook_entry_count(&view, cx),
        4,
        "the first turn has one entry per hook"
    );

    let first_folds = hook_fold_selectors(cx);
    assert_eq!(first_folds.len(), 1, "first turn: {first_folds:?}");

    send_hook_prompt(cx, "second message");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-2", "running");
    send_kiro_hook_update(&launcher, HOOK_LINT, "lint-2", "completed");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-2", "running");
    send_kiro_hook_update(&launcher, HOOK_POLICY, "policy-2", "completed");
    finish_hook_turn(&launcher, 1, "Second answer.", cx);
    assert_eq!(
        hook_entry_count(&view, cx),
        8,
        "each turn keeps its own user, two hooks and answer"
    );

    let folds = hook_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        2,
        "each turn gets its own folded line: {folds:?}"
    );
    let (values, labels) = hook_accessibility(cx);
    assert_eq!(
        labels
            .iter()
            .filter(|label| *label == "Ran 2 hooks")
            .count(),
        2,
        "one folded line per turn: labels={labels:?}"
    );
    assert_hook_names_are_folded(&values, &labels);

    for fold in &folds {
        click_at(cx, fold);
    }
    draw(cx);
    let shown = hook_expanded_text(cx);
    let shown_lower = shown.to_lowercase();
    assert!(shown.contains(HOOK_LINT), "{shown:?}");
    assert!(shown.contains(HOOK_POLICY), "{shown:?}");
    assert!(shown_lower.contains("completed"), "{shown:?}");
    assert!(!shown_lower.contains("running"), "{shown:?}");
}
