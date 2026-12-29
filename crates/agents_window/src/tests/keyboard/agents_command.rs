use super::*;

#[gpui::test]
async fn the_agents_command_does_not_open_the_missing_folder_as_a_file(cx: &mut TestAppContext) {
    let Setup { code_window, .. } = setup_with_files(json!({"a.rs": ""}), cx).await;
    press(code_window, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session_in(agents, "/code/app", Harness::ClaudeCode, cx);

    type_text(agents.into(), "/agents ", cx);
    press(agents.into(), "enter", cx);

    let opened = code_workspace(code_window, cx, |workspace, cx| {
        workspace
            .items(cx)
            .filter_map(|item| item.project_path(cx))
            .filter_map(|path| workspace.project().read(cx).absolute_path(&path, cx))
            .collect::<Vec<_>>()
    });
    assert!(
        !opened.contains(&PathBuf::from("/code/app/.claude/agents")),
        "the missing agents folder opened as an editor tab: {opened:?}"
    );

    let visual = VisualTestContext::from_window(agents.into(), cx);
    let (message, detail) = visual
        .pending_prompt()
        .expect("the missing folder is reported");
    assert_eq!(message, "This folder does not exist.");
    assert_eq!(detail, "/code/app/.claude/agents");
    visual.simulate_prompt_answer("OK");
    cx.run_until_parked();
}
