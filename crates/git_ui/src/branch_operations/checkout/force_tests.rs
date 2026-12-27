use std::path::{Path, PathBuf};

use gpui::{Entity, EntityId, TestAppContext};
use serde_json::json;

use super::{CreateBranchRequest, checkout, create_branch_from};
use crate::branch_operations::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, read_file, real_git_directory,
};
use crate::branch_operations::smart_operation::{SmartChoice, SmartOperationDialog};
use crate::branch_refs::RefTarget;

/// A name with a space and non-ASCII letters, to be passed back to git as it was listed.
const COLLIDING: &str = "né w.txt";

/// `topic` changes the colliding file and `later.txt` and adds `topic-only.txt`; `main` has local
/// changes in the colliding file and, out of the way of the checkout, one of every other kind.
async fn dirty_repository(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let directory = real_git_directory(cx, json!({}));
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("project");
    initialize_repository(&root).await;
    for name in ["other.txt", "staged.txt", "deleted.txt", "later.txt"] {
        commit_file(&root, name, name).await;
    }
    commit_file(&root, COLLIDING, "base").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, COLLIDING, "topic").await;
    commit_file(&root, "later.txt", "later on topic").await;
    commit_file(&root, "topic-only.txt", "from topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, COLLIDING, "discard me");
    write(&root, "other.txt", "keep me");
    write(&root, "staged.txt", "keep me staged");
    write(&root, "added.txt", "keep me too");
    git(&root, &["add", "staged.txt", "added.txt"]).await;
    std::fs::remove_file(root.join("deleted.txt")).expect("the file is deleted");
    (GitFixture::open(cx, directory).await, root)
}

fn write(root: &Path, name: &str, content: &str) {
    std::fs::write(root.join(name), content).expect("the file is written");
}

async fn dialog(
    fixture: &mut GitFixture,
    previous: Option<EntityId>,
) -> Entity<SmartOperationDialog> {
    let mut dialog: Option<Entity<SmartOperationDialog>> = None;
    fixture
        .wait_for("the dialog", |fixture| {
            dialog = fixture
                .workspace
                .read_with(&fixture.cx, |workspace, cx| workspace.active_modal(cx))
                .filter(|dialog: &Entity<SmartOperationDialog>| {
                    Some(dialog.entity_id()) != previous
                });
            dialog.is_some()
        })
        .await;
    dialog.expect("the dialog is open")
}

fn choose(fixture: &mut GitFixture, dialog: &Entity<SmartOperationDialog>, choice: SmartChoice) {
    dialog.update(&mut fixture.cx, |dialog, cx| dialog.choose(choice, cx));
    fixture.cx.run_until_parked();
}

async fn reported(fixture: &mut GitFixture, report: &str) {
    fixture
        .wait_for(report, |fixture| fixture.reported(report))
        .await;
}

async fn force_checkout(fixture: &mut GitFixture, report: &str) {
    let dialog = dialog(fixture, None).await;
    choose(fixture, &dialog, SmartChoice::Force);
    reported(fixture, report).await;
}

async fn assert_unlisted_changes_kept(root: &Path) {
    assert_eq!(read_file(root.join("other.txt")), "keep me");
    assert_eq!(read_file(root.join("staged.txt")), "keep me staged");
    assert_eq!(read_file(root.join("added.txt")), "keep me too");
    assert!(!root.join("deleted.txt").exists());
}

async fn assert_nothing_switched(root: &Path) {
    assert_eq!(
        git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "main"
    );
    assert_eq!(read_file(root.join(COLLIDING)), "discard me");
    assert_eq!(git(root, &["stash", "list"]).await, "");
    assert_unlisted_changes_kept(root).await;
}

/// Only the file the dialog named may lose its changes.
async fn assert_only_listed_changes_discarded(root: &Path, head: &str) {
    assert_eq!(
        git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        head
    );
    assert_eq!(
        git(root, &["rev-parse", "HEAD"]).await,
        git(root, &["rev-parse", "topic"]).await
    );
    assert_eq!(read_file(root.join(COLLIDING)), "topic");
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).await,
        "added.txt\nstaged.txt"
    );
    assert_eq!(git(root, &["stash", "list"]).await, "");
    assert_unlisted_changes_kept(root).await;
}

#[gpui::test]
async fn force_checkout_of_a_branch_keeps_the_changes_it_did_not_list(cx: &mut TestAppContext) {
    let (mut fixture, root) = dirty_repository(cx).await;
    fixture.start(|context, window, cx| checkout(context, RefTarget::local("topic"), window, cx));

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
    fixture.start(|context, window, cx| create_branch_from(context, request, window, cx, None));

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

#[gpui::test]
async fn a_force_checkout_that_fails_gives_the_listed_changes_back(cx: &mut TestAppContext) {
    let (mut fixture, root) = dirty_repository(cx).await;
    fixture.start(|context, window, cx| checkout(context, RefTarget::local("topic"), window, cx));
    let shown = dialog(&mut fixture, None).await;
    write(&root, "topic-only.txt", "untracked");

    choose(&mut fixture, &shown, SmartChoice::Force);
    reported(&mut fixture, "Untracked Files Prevent Checkout").await;

    assert_nothing_switched(&root).await;
    assert_eq!(read_file(root.join("topic-only.txt")), "untracked");
}

#[gpui::test]
async fn a_change_made_while_the_dialog_is_open_is_asked_about_again(cx: &mut TestAppContext) {
    let (mut fixture, root) = dirty_repository(cx).await;
    fixture.start(|context, window, cx| checkout(context, RefTarget::local("topic"), window, cx));
    let shown = dialog(&mut fixture, None).await;
    write(&root, "later.txt", "typed meanwhile");

    choose(&mut fixture, &shown, SmartChoice::Force);
    let asked_again = dialog(&mut fixture, Some(shown.entity_id())).await;
    choose(&mut fixture, &asked_again, SmartChoice::Cancel);
    assert_eq!(read_file(root.join("later.txt")), "typed meanwhile");
    assert_nothing_switched(&root).await;
}

#[gpui::test]
async fn a_failing_post_checkout_hook_does_not_bring_the_old_content_onto_the_new_branch(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt as _;

    let (mut fixture, root) = dirty_repository(cx).await;
    git(&root, &["config", "core.hooksPath", ".git/hooks"]).await;
    let hooks = root.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("the hooks directory is created");
    write(
        &hooks,
        "post-checkout",
        "#!/bin/sh\necho hook failed >&2\nexit 1\n",
    );
    std::fs::set_permissions(
        hooks.join("post-checkout"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("the hook is executable");
    fixture.start(|context, window, cx| checkout(context, RefTarget::local("topic"), window, cx));

    force_checkout(&mut fixture, "Could not checkout topic").await;

    assert_only_listed_changes_discarded(&root, "topic").await;
}
