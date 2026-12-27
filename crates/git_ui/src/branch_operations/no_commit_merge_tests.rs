use std::path::PathBuf;

use gpui::TestAppContext;
use serde_json::json;

use super::integrate;
use super::ongoing::{OngoingOperationAction, run_ongoing_action};
use super::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, read_file, real_git_directory,
};
use super::smart_operation::SmartOperationDialog;
use crate::branch_refs::RefTarget;

const BASE: &str = "first\nsecond\nthird\nfourth\nfifth\n";
const THEIRS: &str = "theirs\nsecond\nthird\nfourth\nfifth\n";
const LOCAL: &str = "first\nsecond\nthird\nfourth\nlocal\n";
const MERGED: &str = "theirs\nsecond\nthird\nfourth\nfifth\n";

/// Merges `topic` into a `main` that has a change in the way, a staged change, a staged new file
/// and an untracked one, where Git is told not to commit the merge.
async fn merge_without_commit(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let directory = real_git_directory(cx, json!({ "project": {} }));
    let root = directory.path().join("project");
    initialize_repository(&root).await;
    commit_file(&root, "staged.txt", "committed").await;
    std::fs::write(root.join("file.txt"), BASE).expect("the file is written");
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "-m", "base"]).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    std::fs::write(root.join("file.txt"), THEIRS).expect("the file is written");
    git(&root, &["commit", "-q", "-a", "-m", "theirs"]).await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "ours.txt", "ours").await;
    git(
        &root,
        &["config", "branch.main.mergeOptions", "--no-commit"],
    )
    .await;

    std::fs::write(root.join("file.txt"), LOCAL).expect("the file is written");
    std::fs::write(root.join("staged.txt"), "staged").expect("the file is written");
    std::fs::write(root.join("new.txt"), "new").expect("the file is written");
    git(&root, &["add", "staged.txt", "new.txt"]).await;
    std::fs::write(root.join("untracked.txt"), "untracked").expect("the file is written");

    let mut fixture = GitFixture::open(cx, directory).await;
    fixture.start(|context, window, cx| {
        integrate::merge_into_current(context, RefTarget::local("topic"), window, cx)
    });
    fixture
        .wait_for("the question about local changes", |fixture| {
            fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
                workspace.active_modal::<SmartOperationDialog>(cx).is_some()
            })
        })
        .await;
    fixture.cx.dispatch_action(menu::Confirm);
    fixture
        .wait_for("the merge to stop", |fixture| {
            fixture.reported("Could Not Merge topic") || fixture.reported("Merged topic to main")
        })
        .await;

    assert!(
        !fixture.reported("Merged topic to main"),
        "an uncommitted merge was reported as done"
    );
    assert!(root.join(".git/MERGE_HEAD").exists(), "the merge is open");
    assert_eq!(
        read_file(root.join("file.txt")),
        MERGED,
        "the stash was restored into the open merge"
    );
    assert!(!root.join("new.txt").exists());
    (fixture, root)
}

async fn assert_changes_are_back(root: &std::path::Path, file_content: &str) {
    assert_eq!(read_file(root.join("file.txt")), file_content);
    assert_eq!(read_file(root.join("staged.txt")), "staged");
    assert_eq!(read_file(root.join("new.txt")), "new");
    assert_eq!(read_file(root.join("untracked.txt")), "untracked");
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).await,
        "new.txt\nstaged.txt"
    );
}

#[gpui::test]
async fn aborting_an_uncommitted_merge_brings_back_every_local_change(cx: &mut TestAppContext) {
    let (mut fixture, root) = merge_without_commit(cx).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    fixture
        .wait_for("the confirmation", |fixture| {
            fixture.cx.has_pending_prompt()
        })
        .await;
    fixture.cx.simulate_prompt_answer("Abort");
    fixture
        .wait_for("the changes to return", |_| root.join("new.txt").exists())
        .await;
    let barrier = fixture
        .context
        .repository
        .update(&mut fixture.cx, |repository, _| repository.barrier());
    barrier.await.expect("the repository is open");

    assert_changes_are_back(&root, LOCAL).await;
    assert_eq!(git(&root, &["stash", "list"]).await, "");
}

#[gpui::test]
async fn committing_an_uncommitted_merge_keeps_every_local_change_in_the_stash(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = merge_without_commit(cx).await;
    assert!(fixture.reported("Local changes were not restored"));

    git(&root, &["commit", "-q", "--no-edit"]).await;
    git(&root, &["stash", "pop", "-q", "--index"]).await;

    assert_changes_are_back(&root, "theirs\nsecond\nthird\nfourth\nlocal\n").await;
}
