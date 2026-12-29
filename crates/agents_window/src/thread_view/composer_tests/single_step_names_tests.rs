use super::*;

fn single_step_labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .iter()
            .filter_map(|node| node.label().map(str::to_string))
            .collect()
    })
}

fn single_step_command(launcher: &FakeLauncher, id: &str, command: &str) {
    launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": "Run command",
            "kind": "execute",
            "status": "completed",
            "rawInput": {"command": command},
        }),
    );
}

#[gpui::test]
async fn a_single_command_names_it_while_running_and_after_it_ends(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "run-1",
            "title": "Run command",
            "kind": "execute",
            "status": "in_progress",
            "rawInput": {"command": "git status"},
        }),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-tool-header-1");
    let running = single_step_labels(cx);
    assert!(
        running.iter().any(|label| label.contains("git status")),
        "a running command names it: {running:?}"
    );

    launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "run-1",
            "status": "completed",
        }),
    );
    cx.run_until_parked();
    draw(cx);
    let done = single_step_labels(cx);
    assert!(
        done.iter().any(|label| label == "Ran `git status`"),
        "a finished command names it: {done:?}"
    );
}

#[gpui::test]
async fn a_single_tool_page_and_search_name_the_tool_address_and_words(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "lookup",
            "name": "mcp__docs__lookup",
            "title": "Look up docs",
            "kind": "other",
            "status": "completed",
        }),
    );
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Next."},
        }),
    );
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "fetch",
            "name": "WebFetch",
            "title": "Fetch page",
            "kind": "fetch",
            "status": "completed",
            "rawInput": {"url": "https://example.com/docs"},
        }),
    );
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Next."},
        }),
    );
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "search",
            "name": "Grep",
            "title": "Search code",
            "kind": "search",
            "status": "completed",
            "rawInput": {"pattern": "TODO"},
        }),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-tool-header-1");
    assert_bounds(cx, "thread-tool-header-3");
    assert_bounds(cx, "thread-tool-header-5");

    let labels = single_step_labels(cx);
    for expected in [
        "Used mcp__docs__lookup",
        "Opened https://example.com/docs",
        "Searched for “TODO”",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "expected step line {expected:?}: {labels:?}"
        );
    }
}

#[gpui::test]
async fn a_single_long_multiline_command_keeps_one_bounded_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let command = format!(
        "git status --short --branch --untracked-files=all {} --ignored\ncargo test --workspace",
        "x".repeat(160)
    );
    single_step_command(&launcher, "long-1", &command);
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-tool-header-1");
    let labels = single_step_labels(cx);
    let named = labels
        .iter()
        .find(|label| label.starts_with("Ran "))
        .expect("the command step line");
    assert!(
        named.starts_with("Ran `git status"),
        "the command starts the line: {named:?}"
    );
    assert!(
        !named.contains('\n'),
        "the name stays on one line: {named:?}"
    );
    assert!(
        named.as_str() != "Ran 1 command",
        "the command replaces the count: {named:?}"
    );

    let header = assert_bounds(cx, "thread-tool-header-1");
    let row = assert_bounds(cx, "timeline-row-content-1");
    assert!(
        header.right() <= row.right() + px(1.),
        "the line stays inside the column: {header:?} in {row:?}"
    );
}

#[gpui::test]
async fn one_command_names_it_while_several_steps_keep_the_summary(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "read-1",
            "name": "Read",
            "title": "Read file",
            "kind": "read",
            "status": "completed",
            "rawInput": {"path": "/code/app/src/main.rs"},
            "locations": [{"path": "/code/app/src/main.rs"}],
        }),
    );
    single_step_command(&launcher, "cmd-1", "git status");
    single_step_command(&launcher, "cmd-2", "cargo test");
    agent.update(
        "session-1",
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done."},
        }),
    );
    single_step_command(&launcher, "cmd-3", "git diff --stat");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-steps-1");
    assert_bounds(cx, "thread-tool-header-5");

    let labels = single_step_labels(cx);
    assert!(
        labels
            .iter()
            .any(|label| label == "Read 1 file, ran 2 commands"),
        "several steps keep the summary: {labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label.contains("git status")),
        "a summary does not name its commands: {labels:?}"
    );
    assert!(
        labels.iter().any(|label| label == "Ran `git diff --stat`"),
        "the single command names itself: {labels:?}"
    );
}

#[gpui::test]
async fn a_rejected_single_command_names_it_as_requested(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "push",
            "title": "git push",
            "kind": "execute",
            "status": "failed",
            "rawInput": {"command": "git push"},
            "_meta": {"claudeCode": {"nonExecutionKind": "user-rejected"}},
        }),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-tool-header-1");
    let labels = single_step_labels(cx);
    assert!(
        labels.iter().any(|label| label == "Requested `git push`"),
        "the rejected command names it: {labels:?}"
    );
}

#[gpui::test]
async fn a_thought_before_a_single_command_still_names_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "Checking."},
        }),
    );
    single_step_command(&launcher, "cmd-1", "git status");
    cx.run_until_parked();
    draw(cx);
    let labels = single_step_labels(cx);
    assert!(
        labels.iter().any(|label| label == "Ran `git status`"),
        "the command is named next to a thought: {labels:?}"
    );
}
