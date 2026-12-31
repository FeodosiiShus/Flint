use super::super::branch_notification::BranchNotification;
use super::*;

const MERGED_WITH_CONFLICTS: &str = "topic Merged with Conflicts";

#[gpui::test]
async fn finishing_a_conflicted_merge_from_its_notice_restores_the_local_changes(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = sandbox(cx).await;
    commit_content(&root, "notes.txt", "notes\n", "notes").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_ne!(stashes(&root).await, "");

    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notice", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
                && fixture.reported("Local changes were not restored")
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_ne!(stashes(&root).await, "");

    let (notification, index) = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .find_map(|notification| {
                let notice = notification.read(cx).notice();
                if notice.title.as_deref() != Some(MERGED_WITH_CONFLICTS) {
                    return None;
                }
                let index = notice
                    .actions
                    .iter()
                    .position(|action| action.label.as_ref() == "Resolve…")?;
                Some((notification.clone(), index))
            })
            .expect("the merged with conflicts notice offers Resolve…")
    });
    notification.update_in(&mut fixture.cx, |notification, window, cx| {
        notification.invoke_action(index, window, cx);
    });
    fixture.cx.run_until_parked();
    accept_every_conflict(&mut fixture, Side::Right).await;
    open_conflicts(&mut fixture)
        .expect("the dialog reopened")
        .accept_and_finish();
    fixture
        .wait_for("the merge to be committed", |_fixture| {
            !root.join(".git/MERGE_HEAD").exists()
        })
        .await;
    fixture.cx.run_until_parked();
    git_jobs_finished(&mut fixture).await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}
