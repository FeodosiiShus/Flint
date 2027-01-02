use super::super::branch_notification::BranchNotification;
use super::*;

const WORK_IN_PROGRESS: &str = "work in progress\n";
const CONFLICTS_LEFT_OPEN: &str = "There are pending unresolved conflicts.Then you may continue rebase.\nYou also may abort rebase to restore the original branch and stop rebasing.";
const CONFLICTS_STILL_OPEN: &str = "Then you may continue rebase.\nYou also may abort rebase to restore the original branch and stop rebasing.";

/// `main` has an uncommitted change in `notes.txt` and a commit that conflicts with its remote.
async fn conflicting_update_with_local_changes(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    conflicting_update_of(&[FIRST_LINE_OTHER], cx).await
}

/// Every version in `ours` is a commit of its own that conflicts with the remote.
async fn conflicting_update_of(ours: &[&str], cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let sandbox = remote_sandbox(cx).await;
    commit_content(&sandbox.other, "notes.txt", "notes\n", "notes").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    git(&sandbox.root, &["pull", "-q"]).await;
    for content in ours {
        commit_content(&sandbox.root, "file.txt", content, "ours").await;
    }
    commit_content(&sandbox.other, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    write(&root, "notes.txt", WORK_IN_PROGRESS);
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Rebase).await;
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Cannot continue rebase").await;
    git_jobs_finished(&mut fixture).await;
    assert!(root.join(".git/rebase-merge").exists());
    assert_eq!(read_file(root.join("notes.txt")), "notes\n");
    (fixture, root)
}

#[gpui::test]
async fn an_update_stopped_by_conflicts_says_where_the_local_changes_are(cx: &mut TestAppContext) {
    let (mut fixture, root) = conflicting_update_with_local_changes(cx).await;

    reported(&mut fixture, "Local changes were not restored").await;
    assert_ne!(stashes(&root).await, "");
}

async fn finish_resolving(fixture: &mut GitFixture) {
    accept_every_conflict(fixture, Side::Left).await;
    open_conflicts(fixture)
        .expect("the dialog is open")
        .accept_and_finish();
}

async fn assert_updated_with_local_changes(root: &Path) {
    assert!(!root.join(".git/rebase-merge").exists());
    assert_eq!(read_file(root.join("notes.txt")), WORK_IN_PROGRESS);
    assert_eq!(stashes(root).await, "");
    assert_eq!(tip(root, "HEAD~1").await, tip(root, "origin/main").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

#[gpui::test]
async fn dismissing_an_update_conflicts_dialog_after_resolving_outside_reports_a_stopped_rebase(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicting_update_with_local_changes(cx).await;

    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    std::fs::write(root.join("file.txt"), FIRST_LINE_OTHER).expect("resolved file");
    git(&root, &["add", "file.txt"]).await;
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Rebase stopped").await;

    assert!(root.join(".git/rebase-merge").exists());
}

#[gpui::test]
async fn finishing_an_update_from_its_notification_restores_the_local_changes(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicting_update_with_local_changes(cx).await;

    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    finish_resolving(&mut fixture).await;
    fixture
        .wait_for("the rebase to finish", |_| {
            !root.join(".git/rebase-merge").exists()
        })
        .await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_updated_with_local_changes(&root).await;
}

#[gpui::test]
async fn resolving_an_update_at_the_second_attempt_restores_the_local_changes(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicting_update_with_local_changes(cx).await;

    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Pending Unresolved conflicts").await;
    fixture.click_action(CONFLICTS_STILL_OPEN, "Resolve…");
    finish_resolving(&mut fixture).await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_updated_with_local_changes(&root).await;
}

#[gpui::test]
async fn an_update_that_conflicts_again_keeps_the_local_changes_until_it_is_finished(
    cx: &mut TestAppContext,
) {
    let second_version = FIRST_LINE_OTHER.replace("uno", "eins");
    let (mut fixture, root) = conflicting_update_of(&[FIRST_LINE_OTHER, &second_version], cx).await;

    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    accept_every_conflict(&mut fixture, Side::Right).await;
    let first_dialog = open_conflicts(&mut fixture)
        .expect("the dialog is open")
        .window;
    open_conflicts(&mut fixture)
        .expect("the dialog is open")
        .accept_and_finish();
    fixture
        .wait_for("the conflicts of the second commit", |fixture| {
            open_conflicts(fixture).is_some_and(|dialog| dialog.window != first_dialog)
        })
        .await;
    close_conflicts(&mut fixture).await;
    git_jobs_finished(&mut fixture).await;
    assert!(root.join(".git/rebase-merge").exists());
    assert_ne!(stashes(&root).await, "");

    reported(&mut fixture, CONFLICTS_LEFT_OPEN).await;
    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    finish_resolving(&mut fixture).await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert!(!root.join(".git/rebase-merge").exists());
    assert_eq!(read_file(root.join("file.txt")), second_version);
    assert_eq!(read_file(root.join("notes.txt")), WORK_IN_PROGRESS);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn closing_a_resolved_update_leaves_the_rebase_to_continue(cx: &mut TestAppContext) {
    let (mut fixture, root) = conflicting_update_with_local_changes(cx).await;

    fixture.click_action(CONFLICTS_LEFT_OPEN, "Resolve…");
    accept_every_conflict(&mut fixture, Side::Left).await;
    close_conflicts(&mut fixture).await;
    git_jobs_finished(&mut fixture).await;
    assert!(root.join(".git/rebase-merge").exists());
    assert_ne!(stashes(&root).await, "");

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::ContinueRebase, window, cx)
    });
    reported(&mut fixture, "Rebase successful").await;

    assert_updated_with_local_changes(&root).await;
}

#[gpui::test]
async fn local_changes_that_cannot_be_restored_can_be_viewed(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let RemoteSandbox {
        directory, root, ..
    } = diverged_main(cx).await;
    git(&root, &["config", "core.hooksPath", ".git/hooks"]).await;
    let hooks = root.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("the hooks directory is created");
    write(
        &hooks,
        "post-rewrite",
        "#!/bin/sh\necho 'written by a hook' > file.txt\n",
    );
    std::fs::set_permissions(
        hooks.join("post-rewrite"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("the hook is executable");
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Rebase).await;
    reported(&mut fixture, "Could Not Restore Local Changes").await;

    assert_ne!(stashes(&root).await, "");
    assert_eq!(
        action_labels(&mut fixture, "Could Not Restore Local Changes"),
        ["View saved changes…"]
    );
}

fn action_labels(fixture: &mut GitFixture, title: &str) -> Vec<String> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .filter(|notification| notification.read(cx).notice().title.as_deref() == Some(title))
            .flat_map(|notification| notification.read(cx).notice().actions.clone())
            .map(|action| action.label.to_string())
            .collect()
    })
}

#[gpui::test]
async fn updating_by_rebase_keeps_a_commit_that_was_removed_from_the_remote(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    commit_file(&sandbox.other, "shared.txt", "shared").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    git(&sandbox.root, &["pull", "-q"]).await;
    commit_file(&sandbox.root, "local.txt", "local").await;
    git(&sandbox.other, &["reset", "-q", "--hard", "HEAD~1"]).await;
    commit_file(&sandbox.other, "clean.txt", "clean").await;
    git(&sandbox.other, &["push", "-q", "--force", "origin", "main"]).await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Rebase).await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_eq!(tip(&root, "HEAD~2").await, tip(&origin, "main").await);
    assert!(root.join("shared.txt").exists());
    assert!(root.join("local.txt").exists());
}
