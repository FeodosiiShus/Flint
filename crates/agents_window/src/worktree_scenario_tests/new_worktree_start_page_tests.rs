use std::path::Path;

use git_ui_core::worktree_dialog::{NewWorktreeForm, is_valid_branch_name};
use gpui::{Entity, Focusable as _, TestAppContext};

use super::{AgentsTest, Fixture, git};

async fn open_new_worktree_through_the_menu(test: &mut AgentsTest) -> Entity<NewWorktreeForm> {
    test.click("agent-checkout");
    test.click("MENU_ITEM-New worktree");
    test.wait("the branches are loaded", |this, cx| {
        this.worktree_form
            .as_ref()
            .is_some_and(|form| form.read(cx).loaded_refs().is_some())
    })
    .await;
    test.form()
}

fn branch_name_field_is_focused(test: &mut AgentsTest, form: &Entity<NewWorktreeForm>) -> bool {
    test.view.update_in(&mut test.cx, |_, window, cx| {
        form.read(cx)
            .branch_name_editor()
            .focus_handle(cx)
            .contains_focused(window, cx)
    })
}

#[gpui::test]
async fn opening_new_worktree_leaves_the_message_in_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("Fix the login bug");
    test.draw();
    let before = test.expect_bounds("start-session-card");

    open_new_worktree_through_the_menu(&mut test).await;

    let after = test.expect_bounds("start-session-card");
    assert!(
        (after.top() - before.top()).abs() <= gpui::px(1.),
        "the message field moved vertically from {} to {}",
        before.top().as_f32(),
        after.top().as_f32()
    );
    assert!(
        (after.left() - before.left()).abs() <= gpui::px(1.),
        "the message field moved sideways from {} to {}",
        before.left().as_f32(),
        after.left().as_f32()
    );
}

#[gpui::test]
async fn opening_new_worktree_proposes_a_branch_name_and_focuses_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("Fix the login bug");

    let form = open_new_worktree_through_the_menu(&mut test).await;

    let proposed = form.read_with(&test.cx, |form, cx| {
        form.branch_name_editor().read(cx).text(cx)
    });
    assert!(
        !proposed.trim().is_empty(),
        "the branch name is proposed from the message instead of left empty"
    );
    assert!(
        is_valid_branch_name(&proposed),
        "the proposed branch name is one git accepts: {proposed:?}"
    );
    assert!(
        branch_name_field_is_focused(&mut test, &form),
        "the branch name field keeps the focus"
    );
}

#[gpui::test]
async fn starting_without_a_branch_name_marks_the_field_and_focuses_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.view.update_in(&mut test.cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    assert!(
        !branch_name_field_is_focused(&mut test, &form),
        "the keyboard is in the message field"
    );

    test.click("start-agent-session");

    let problem = form.read_with(&test.cx, |form, cx| form.shown_branch_problem(cx));
    assert_eq!(
        problem.as_deref(),
        Some("Specify name for the new branch"),
        "the empty branch name is reported at the field"
    );
    let field_error = test
        .bounds("INPUT_FIELD_ERROR")
        .expect("the branch name field shows its problem");
    let card = test.expect_bounds("agent-new-worktree");
    let branch_list = test.expect_bounds("worktree-branch-list");
    assert!(
        field_error.top() >= card.top() && field_error.bottom() <= card.bottom(),
        "the problem is inside the worktree form"
    );
    assert!(
        field_error.bottom() <= branch_list.top(),
        "the problem is beside the branch name field, above the branch list"
    );
    assert!(
        test.bounds("start-session-error").is_none(),
        "the problem is not repeated at the bottom of the page"
    );
    assert!(
        test.bounds("worktree-branch-problem").is_none(),
        "the problem is not repeated below the branch list"
    );
    assert!(
        branch_name_field_is_focused(&mut test, &form),
        "the empty branch name field takes the focus"
    );

    test.cx.simulate_input("agent");
    test.cx.run_until_parked();
    test.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert_eq!(
        test.error(),
        None,
        "the refused error clears on the first edit"
    );
    assert!(
        test.cx.debug_bounds("start-session-error").is_none(),
        "the old error does not reappear at the bottom while typing"
    );
    test.wait("the branch name problem clears", |this, cx| {
        this.worktree_form
            .as_ref()
            .is_some_and(|form| form.read(cx).shown_branch_problem(cx).is_none())
    })
    .await;
    assert!(
        test.bounds("INPUT_FIELD_ERROR").is_none(),
        "typing a branch name clears the field's problem"
    );
}

#[gpui::test]
async fn a_multi_line_git_error_keeps_its_action_on_the_first_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;

    test.start().await;

    let error = test.error().expect("the git failure is shown");
    assert!(
        error.lines().count() > 1,
        "a git failure with several lines: {error:?}"
    );
    let error_bounds = test.expect_bounds("start-session-error");
    let action = test.expect_bounds("use-local-base");
    assert!(
        action.center().y < error_bounds.center().y,
        "the error action aligns with the first line instead of the middle of the multi-line message"
    );
}

#[gpui::test]
async fn the_start_page_does_not_jump_between_the_first_and_later_frames(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("Fix the login bug");
    test.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    test.cx.run_until_parked();
    let first = test
        .cx
        .debug_bounds("start-session-card")
        .expect("the card is painted on the first frame");

    test.draw();

    let later = test.expect_bounds("start-session-card");
    assert!(
        (later.top() - first.top()).abs() <= gpui::px(1.),
        "the start page moved from the first frame ({}) to later frames ({})",
        first.top().as_f32(),
        later.top().as_f32()
    );
}

#[gpui::test]
async fn a_proposed_branch_that_already_exists_gets_a_suffix(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "fix-the-login-bug"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("Fix the login bug");

    let form = open_new_worktree_through_the_menu(&mut test).await;

    let proposed = form.read_with(&test.cx, |form, cx| {
        form.branch_name_editor().read(cx).text(cx)
    });
    assert_eq!(proposed, "fix-the-login-bug-2");
}

#[gpui::test]
async fn refusing_an_invalid_location_focuses_the_location_field(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    form.update_in(&mut test.cx, |form, window, cx| {
        form.set_location(Path::new("relative/path"), window, cx)
    });
    test.cx.run_until_parked();

    test.click("start-agent-session");

    let focused = test.view.update_in(&mut test.cx, |_, window, cx| {
        form.read(cx)
            .location_editor()
            .focus_handle(cx)
            .contains_focused(window, cx)
    });
    assert!(focused, "a location error focuses the location field");
}
