use super::*;

#[track_caller]
fn assert_cross_over_the_snake(project: &mut Project) {
    let tab = painted(project, "PROJECT_TAB-ui-standard");
    painted(project, "PROJECT_TAB_SNAKE-ui-standard");
    project
        .cx
        .simulate_mouse_move(tab.center(), None, Modifiers::none());
    settle(project);
    assert_eq!(
        painted(project, "PROJECT_TAB-ui-standard"),
        tab,
        "the cross takes no room"
    );
    let close = painted(project, "PROJECT_TAB_CLOSE-ui-standard");
    assert!(tab.contains(&close.center()), "{close:?} in {tab:?}");
    leave(project);
}

#[test]
fn an_agent_in_a_terminal_tab_shows_on_its_project_tab() {
    run_design_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        let first = project.workspace.clone();
        let second = add_second_project(&mut project, &fs).await;
        activate(&mut project, &first);
        apply(&mut project, DEFAULT_CONFIGURATION);
        let terminal = add_terminal_tab(&mut project, &first);
        assert!(
            project
                .cx
                .debug_bounds_with_prefix("PROJECT_TAB_SNAKE-")
                .is_empty(),
            "no project tab is busy before an agent runs"
        );

        simulate_terminal_command(&mut project, &terminal, "omp", "π ⠙ Fix login");
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");
        assert!(
            find_bounds(&mut project, "PROJECT_TAB_SNAKE-second-project").is_none(),
            "the project without an agent stays quiet"
        );
        painted(&mut project, "TAB_ACTIVITY-Running");
        assert_cross_over_the_snake(&mut project);

        click_project_tab(&mut project, "second-project");
        assert_eq!(active_workspace(&mut project), second);
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π ! Fix login");
        painted(&mut project, "PROJECT_TAB_ATTENTION-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π ⠙ Fix login");
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π > Fix login");
        painted(&mut project, "PROJECT_TAB_COMPLETED-ui-standard");
        assert!(
            project
                .cx
                .debug_bounds_with_prefix("PROJECT_TAB_SNAKE-")
                .is_empty(),
            "a finished agent stops the snake"
        );

        click_project_tab(&mut project, "ui-standard");
        assert_eq!(active_workspace(&mut project), first);
        assert!(
            find_bounds(&mut project, "PROJECT_TAB_COMPLETED-ui-standard").is_none(),
            "visiting the project clears its completed mark"
        );
    });
}
