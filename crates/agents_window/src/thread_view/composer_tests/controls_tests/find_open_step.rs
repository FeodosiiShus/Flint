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
    cx.simulate_input("step");
    assert_eq!(find_count(cx).as_deref(), Some("1/5"));
    click_at(cx, "thread-tool-header-1");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_eq!(
        find_count(cx).as_deref(),
        Some("0/0"),
        "folding the step while searching takes its matches away"
    );
    assert_eq!(painted_matches(cx), (Vec::new(), Vec::new()));
}
