use super::*;

#[gpui::test]
async fn the_force_push_confirmation_answers_escape_and_enter_from_the_keyboard(
    cx: &mut TestAppContext,
) {
    let mut fixture = Fixture::open(cx, |fs, dot_git| {
        fs.insert_branches(dot_git, &["feature", "origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "feature", "origin/feature", tracked());
    })
    .await;
    fixture.run(|context, window, cx| {
        manage::push_branch(context, RefTarget::local("feature"), window, cx)
    });
    let dialog = fixture
        .modal::<PushDialog>()
        .expect("the push dialog is open");

    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.click_force_push(window, cx)
    });
    fixture.cx.run_until_parked();
    fixture.cx.dispatch_action(menu::Cancel);
    assert_eq!(
        dialog.read_with(&fixture.cx, |dialog, _| dialog.force_push_confirmation()),
        None,
        "Escape leaves the confirmation"
    );
    assert!(
        fixture.modal::<PushDialog>().is_some(),
        "and goes back to the push dialog"
    );
    let editor_focused = dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        gpui::Focusable::focus_handle(dialog, cx).is_focused(window)
    });
    assert!(editor_focused, "the branch editor has the focus again");

    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.click_force_push(window, cx)
    });
    fixture.cx.run_until_parked();
    fixture.cx.dispatch_action(menu::Confirm);
    fixture.cx.run_until_parked();
    let pushes = fixture
        .fs
        .with_git_state(&fixture.dot_git, false, |state| state.pushes.clone())
        .expect("the repository exists");
    assert!(
        pushes.is_empty(),
        "Enter does not press the danger button of the force push confirmation"
    );
    assert!(
        dialog
            .read_with(&fixture.cx, |dialog, _| dialog.force_push_confirmation())
            .is_some(),
        "the confirmation stays open"
    );
}
