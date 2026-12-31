use super::super::branch_notification::BranchNotification;
use super::*;

const MERGED_WITH_CONFLICTS: &str = "topic Merged with Conflicts";

/// The local change the smart merge stashes: the last line of `file.txt`
/// changed on top of the main branch tip. It does not touch the first line
/// the branches conflict on, so restoring it after the merge commit merges
/// cleanly instead of asking again.
const STASHED_LOCAL: &str = "uno\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";

/// Sets up a conflicted merge of `topic` into `main` with a local change to
/// `file.txt` that the merge's first attempt refuses to overwrite, so the
/// smart merge stashes it and the conflicts dialog opens with the stash kept.
async fn conflicted_merge_with_stashed_local(
    cx: &mut TestAppContext,
) -> (GitFixture, PathBuf, String) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    write(&root, "file.txt", STASHED_LOCAL);
    let head = tip(&root, "HEAD").await;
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
    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notice", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
                && fixture.reported("Local changes were not restored")
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_ne!(stashes(&root).await, "");
    (fixture, root, head)
}

/// Invokes "Resolve…" on the "Merged with Conflicts" notice, as a click would.
fn resolve_from_notice(fixture: &mut GitFixture) {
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
}

#[gpui::test]
async fn finishing_a_conflicted_merge_from_its_notice_restores_the_local_changes(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _head) = conflicted_merge_with_stashed_local(cx).await;

    resolve_from_notice(&mut fixture);
    accept_every_conflict(&mut fixture, Side::Right).await;
    open_conflicts(&mut fixture)
        .expect("the dialog reopened")
        .accept_and_finish();
    fixture
        .wait_for(
            "the merge to be committed and the stash restored",
            |_fixture| {
                !root.join(".git/MERGE_HEAD").exists()
                    && !root.join(".git/refs/stash").exists()
                    && read_file(root.join("file.txt")) == BOTH_ENDS_CHANGED
            },
        )
        .await;
    git_jobs_finished(&mut fixture).await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn aborting_a_conflicted_merge_from_its_notice_brings_the_local_changes_back(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, head) = conflicted_merge_with_stashed_local(cx).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Merge abort succeeded").await;

    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(current(&root).await, "main");
    assert_eq!(read_file(root.join("file.txt")), STASHED_LOCAL);
    assert_eq!(git(&root, &["status", "--porcelain"]).await, "M file.txt");
    assert_eq!(stashes(&root).await, "");
    assert!(!root.join(".git/MERGE_HEAD").exists());
}
