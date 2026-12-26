use std::path::{Path, PathBuf};

use gpui::{Entity, TestAppContext};
use serde_json::json;

use super::{CreateBranchRequest, checkout, create_branch_from};
use crate::branch_operations::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, read_file, real_git_directory,
};
use crate::branch_operations::smart_operation::{SmartChoice, SmartOperationDialog};
use crate::branch_refs::RefTarget;

/// A name with a space and non-ASCII letters, to be passed back to git as it was listed.
const COLLIDING: &str = "né w.txt";

/// `topic` changes the colliding file; `main` has local changes in it, in another tracked file
/// and in a newly staged one.
async fn dirty_repository(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let directory = real_git_directory(cx, json!({}));
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("project");
    initialize_repository(&root).await;
    commit_file(&root, "other.txt", "other").await;
    commit_file(&root, COLLIDING, "base").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, COLLIDING, "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, COLLIDING, "discard me");
    write(&root, "other.txt", "keep me");
    write(&root, "added.txt", "keep me too");
    git(&root, &["add", "added.txt"]).await;
    (GitFixture::open(cx, directory).await, root)
}

fn write(root: &Path, name: &str, content: &str) {
    std::fs::write(root.join(name), content).expect("the file is written");
}

async fn force_checkout(fixture: &mut GitFixture, report: &str) {
    let mut dialog: Option<Entity<SmartOperationDialog>> = None;
    fixture
        .wait_for("the dialog", |fixture| {
            dialog = fixture
                .workspace
                .read_with(&fixture.cx, |workspace, cx| workspace.active_modal(cx));
            dialog.is_some()
        })
        .await;
    dialog
        .expect("the dialog is open")
        .update(&mut fixture.cx, |dialog, cx| {
            dialog.choose(SmartChoice::Force, cx)
        });
    fixture
        .wait_for(report, |fixture| fixture.reported(report))
        .await;
}

/// Only the file the dialog named may lose its changes.
async fn assert_only_listed_changes_discarded(root: &Path, head: &str) {
    assert_eq!(git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await, head);
    assert_eq!(
        git(root, &["rev-parse", "HEAD"]).await,
        git(root, &["rev-parse", "topic"]).await
    );
    assert_eq!(read_file(root.join(COLLIDING)), "topic");
    assert_eq!(read_file(root.join("other.txt")), "keep me");
    assert_eq!(read_file(root.join("added.txt")), "keep me too");
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).await,
        "added.txt"
    );
    assert_eq!(git(root, &["stash", "list"]).await, "");
}

#[gpui::test]
async fn force_checkout_of_a_branch_keeps_the_changes_it_did_not_list(cx: &mut TestAppContext) {
    let (mut fixture, root) = dirty_repository(cx).await;
    fixture.start(|context, window, cx| {
        checkout(context, RefTarget::local("topic"), window, cx)
    });

    force_checkout(&mut fixture, "Checked out topic").await;

    assert_only_listed_changes_discarded(&root, "topic").await;
}

#[gpui::test]
async fn force_checkout_of_a_tag_keeps_the_changes_it_did_not_list(cx: &mut TestAppContext) {
    let (mut fixture, root) = dirty_repository(cx).await;
    git(&root, &["tag", "v1", "topic"]).await;
    fixture.start(|context, window, cx| checkout(context, RefTarget::tag("v1"), window, cx));

    force_checkout(&mut fixture, "Checked out refs/tags/v1").await;

    assert_only_listed_changes_discarded(&root, "HEAD").await;
}

async fn force_create_branch(cx: &mut TestAppContext, name: &str, overwrite: bool) {
    let (mut fixture, root) = dirty_repository(cx).await;
    let request = CreateBranchRequest {
        name: name.to_string(),
        start: "topic".to_string(),
        checkout: true,
        overwrite,
        peel_start: true,
    };
    fixture.start(|context, window, cx| create_branch_from(context, request, window, cx));

    force_checkout(
        &mut fixture,
        &format!("Checked out new branch {name} from topic"),
    )
    .await;

    assert_only_listed_changes_discarded(&root, name).await;
}

#[gpui::test]
async fn force_checkout_of_a_new_branch_keeps_the_changes_it_did_not_list(cx: &mut TestAppContext) {
    force_create_branch(cx, "fresh", false).await;
}

#[gpui::test]
async fn force_overwriting_the_current_branch_keeps_the_changes_it_did_not_list(
    cx: &mut TestAppContext,
) {
    force_create_branch(cx, "main", true).await;
}
