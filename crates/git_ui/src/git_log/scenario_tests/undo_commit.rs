use super::*;
use crate::git_panel::GitPanel;

#[gpui::test]
async fn a_merge_commit_cannot_be_reverted_or_undone_from_the_menu(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(&repository, &["merge", "-q", "--no-ff", "feature"]);
    let merge = head(&repository);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.right_click_commit(&merge).await;
    scenario.choose("Revert Commit").await;
    scenario.choose("Undo Commit").await;

    assert!(!scenario.modal_is_open());
    assert_eq!(head(&repository), merge);
    assert_eq!(git(&repository, &["status", "--porcelain"]), "");
}

#[gpui::test]
async fn undoing_the_last_commit_stages_its_changes_and_restores_its_message(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;
    let panel = scenario
        .workspace
        .update_in(&mut scenario.cx, GitPanel::new_test);
    scenario
        .workspace
        .update_in(&mut scenario.cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx)
        });
    scenario.cx.run_until_parked();

    scenario.right_click_commit(&history.third).await;
    assert!(
        scenario.bounds_center("MENU_ITEM-Undo Commit").is_some(),
        "Undo Commit executes immediately and must be offered without an ellipsis"
    );
    assert!(
        scenario.bounds_center("MENU_ITEM-Undo Commit…").is_none(),
        "Undo Commit must not promise a dialog with an ellipsis"
    );
    scenario.choose("Undo Commit").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the undo", |scenario| {
            head(&repository) == history.second
                && panel.read_with(&scenario.cx, |panel, cx| {
                    panel.commit_message.buffer().clone().read(cx).text().trim() == "add b"
                })
        })
        .await;
    assert_eq!(
        git(&repository, &["diff", "--cached", "--name-only"]),
        "b.txt"
    );
}

#[gpui::test]
async fn undo_commit_refuses_when_head_moved_after_the_menu_opened(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.third).await;
    let newer = commit_file(&history.repository, "c.txt", "four\n", "add c");
    scenario.choose("Undo Commit").await;

    scenario
        .wait_for("the refusal", |scenario| {
            scenario.reported("Undo commit failed")
        })
        .await;
    assert_eq!(head(&history.repository), newer);
    assert_eq!(
        git(&history.repository, &["diff", "--cached", "--name-only"]),
        ""
    );
}

#[gpui::test]
async fn a_commit_below_head_cannot_be_undone(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.second).await;
    scenario.choose("Undo Commit").await;

    assert!(!scenario.modal_is_open());
    assert_eq!(head(&history.repository), history.third);
}
