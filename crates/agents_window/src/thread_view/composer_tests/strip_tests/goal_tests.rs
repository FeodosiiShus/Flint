//! A goal is the harness's own: Flint hands `/goal` over as it was typed.

use super::*;

#[gpui::test]
async fn the_goal_commands_reach_the_agent_as_typed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (harness, commands) in [
        (
            Harness::ClaudeCode,
            vec!["/goal all tests pass", "/goal clear", "/goal"],
        ),
        (
            Harness::Codex,
            vec![
                "/goal all tests pass",
                "/goal pause",
                "/goal resume",
                "/goal clear",
                "/goal",
            ],
        ),
    ] {
        let launcher = agent(
            json!([{"name": "goal", "description": "Set a goal to keep pursuing.",
                "input": {"hint": "[<objective>|clear|pause|resume]"}}]),
            json!([]),
        );
        let (_view, cx) = open(harness, &launcher, &app_state, cx);
        for command in &commands {
            cx.simulate_input(command);
            cx.simulate_keystrokes("enter");
            // On the command's name alone, the first Enter takes it from the list.
            if *command == "/goal" {
                cx.simulate_keystrokes("enter");
            }
            cx.run_until_parked();
        }
        let sent = prompts(&launcher)
            .iter()
            .map(|prompt| {
                assert_eq!(prompt.as_array().map(Vec::len), Some(1), "{prompt}");
                prompt[0]["text"].as_str().unwrap_or_default().to_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(sent, commands, "{harness:?}");
    }
}
