//! ⌘F in the text of a step that is open.

use super::*;

#[gpui::test]
async fn find_reads_an_open_step(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let mut shell = tool_entry(
        "shell",
        "terminal",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "echo step"})),
        None,
    );
    shell.output = Some(
        format!(
            "step 1\n{}\nstep 2\nstep 3\nstep 4\n{}",
            "filler line\n".repeat(40),
            "filler line\n".repeat(40)
        )
        .into(),
    );
    let entries = vec![
        user("Run it"),
        ThreadEntry::Tool(shell),
        ThreadEntry::Thought {
            text: "A quiet thought.\n\nMore text follows.".to_string(),
            started: Instant::now(),
            duration: Some(Duration::from_secs(1)),
        },
    ];
    push_entries(&view, cx, entries);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("step");
    assert_eq!(find_count(cx).as_deref(), Some("0/0"), "folded steps");

    click_at(cx, "thread-steps-1");
    click_at(cx, "thread-tool-header-1");
    click_at(cx, "thread-thought-2");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-tool-body-1");
    assert_bounds(cx, "thread-thought-body-2");

    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("step");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/5"),
        "in the open command"
    );
    draw(cx);
    draw(cx);
    assert_match_in_sight(cx, "the match in the command the header shows");
    let (painted, active) = painted_matches(cx);
    assert_eq!(active.len(), 1, "the command match is the active one");
    assert!(
        !painted.is_empty(),
        "the output matches that are in sight keep their marks: {painted:?}"
    );

    for count in ["2/5", "3/5", "4/5", "5/5"] {
        cx.simulate_keystrokes("enter");
        assert_eq!(find_count(cx).as_deref(), Some(count), "{count}");
    }
    assert_match_in_sight(cx, "step 4, deep in the output that scrolls by itself");

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("thought");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/1"),
        "in the open thought"
    );
    draw(cx);
    draw(cx);
    assert_match_in_sight(cx, "in the thought");

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("thought");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/1"),
        "in the open thought"
    );
    click_at(cx, "thread-thought-2");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("0/0"),
        "folding the thought while searching takes its match away"
    );
    assert_eq!(painted_matches(cx), (Vec::new(), Vec::new()));

    click_at(cx, "thread-thought-2");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/1"),
        "reopening the thought brings its match back"
    );

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("step");
    assert_eq!(find_count(cx).as_deref(), Some("1/5"));
    click_at(cx, "thread-tool-header-1");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("0/0"),
        "folding the step while searching takes its matches away"
    );
    assert_eq!(painted_matches(cx), (Vec::new(), Vec::new()));

    click_at(cx, "thread-tool-header-1");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/5"),
        "reopening the step brings its matches back"
    );

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("thought");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/1"),
        "in the open thought"
    );
    click_at(cx, "thread-steps-1");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("0/0"),
        "folding the steps while searching takes their matches away"
    );
    assert_eq!(painted_matches(cx), (Vec::new(), Vec::new()));

    click_at(cx, "thread-steps-1");
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/1"),
        "reopening the steps brings their matches back"
    );
}

#[gpui::test]
async fn find_reads_the_output_of_a_tool_that_is_not_a_step(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let mut shell = tool_entry(
        "shell",
        "ls --sort=size --reverse",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "ls --sort=size --reverse"})),
        None,
    );
    shell.output = Some("needle one\nneedle two".into());
    push_entries(&view, cx, vec![user("Run it"), ThreadEntry::Tool(shell)]);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(find_count(cx).as_deref(), Some("0/0"), "the folded tool");

    click_at(cx, "thread-tool-header-1");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-tool-body-1");

    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(find_count(cx).as_deref(), Some("1/2"), "in the open output");
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("2/2"));
    assert_match_in_sight(cx, "in the output of a tool that is not a step");
}

/// Advances past the search refresh that a click on a fold schedules.
fn advance_find_refresh(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

#[gpui::test]
async fn find_scrolls_to_the_output_when_the_command_matches_at_the_same_place(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let prefix = "filler line\n".repeat(40);
    let at_same_place = "x".repeat(prefix.len() - "echo ".len());
    let command = format!("echo {at_same_place}needle");
    let output = format!("{prefix}needle after the scroll area");
    assert_eq!(command.find("needle"), Some(prefix.len()));
    assert_eq!(output.find("needle"), Some(prefix.len()));
    let mut shell = tool_entry(
        "shell",
        "terminal",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": command})),
        None,
    );
    shell.output = Some(output.into());
    push_entries(&view, cx, vec![user("Run it"), ThreadEntry::Tool(shell)]);
    draw(cx);

    click_at(cx, "thread-tool-header-1");
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-tool-body-1");

    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/2"),
        "the command match is in sight first"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("2/2"));
    draw(cx);
    draw(cx);
    assert_match_in_sight(cx, "stepping to the output match scrolls the output itself");

    // Opening a plan created no second text for the same words.
    let mut plan = tool_entry(
        "plan",
        "Plan",
        ToolKind::SwitchMode,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    plan.output = Some("needle in a plan".into());
    push_entries(&view, cx, vec![ThreadEntry::Tool(plan)]);
    draw(cx);
    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(find_count(cx).as_deref(), Some("1/3"), "in the folded plan");
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("2/3"), "in the output");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("3/3"),
        "the plan opens to its match"
    );
    advance_find_refresh(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("3/3"),
        "the open plan is not counted twice"
    );
}
