use super::*;

/// A merge whose only file has one change that was merged and one conflict that is still open.
async fn partly_resolved_merge(
    cx: &mut TestAppContext,
) -> (GitFixture, PathBuf, OpenConflictsDialog, String) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", BOTH_ENDS_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some_and(|dialog| !dialog.unresolved_files().is_empty())
        })
        .await;
    let conflicted = read_file(root.join("file.txt"));
    assert!(conflicted.contains("<<<<<<<"));

    let mut dialog = open_conflicts(&mut fixture).expect("the dialog is open");
    dialog.click_resolve_all();
    fixture
        .wait_for("the partial result", |_| {
            dialog.is_idle()
                && dialog
                    .auto_resolve_status()
                    .is_some_and(|status| status.contains("still require"))
        })
        .await;
    (fixture, root, dialog, conflicted)
}

async fn closing_brings_the_conflict_back(
    cx: &mut TestAppContext,
    close: impl Fn(&mut OpenConflictsDialog),
) {
    let (mut fixture, root, mut dialog, conflicted) = partly_resolved_merge(cx).await;
    let partial = read_file(root.join("file.txt"));

    close(&mut dialog);
    assert!(
        dialog
            .question()
            .is_some_and(|question| question.contains("partially resolved")),
        "the dialog didn't ask before discarding the partial result"
    );
    dialog.escape();
    assert_eq!(dialog.question(), None);
    assert!(open_conflicts(&mut fixture).is_some());
    assert_eq!(read_file(root.join("file.txt")), partial);

    close(&mut dialog);
    dialog.confirm();
    assert_eq!(dialog.question(), None, "Enter keeps the merge");
    assert!(open_conflicts(&mut fixture).is_some());
    assert_eq!(read_file(root.join("file.txt")), partial);

    close(&mut dialog);
    dialog.press_red_button();
    fixture
        .wait_for("the dialog to close", |fixture| {
            open_conflicts(fixture).is_none()
        })
        .await;

    assert_eq!(read_file(root.join("file.txt")), conflicted);
    assert_eq!(
        git(&root, &["diff", "--name-only", "--diff-filter=U"]).await,
        "file.txt"
    );
    assert!(root.join(".git/MERGE_HEAD").exists());
}

#[gpui::test]
async fn escape_with_a_partial_result_asks_and_brings_the_conflict_back(cx: &mut TestAppContext) {
    closing_brings_the_conflict_back(cx, OpenConflictsDialog::escape).await;
}

#[gpui::test]
async fn closing_the_window_with_a_partial_result_asks_and_brings_the_conflict_back(
    cx: &mut TestAppContext,
) {
    closing_brings_the_conflict_back(cx, OpenConflictsDialog::close_window).await;
}

#[gpui::test]
async fn closing_the_conflicts_and_aborting_restores_the_branch(cx: &mut TestAppContext) {
    let (mut fixture, root) = conflicted_merge(cx).await;
    let head = tip(&root, "HEAD").await;

    close_conflicts(&mut fixture).await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Merge abort succeeded").await;

    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
    assert!(!root.join(".git/MERGE_HEAD").exists());
}

async fn during_an_unfinished_merge(cx: &mut TestAppContext) -> (GitFixture, PathBuf, String) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["branch", "-q", "spare"]).await;
    start_conflicting_merge(&root).await;
    let merge_head = tip(&root, "MERGE_HEAD").await;
    let fixture = GitFixture::open(cx, directory).await;
    (fixture, root, merge_head)
}

#[gpui::test]
async fn a_second_merge_is_refused_during_an_unfinished_one(cx: &mut TestAppContext) {
    let (mut fixture, root, merge_head) = during_an_unfinished_merge(cx).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("spare"),
    );
    reported(&mut fixture, "Cannot Merge").await;

    assert_eq!(tip(&root, "MERGE_HEAD").await, merge_head);
}

#[gpui::test]
async fn a_rebase_is_refused_during_an_unfinished_merge(cx: &mut TestAppContext) {
    let (mut fixture, root, merge_head) = during_an_unfinished_merge(cx).await;

    menu(
        &mut fixture,
        MenuAction::RebaseCurrentOnto,
        RefTarget::local("spare"),
    );
    reported(&mut fixture, "Rebase not allowed").await;

    assert_eq!(tip(&root, "MERGE_HEAD").await, merge_head);
    assert_eq!(current(&root).await, "main");
}

#[gpui::test]
async fn checkout_is_refused_while_files_are_unmerged(cx: &mut TestAppContext) {
    let (mut fixture, root, merge_head) = during_an_unfinished_merge(cx).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("spare"),
    );
    reported(&mut fixture, "Cannot checkout because of unmerged files").await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "MERGE_HEAD").await, merge_head);
}
