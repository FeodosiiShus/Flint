use super::*;

const COMMAND_SESSION: &str = "session-1";
const SHELL_HOOK: &str = "Check shell commands";
const GUARD_HOOK: &str = "Guard policy";
const HOOKED_COMMANDS: [&str; 5] = ["pwd", "whoami", "uname -a", "date +%s", "id -u"];

fn send_shell_hook_status(launcher: &FakeLauncher, hook: &str, operation: &str, status: &str) {
    launcher.agent().update(
        COMMAND_SESSION,
        json!({
            "sessionUpdate": "session_info_update",
            "_meta": {"kiro": {
                "kind": "hook_update",
                "hook": {
                    "hookId": format!("/code/app/.kiro/hooks/{hook}.json#hook-0"),
                    "operationId": operation,
                    "name": hook,
                    "status": status,
                    "actionType": "runCommand",
                },
            }},
        }),
    );
}

fn send_shell_tool_call(launcher: &FakeLauncher, command: &str, id: &str) {
    launcher.agent().update(
        COMMAND_SESSION,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": command,
            "kind": "execute",
            "status": "in_progress",
            "rawInput": {"command": command},
        }),
    );
    launcher.agent().update(
        COMMAND_SESSION,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": id,
            "status": "completed",
        }),
    );
}

fn send_kiro_edit(launcher: &FakeLauncher, path: &str, id: &str) {
    let input = json!({
        "path": path,
        "oldStr": "one\n",
        "newStr": "two\n",
    });
    launcher.agent().update(
        COMMAND_SESSION,
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": "Edit File",
            "kind": "edit",
            "status": "in_progress",
            "rawInput": input.clone(),
        }),
    );
    launcher.agent().update(
        COMMAND_SESSION,
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": id,
            "status": "completed",
            "rawInput": input,
        }),
    );
}

fn send_command_prompt(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn finish_command_turn(
    launcher: &FakeLauncher,
    ordinal: usize,
    answer: &str,
    cx: &mut VisualTestContext,
) {
    launcher.agent().update(
        COMMAND_SESSION,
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

fn command_fold_selectors(cx: &mut VisualTestContext) -> Vec<String> {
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

fn command_accessibility(cx: &mut VisualTestContext) -> (Vec<String>, Vec<String>) {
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

fn command_screen_text(cx: &mut VisualTestContext) -> String {
    let (values, labels) = command_accessibility(cx);
    values
        .into_iter()
        .chain(labels)
        .collect::<Vec<_>>()
        .join("\n")
}

#[gpui::test]
async fn hooks_between_kiro_commands_leave_one_command_group(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_command_prompt(cx, "run five commands");
    for (index, command) in HOOKED_COMMANDS.iter().enumerate() {
        let operation = format!("check-shell-{index}");
        send_shell_hook_status(&launcher, SHELL_HOOK, &operation, "completed");
        send_shell_tool_call(&launcher, command, &format!("shell-{index}"));
        cx.run_until_parked();
    }
    finish_command_turn(&launcher, 0, "All five finished.", cx);

    let folds = command_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        1,
        "the five commands are one group, not one line each: {folds:?}"
    );
    let (values, labels) = command_accessibility(cx);
    assert!(
        labels.iter().any(|label| label == "Ran 5 commands"),
        "the group line counts five commands: labels={labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label == "Ran 1 command"),
        "no command is split into its own line: labels={labels:?}"
    );
    assert!(
        !values
            .iter()
            .chain(labels.iter())
            .any(|text| text.contains(SHELL_HOOK)),
        "successful hooks stay inside the group until it is opened: values={values:?} labels={labels:?}"
    );

    click_at(cx, &folds[0]);
    draw(cx);
    let (values, _) = command_accessibility(cx);
    let mut events = Vec::new();
    let mut shown_commands = Vec::new();
    for value in &values {
        if value.contains(SHELL_HOOK) {
            events.push(true);
        } else if let Some(command) = HOOKED_COMMANDS
            .iter()
            .find(|command| value.contains(*command))
        {
            events.push(false);
            shown_commands.push(*command);
        }
    }
    assert_eq!(
        events.len(),
        HOOKED_COMMANDS.len() * 2,
        "opening the group shows each hook and each command: values={values:?}"
    );
    assert_eq!(
        shown_commands,
        HOOKED_COMMANDS.to_vec(),
        "the commands stay in order: values={values:?}"
    );
    for pair in events.windows(2) {
        assert_ne!(
            pair[0], pair[1],
            "each hook sits at its command: values={values:?}"
        );
    }
}

#[gpui::test]
async fn a_failed_kiro_hook_stays_visible_without_unfolding_its_commands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_command_prompt(cx, "run two commands");
    send_shell_hook_status(&launcher, SHELL_HOOK, "check-shell-0", "completed");
    send_shell_tool_call(&launcher, "pwd", "shell-0");
    send_shell_hook_status(&launcher, GUARD_HOOK, "guard-policy-1", "failed");
    send_shell_hook_status(&launcher, SHELL_HOOK, "check-shell-2", "completed");
    send_shell_tool_call(&launcher, "whoami", "shell-2");
    cx.run_until_parked();
    finish_command_turn(&launcher, 0, "Done.", cx);

    let folds = command_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        1,
        "the commands stay one group around the failed hook: {folds:?}"
    );
    let (values, labels) = command_accessibility(cx);
    let visible = command_screen_text(cx);
    let visible_lower = visible.to_lowercase();
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Ran 2 commands")),
        "the group line counts both commands: labels={labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label == "Ran 1 command"),
        "the commands are not split into one line each: labels={labels:?}"
    );
    assert!(
        visible_lower.contains("guard policy"),
        "the failed hook is visible without unfolding: {visible}"
    );
    assert!(
        visible_lower.contains("failed"),
        "the failed hook says it failed: {visible}"
    );
    assert!(
        !values
            .iter()
            .chain(labels.iter())
            .any(|text| text.contains(SHELL_HOOK)),
        "successful hooks stay inside the group: values={values:?} labels={labels:?}"
    );

    click_at(cx, &folds[0]);
    draw(cx);
    let visible = command_screen_text(cx);
    assert!(
        visible.contains(SHELL_HOOK),
        "opening the group shows its successful hooks: {visible}"
    );
    assert!(
        visible.contains("pwd") && visible.contains("whoami"),
        "opening the group shows both commands: {visible}"
    );
}

#[gpui::test]
async fn hooks_between_kiro_edits_leave_one_edit_group(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    send_command_prompt(cx, "edit two files");
    send_shell_hook_status(&launcher, SHELL_HOOK, "check-shell-0", "completed");
    send_kiro_edit(&launcher, "/code/app/first.rs", "edit-0");
    send_shell_hook_status(&launcher, GUARD_HOOK, "guard-policy-1", "failed");
    send_kiro_edit(&launcher, "/code/app/second.rs", "edit-1");
    cx.run_until_parked();
    finish_command_turn(&launcher, 0, "Done.", cx);

    let folds = command_fold_selectors(cx);
    assert_eq!(
        folds.len(),
        1,
        "the edits stay one Edit group across hooks: {folds:?}"
    );
    let (values, labels) = command_accessibility(cx);
    let visible = command_screen_text(cx);
    let visible_lower = visible.to_lowercase();
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Edited 2 files")),
        "the group line counts both edits: labels={labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label == "Edited 1 file"),
        "the edits are not split into one line each: labels={labels:?}"
    );
    assert!(
        visible_lower.contains("guard policy"),
        "the failed hook is named on the edit line: {visible}"
    );
    assert!(
        visible_lower.contains("failed"),
        "the failed hook says it failed: {visible}"
    );
    assert!(
        !values
            .iter()
            .chain(labels.iter())
            .any(|text| text.contains(SHELL_HOOK)),
        "successful hooks stay inside the edit group: values={values:?} labels={labels:?}"
    );

    click_at(cx, &folds[0]);
    draw(cx);
    let (values, _) = command_accessibility(cx);
    assert!(
        values.iter().any(|text| text.contains("first.rs")),
        "opening the group shows first.rs: {values:?}"
    );
    assert!(
        values.iter().any(|text| text.contains("second.rs")),
        "opening the group shows second.rs: {values:?}"
    );
    assert!(
        values.iter().any(|text| text.contains(SHELL_HOOK)),
        "opening the group shows the successful hook: {values:?}"
    );
}
