use std::path::{Path, PathBuf};

use gpui::{AnyWindowHandle, Entity, Modifiers, TestAppContext};
use merge_diff::Side;
use project::git_store::Repository;
use serde_json::json;
use util::test::TempTree;
use workspace::ModalView;

use super::compare_view::{CompareSide, CompareView};
use super::delete_dialogs::DeleteRemoteBranchDialog;
use super::integrate::UpdateMethod;
use super::ongoing::{OngoingOperationAction, run_ongoing_action};
use super::operation_tests::{
    GitFixture, commit_file, configure_identity, git, initialize_repository, read_file,
    real_git_directory,
};
use super::push_dialog::PushDialog;
use super::smart_operation::{SmartChoice, SmartOperationDialog};
use super::update_dialog::FixTrackedBranchDialog;
use super::{BranchContext, checkout, integrate, manage};
use crate::branch_refs::RefTarget;
use crate::branches_popup::ref_menu::{MenuAction, run_menu_action};
use crate::merge_tool::conflicts_dialog::test_driver::{OpenConflictsDialog, find_open_dialog};

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_OTHER: &str = "uno\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const LAST_LINE_CHANGED: &str = "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";
const BOTH_ENDS_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";

struct Sandbox {
    directory: TempTree,
    root: PathBuf,
}

struct RemoteSandbox {
    directory: TempTree,
    root: PathBuf,
    origin: PathBuf,
    other: PathBuf,
}

fn canonical(directory: &TempTree) -> PathBuf {
    directory
        .path()
        .canonicalize()
        .expect("the directory exists")
}

fn write(directory: &Path, name: &str, content: &str) {
    std::fs::write(directory.join(name), content).expect("the file is written");
}

async fn commit_content(directory: &Path, name: &str, content: &str, message: &str) {
    write(directory, name, content);
    git(directory, &["add", name]).await;
    git(directory, &["commit", "-q", "-m", message]).await;
}

async fn sandbox(cx: &mut TestAppContext) -> Sandbox {
    let directory = real_git_directory(cx, json!({}));
    let root = canonical(&directory).join("project");
    initialize_repository(&root).await;
    commit_content(&root, "file.txt", BASE, "base").await;
    Sandbox { directory, root }
}

async fn remote_sandbox(cx: &mut TestAppContext) -> RemoteSandbox {
    let directory = real_git_directory(cx, json!({}));
    let base = canonical(&directory);
    let other = base.join("other");
    let origin = base.join("origin.git");
    let root = base.join("project");
    initialize_repository(&other).await;
    commit_content(&other, "file.txt", BASE, "base").await;
    git(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]).await;
    git(&other, &["remote", "add", "origin", "../origin.git"]).await;
    git(&other, &["push", "-q", "-u", "origin", "main"]).await;
    git(&base, &["clone", "-q", "origin.git", "project"]).await;
    configure_identity(&root).await;
    RemoteSandbox {
        directory,
        root,
        origin,
        other,
    }
}

async fn publish_branch(sandbox: &RemoteSandbox, branch: &str, file: &str) {
    git(&sandbox.other, &["switch", "-q", "-c", branch]).await;
    commit_file(&sandbox.other, file, file).await;
    git(&sandbox.other, &["push", "-q", "-u", "origin", branch]).await;
    git(&sandbox.other, &["switch", "-q", "main"]).await;
    git(&sandbox.root, &["fetch", "-q", "origin"]).await;
}

async fn advance_remote(sandbox: &RemoteSandbox, branch: &str, file: &str) {
    git(&sandbox.other, &["switch", "-q", branch]).await;
    commit_file(&sandbox.other, file, file).await;
    git(&sandbox.other, &["push", "-q", "origin", branch]).await;
    git(&sandbox.other, &["switch", "-q", "main"]).await;
}

async fn tip(directory: &Path, revision: &str) -> String {
    git(directory, &["rev-parse", revision]).await
}

async fn current(directory: &Path) -> String {
    git(directory, &["rev-parse", "--abbrev-ref", "HEAD"]).await
}

async fn refs(directory: &Path, pattern: &str) -> String {
    git(directory, &["for-each-ref", "--format=%(refname)", pattern]).await
}

async fn upstream(directory: &Path, branch: &str) -> String {
    let reference = format!("refs/heads/{branch}");
    git(
        directory,
        &["for-each-ref", "--format=%(upstream)", &reference],
    )
    .await
}

async fn stashes(directory: &Path) -> String {
    git(directory, &["stash", "list"]).await
}

async fn parent_count(directory: &Path, revision: &str) -> usize {
    git(directory, &["rev-list", "--parents", "-n", "1", revision])
        .await
        .split_whitespace()
        .count()
        - 1
}

async fn start_conflicting_merge(directory: &Path) {
    git(directory, &["switch", "-q", "-c", "conflicting"]).await;
    commit_content(directory, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(directory, &["switch", "-q", "main"]).await;
    commit_content(directory, "file.txt", FIRST_LINE_OTHER, "ours").await;
    let output = util::command::new_command("git")
        .args(["merge", "conflicting"])
        .current_dir(directory)
        .output()
        .await
        .expect("git runs");
    assert!(!output.status.success(), "the merge was meant to conflict");
}

fn menu(fixture: &mut GitFixture, action: MenuAction, target: RefTarget) {
    fixture.start(move |context, window, cx| run_menu_action(action, context, target, window, cx));
    fixture.cx.run_until_parked();
}

async fn reported(fixture: &mut GitFixture, text: &str) {
    fixture
        .wait_for(text, |fixture| fixture.reported(text))
        .await;
}

async fn asked(fixture: &mut GitFixture) {
    fixture
        .wait_for("a question", |fixture| fixture.cx.has_pending_prompt())
        .await;
}

/// Waits for the git commands that were started so far, so that a test can see that none of them
/// did something it shouldn't.
async fn git_jobs_finished(fixture: &mut GitFixture) {
    let barrier = fixture
        .context
        .repository
        .update(&mut fixture.cx, |repository, _| repository.barrier());
    barrier.await.expect("the repository is open");
    fixture.cx.run_until_parked();
}

async fn answer(fixture: &mut GitFixture, button: &str) {
    asked(fixture).await;
    fixture.cx.simulate_prompt_answer(button);
    fixture.cx.run_until_parked();
}

async fn modal<V: ModalView + 'static>(fixture: &mut GitFixture) -> Entity<V> {
    let mut found = None;
    fixture
        .wait_for("the dialog", |fixture| {
            found = fixture
                .workspace
                .read_with(&fixture.cx, |workspace, cx| workspace.active_modal::<V>(cx));
            found.is_some()
        })
        .await;
    found.expect("the dialog is open")
}

fn has_modal(fixture: &mut GitFixture) -> bool {
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            workspace.has_active_modal(window, cx)
        })
}

fn type_and_confirm(fixture: &mut GitFixture, text: &str) {
    fixture.cx.simulate_input(text);
    fixture.cx.dispatch_action(menu::Confirm);
    fixture.cx.run_until_parked();
}

fn click(fixture: &mut GitFixture, selector: &'static str) {
    let bounds = fixture
        .cx
        .debug_bounds(selector)
        .expect("the control is rendered");
    fixture
        .cx
        .simulate_click(bounds.center(), Modifiers::default());
    fixture.cx.run_until_parked();
}

fn open_conflicts(fixture: &mut GitFixture) -> Option<OpenConflictsDialog> {
    let dialog = find_open_dialog(&mut fixture.cx)?;
    let window: AnyWindowHandle = dialog.window.into();
    fixture
        .cx
        .update(|_, cx| cx.windows().contains(&window))
        .then_some(dialog)
}

async fn close_conflicts(fixture: &mut GitFixture) {
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    fixture
        .wait_for(
            "the conflicts dialog to close",
            |fixture| match open_conflicts(fixture) {
                Some(mut dialog) => {
                    dialog.close();
                    false
                }
                None => true,
            },
        )
        .await;
}

async fn accept_every_conflict(fixture: &mut GitFixture, side: Side) {
    fixture
        .wait_for("the conflicts to be accepted", |fixture| {
            let Some(mut dialog) = open_conflicts(fixture) else {
                return false;
            };
            if dialog.unresolved_files().is_empty() && !dialog.resolved_files().is_empty() {
                return true;
            }
            dialog.accept(side);
            false
        })
        .await;
}

async fn push_dialog_ready(fixture: &mut GitFixture, branch: &'static str) -> Entity<PushDialog> {
    menu(fixture, MenuAction::Push, RefTarget::local(branch));
    let dialog = modal::<PushDialog>(fixture).await;
    fixture
        .wait_for("the outgoing commits", |fixture| {
            dialog.read_with(&fixture.cx, |dialog, _| {
                dialog.outgoing_subjects().is_some()
            })
        })
        .await;
    dialog
}

fn submit_push(fixture: &mut GitFixture, dialog: &Entity<PushDialog>) {
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture.cx.run_until_parked();
}

async fn repository_named(fixture: &mut GitFixture, root: PathBuf) -> Entity<Repository> {
    let project = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.project().clone());
    project
        .update(&mut fixture.cx, |project, cx| {
            project.find_or_create_worktree(&root, true, cx)
        })
        .await
        .expect("the second worktree is added");
    let mut found = None;
    fixture
        .wait_for("the second repository", |fixture| {
            found = project.read_with(&fixture.cx, |project, cx| {
                project
                    .repositories(cx)
                    .values()
                    .find(|repository| {
                        let repository = repository.read(cx);
                        repository.work_directory_abs_path.as_ref() == root.as_path()
                            && !repository.branch_list.is_empty()
                    })
                    .cloned()
            });
            found.is_some()
        })
        .await;
    found.expect("the repository is loaded")
}

#[gpui::test]
async fn checking_out_a_local_branch_switches_head_to_it(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&root).await, "topic");
    assert!(root.join("topic.txt").exists());
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn checkout_carries_a_change_that_does_not_collide_without_asking(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic").await;

    assert!(!has_modal(&mut fixture));
    assert_eq!(current(&root).await, "topic");
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

async fn colliding_checkout(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "topic edit").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    (fixture, root)
}

#[gpui::test]
async fn smart_checkout_carries_colliding_changes_onto_the_target_branch(cx: &mut TestAppContext) {
    let (mut fixture, root) = colliding_checkout(cx).await;
    modal::<SmartOperationDialog>(&mut fixture).await;

    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn force_checkout_discards_the_colliding_change(cx: &mut TestAppContext) {
    let (mut fixture, root) = colliding_checkout(cx).await;
    let dialog = modal::<SmartOperationDialog>(&mut fixture).await;

    dialog.update(&mut fixture.cx, |dialog, cx| {
        dialog.choose(SmartChoice::Force, cx)
    });
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn declining_a_colliding_checkout_leaves_branch_and_change_alone(cx: &mut TestAppContext) {
    let (mut fixture, root) = colliding_checkout(cx).await;
    modal::<SmartOperationDialog>(&mut fixture).await;

    fixture.cx.dispatch_action(menu::Cancel);
    fixture.cx.run_until_parked();

    assert_eq!(current(&root).await, "main");
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn checkout_keeps_an_untracked_file_the_target_branch_tracks(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "notes.txt", "published").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "notes.txt", "precious");
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Untracked Files Prevent Checkout").await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(read_file(root.join("notes.txt")), "precious");
}

#[gpui::test]
async fn checking_out_a_remote_branch_creates_a_local_branch_tracking_it(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::remote("origin/topic"),
    );
    reported(
        &mut fixture,
        "Checked out new branch topic from origin/topic",
    )
    .await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(upstream(&root, "topic").await, "refs/remotes/origin/topic");
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "origin/topic").await);
}

#[gpui::test]
async fn checking_out_a_remote_branch_fast_forwards_its_stale_local_twin(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["branch", "-q", "--track", "topic", "origin/topic"],
    )
    .await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    git(&sandbox.root, &["fetch", "-q", "origin"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::remote("origin/topic"),
    );
    reported(
        &mut fixture,
        "Checked out new branch topic from origin/topic",
    )
    .await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "origin/topic").await);
}

async fn diverged_remote_checkout(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["switch", "-q", "-c", "topic", "--track", "origin/topic"],
    )
    .await;
    commit_file(&sandbox.root, "mine.txt", "mine").await;
    git(&sandbox.root, &["switch", "-q", "main"]).await;
    advance_remote(&sandbox, "topic", "theirs.txt").await;
    git(&sandbox.root, &["fetch", "-q", "origin"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::remote("origin/topic"),
    );
    (fixture, root)
}

#[gpui::test]
async fn rebasing_onto_the_remote_keeps_the_local_commits_of_the_twin(cx: &mut TestAppContext) {
    let (mut fixture, root) = diverged_remote_checkout(cx).await;

    answer(&mut fixture, "Rebase onto Remote").await;
    reported(
        &mut fixture,
        "Checked out topic and rebased it on origin/topic",
    )
    .await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "origin/topic").await);
    assert!(root.join("mine.txt").exists());
    assert!(root.join("theirs.txt").exists());
}

#[gpui::test]
async fn dropping_local_commits_puts_the_twin_on_the_remote_tip(cx: &mut TestAppContext) {
    let (mut fixture, root) = diverged_remote_checkout(cx).await;

    answer(&mut fixture, "Drop Local Commits").await;
    reported(
        &mut fixture,
        "Checked out new branch topic from origin/topic",
    )
    .await;

    assert_eq!(tip(&root, "HEAD").await, tip(&root, "origin/topic").await);
    assert!(!root.join("mine.txt").exists());
}

#[gpui::test]
async fn a_twin_tracking_another_remote_is_left_alone_and_a_new_name_is_asked(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    let base = canonical(&sandbox.directory);
    git(&base, &["init", "-q", "--bare", "-b", "main", "fork.git"]).await;
    git(&sandbox.root, &["remote", "add", "fork", "../fork.git"]).await;
    git(&sandbox.root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&sandbox.root, "forked.txt", "forked").await;
    git(&sandbox.root, &["push", "-q", "-u", "fork", "topic"]).await;
    git(&sandbox.root, &["switch", "-q", "main"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let twin = tip(&root, "refs/heads/topic").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::remote("origin/topic"),
    );
    type_and_confirm(&mut fixture, "topic-origin");
    reported(
        &mut fixture,
        "Checked out new branch topic-origin from origin/topic",
    )
    .await;

    assert_eq!(current(&root).await, "topic-origin");
    assert_eq!(
        upstream(&root, "topic-origin").await,
        "refs/remotes/origin/topic"
    );
    assert_eq!(tip(&root, "refs/heads/topic").await, twin);
}

#[gpui::test]
async fn checking_out_a_tag_detaches_head_at_the_tagged_commit(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    let tagged = tip(&root, "HEAD").await;
    commit_file(&root, "later.txt", "later").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Checkout, RefTarget::tag("v1"));
    reported(&mut fixture, "Checked out refs/tags/v1").await;

    assert_eq!(current(&root).await, "HEAD");
    assert_eq!(tip(&root, "HEAD").await, tagged);
    assert!(!root.join("later.txt").exists());
}

#[gpui::test]
async fn checking_out_a_typed_revision_detaches_head_at_it(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let first = tip(&root, "HEAD").await;
    commit_file(&root, "later.txt", "later").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::checkout_tag_or_revision);
    fixture.cx.run_until_parked();
    type_and_confirm(&mut fixture, &first);
    reported(&mut fixture, &format!("Checked out {first}")).await;

    assert_eq!(current(&root).await, "HEAD");
    assert_eq!(tip(&root, "HEAD").await, first);
}

#[gpui::test]
async fn an_unknown_revision_moves_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::checkout_tag_or_revision);
    fixture.cx.run_until_parked();
    type_and_confirm(&mut fixture, "nothing-here");
    reported(&mut fixture, "Could not checkout nothing-here").await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, head);
}

async fn linked_worktree_sandbox(cx: &mut TestAppContext) -> (Sandbox, PathBuf) {
    let sandbox = sandbox(cx).await;
    git(&sandbox.root, &["branch", "-q", "topic"]).await;
    git(
        &sandbox.root,
        &["worktree", "add", "-q", "../linked", "topic"],
    )
    .await;
    let linked = canonical(&sandbox.directory).join("linked");
    (sandbox, linked)
}

#[gpui::test]
async fn a_branch_held_by_another_worktree_is_checked_out_only_after_confirming(
    cx: &mut TestAppContext,
) {
    let (Sandbox { directory, root }, linked) = linked_worktree_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    asked(&mut fixture).await;
    assert_eq!(current(&root).await, "main");
    fixture.cx.simulate_prompt_answer("Checkout Anyway");
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(current(&linked).await, "topic");
}

#[gpui::test]
async fn a_branch_held_by_another_worktree_is_not_deleted(cx: &mut TestAppContext) {
    let (Sandbox { directory, root }, linked) = linked_worktree_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::local("topic"));
    reported(&mut fixture, "Branch topic wasn't deleted").await;

    assert_eq!(refs(&root, "refs/heads/topic").await, "refs/heads/topic");
    assert_eq!(current(&linked).await, "topic");
}

#[gpui::test]
async fn renaming_a_branch_held_by_another_worktree_moves_that_worktree_with_it(
    cx: &mut TestAppContext,
) {
    let (Sandbox { directory, root }, linked) = linked_worktree_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Rename, RefTarget::local("topic"));
    type_and_confirm(&mut fixture, "renamed");
    reported(&mut fixture, "Branch topic was renamed to renamed").await;

    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(current(&linked).await, "renamed");
}

#[gpui::test]
async fn checkout_and_update_switches_and_takes_the_incoming_commits(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["branch", "-q", "--track", "topic", "origin/topic"],
    )
    .await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::CheckoutAndUpdate,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Updated topic from origin/topic").await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD").await, tip(&origin, "topic").await);
}

#[gpui::test]
async fn a_remote_with_a_slash_in_its_name_is_checked_out_and_updated_from(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "feature/topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["remote", "rename", "origin", "team/origin"],
    )
    .await;
    advance_remote(&sandbox, "feature/topic", "newer.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::remote("team/origin/feature/topic"),
    );
    reported(
        &mut fixture,
        "Checked out new branch feature/topic from team/origin/feature/topic",
    )
    .await;
    assert_eq!(current(&root).await, "feature/topic");
    assert_ne!(
        tip(&root, "HEAD").await,
        tip(&origin, "feature/topic").await
    );

    menu(
        &mut fixture,
        MenuAction::Update,
        RefTarget::local("feature/topic"),
    );
    reported(
        &mut fixture,
        "Updated feature/topic from team/origin/feature/topic",
    )
    .await;
    assert_eq!(
        tip(&root, "HEAD").await,
        tip(&origin, "feature/topic").await
    );
}

#[gpui::test]
async fn a_new_branch_from_the_current_one_takes_the_uncommitted_change_with_it(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let head = tip(&root, "HEAD").await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::new_branch);
    fixture.cx.run_until_parked();
    type_and_confirm(&mut fixture, "feature");
    reported(&mut fixture, "Checked out new branch feature from HEAD").await;

    assert_eq!(current(&root).await, "feature");
    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
}

async fn branches_ahead_of_main(cx: &mut TestAppContext) -> Sandbox {
    let sandbox = sandbox(cx).await;
    git(&sandbox.root, &["branch", "-q", "old"]).await;
    git(&sandbox.root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&sandbox.root, "topic.txt", "topic").await;
    git(&sandbox.root, &["switch", "-q", "main"]).await;
    sandbox
}

#[gpui::test]
async fn a_new_branch_without_checkout_starts_at_the_chosen_branch_and_keeps_head(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("topic"),
    );
    fixture.cx.simulate_input("copy");
    click(&mut fixture, "NEW_BRANCH_CHECKOUT");
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Branch copy was created").await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "copy").await, tip(&root, "topic").await);
}

#[gpui::test]
async fn overwriting_without_checkout_moves_the_branch_and_keeps_head(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("topic"),
    );
    fixture.cx.simulate_input("old");
    fixture.cx.run_until_parked();
    click(&mut fixture, "NEW_BRANCH_OVERWRITE");
    click(&mut fixture, "NEW_BRANCH_CHECKOUT");
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Branch old was created").await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "old").await, tip(&root, "topic").await);
}

#[gpui::test]
async fn a_taken_name_without_overwrite_changes_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let old = tip(&root, "old").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("topic"),
    );
    type_and_confirm(&mut fixture, "old");

    assert!(has_modal(&mut fixture), "the dialog accepted a taken name");
    assert_eq!(tip(&root, "old").await, old);
    assert_eq!(current(&root).await, "main");
}

async fn overwrite_a_branch_with_own_commits(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "old"]).await;
    commit_file(&root, "own.txt", "own").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "later.txt", "later").await;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("main"),
    );
    fixture.cx.simulate_input("old");
    fixture.cx.run_until_parked();
    click(&mut fixture, "NEW_BRANCH_OVERWRITE");
    fixture.cx.dispatch_action(menu::Confirm);
    fixture.cx.run_until_parked();
    (fixture, root)
}

#[gpui::test]
async fn overwriting_a_branch_can_drop_its_own_commits_after_asking(cx: &mut TestAppContext) {
    let (mut fixture, root) = overwrite_a_branch_with_own_commits(cx).await;

    answer(&mut fixture, "Drop Local Commits").await;
    reported(&mut fixture, "Checked out new branch old from main").await;

    assert_eq!(current(&root).await, "old");
    assert_eq!(tip(&root, "old").await, tip(&root, "main").await);
}

#[gpui::test]
async fn overwriting_a_branch_can_rebase_its_own_commits_instead(cx: &mut TestAppContext) {
    let (mut fixture, root) = overwrite_a_branch_with_own_commits(cx).await;

    answer(&mut fixture, "Rebase onto Remote").await;
    reported(&mut fixture, "Checked out old and rebased it on main").await;

    assert_eq!(current(&root).await, "old");
    assert_eq!(tip(&root, "old~1").await, tip(&root, "main").await);
    assert!(root.join("own.txt").exists());
}

#[gpui::test]
async fn cancelling_the_overwrite_question_keeps_the_branch(cx: &mut TestAppContext) {
    let (mut fixture, root) = overwrite_a_branch_with_own_commits(cx).await;
    let old = tip(&root, "old").await;

    answer(&mut fixture, "Cancel").await;
    git_jobs_finished(&mut fixture).await;

    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "old").await, old);
}

#[gpui::test]
async fn a_new_branch_from_a_remote_branch_does_not_track_it(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::remote("origin/topic"),
    );
    fixture.cx.dispatch_action(menu::Confirm);
    reported(
        &mut fixture,
        "Checked out new branch topic from origin/topic",
    )
    .await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(upstream(&root, "topic").await, "");
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "origin/topic").await);
}

#[gpui::test]
async fn typed_spaces_become_dashes_in_the_created_branch(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::new_branch);
    fixture.cx.run_until_parked();
    type_and_confirm(&mut fixture, "my new branch");
    reported(
        &mut fixture,
        "Checked out new branch my-new-branch from HEAD",
    )
    .await;

    assert_eq!(current(&root).await, "my-new-branch");
}

#[gpui::test]
async fn a_name_of_a_remote_branch_is_refused_for_a_new_branch(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory, root, ..
    } = remote_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::new_branch);
    fixture.cx.run_until_parked();
    type_and_confirm(&mut fixture, "origin/main");

    assert!(has_modal(&mut fixture));
    assert_eq!(refs(&root, "refs/heads/origin").await, "");
    assert_eq!(current(&root).await, "main");
}

async fn tracked_topic(cx: &mut TestAppContext) -> RemoteSandbox {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["branch", "-q", "--track", "topic", "origin/topic"],
    )
    .await;
    sandbox
}

#[gpui::test]
async fn renaming_keeps_the_upstream_by_default(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory, root, ..
    } = tracked_topic(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Rename, RefTarget::local("topic"));
    type_and_confirm(&mut fixture, "renamed");
    reported(&mut fixture, "Branch topic was renamed to renamed").await;

    assert_eq!(
        upstream(&root, "renamed").await,
        "refs/remotes/origin/topic"
    );
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
}

#[gpui::test]
async fn renaming_can_unset_the_upstream(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory, root, ..
    } = tracked_topic(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Rename, RefTarget::local("topic"));
    fixture.cx.simulate_input("renamed");
    click(&mut fixture, "RENAME_UNSET_UPSTREAM");
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Branch topic was renamed to renamed").await;

    assert_eq!(upstream(&root, "renamed").await, "");
}

#[gpui::test]
async fn renaming_the_current_branch_keeps_head_on_it(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Rename, RefTarget::local("main"));
    type_and_confirm(&mut fixture, "trunk");
    reported(&mut fixture, "Branch main was renamed to trunk").await;

    assert_eq!(current(&root).await, "trunk");
    assert_eq!(tip(&root, "HEAD").await, head);
}

#[gpui::test]
async fn renaming_onto_an_existing_branch_is_refused(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let topic = tip(&root, "topic").await;
    let old = tip(&root, "old").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Rename, RefTarget::local("old"));
    type_and_confirm(&mut fixture, "topic");

    assert!(has_modal(&mut fixture));
    assert_eq!(tip(&root, "topic").await, topic);
    assert_eq!(tip(&root, "old").await, old);
}

#[gpui::test]
async fn restoring_a_deleted_merged_branch_brings_back_its_tip_and_upstream(
    cx: &mut TestAppContext,
) {
    let sandbox = tracked_topic(cx).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let topic = tip(&root, "topic").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::local("topic"));
    reported(&mut fixture, "Deleted Branch: topic").await;
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    fixture.click_action("Deleted Branch: topic", "Restore");
    fixture
        .wait_for("the upstream to return", |_| {
            std::fs::read_to_string(root.join(".git/config"))
                .is_ok_and(|config| config.contains("[branch \"topic\"]"))
        })
        .await;

    assert_eq!(tip(&root, "topic").await, topic);
    assert_eq!(upstream(&root, "topic").await, "refs/remotes/origin/topic");
}

#[gpui::test]
async fn restoring_a_deleted_unmerged_branch_recovers_its_commits(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let topic = tip(&root, "topic").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::local("topic"));
    let message = "Deleted Branch: topic\nUnmerged commits were discarded";
    reported(&mut fixture, message).await;
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    fixture.click_action(message, "Restore");
    fixture
        .wait_for("the branch to return", |_| {
            root.join(".git/refs/heads/topic").exists()
        })
        .await;

    assert_eq!(tip(&root, "topic").await, topic);
}

#[gpui::test]
async fn the_checked_out_branch_is_never_deleted(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::local("main"));
    reported(&mut fixture, "Cannot Delete Branch").await;

    assert_eq!(refs(&root, "refs/heads/main").await, "refs/heads/main");
}

async fn delete_remote_topic(
    cx: &mut TestAppContext,
    with_local: bool,
) -> (GitFixture, PathBuf, PathBuf) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = tracked_topic(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::Delete,
        RefTarget::remote("origin/topic"),
    );
    let dialog = modal::<DeleteRemoteBranchDialog>(&mut fixture).await;
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.set_delete_tracking_branches(with_local);
        dialog.submit(window, cx);
    });
    reported(&mut fixture, "Deleted remote branch origin/topic").await;
    (fixture, root, origin)
}

#[gpui::test]
async fn deleting_a_remote_branch_keeps_the_local_one_and_marks_its_upstream_gone(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, origin) = delete_remote_topic(cx, false).await;

    fixture
        .wait_for("the popup data to show a gone upstream", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| {
                    repository.branch_list.iter().any(|branch| {
                        branch.name() == "topic"
                            && branch
                                .upstream
                                .as_ref()
                                .is_some_and(|upstream| upstream.tracking.is_gone())
                    })
                })
        })
        .await;

    assert_eq!(refs(&origin, "refs/heads/topic").await, "");
    assert_eq!(refs(&root, "refs/remotes/origin/topic").await, "");
    assert_eq!(refs(&root, "refs/heads/topic").await, "refs/heads/topic");
}

#[gpui::test]
async fn deleting_a_remote_branch_can_delete_its_tracking_branch(cx: &mut TestAppContext) {
    let (_fixture, root, origin) = delete_remote_topic(cx, true).await;

    assert_eq!(refs(&origin, "refs/heads/topic").await, "");
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
}

#[gpui::test]
async fn unpushed_commits_discarded_with_a_tracking_branch_can_be_restored(
    cx: &mut TestAppContext,
) {
    let RemoteSandbox {
        directory, root, ..
    } = tracked_topic(cx).await;
    git(&root, &["switch", "-q", "topic"]).await;
    commit_content(&root, "unpushed.txt", "unpushed", "unpushed").await;
    let unpushed = tip(&root, "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Delete,
        RefTarget::remote("origin/topic"),
    );
    let dialog = modal::<DeleteRemoteBranchDialog>(&mut fixture).await;
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.set_delete_tracking_branches(true);
        dialog.submit(window, cx);
    });
    let message = "Deleted Branch: topic\nUnmerged commits were discarded";
    reported(&mut fixture, message).await;
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    fixture.click_action(message, "Restore");
    fixture
        .wait_for("the branch to return", |_| {
            root.join(".git/refs/heads/topic").exists()
        })
        .await;

    assert_eq!(tip(&root, "topic").await, unpushed);
}

#[gpui::test]
async fn deleting_a_branch_of_a_remote_with_a_slash_in_its_name_deletes_it_there(
    cx: &mut TestAppContext,
) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = tracked_topic(cx).await;
    git(&root, &["remote", "rename", "origin", "team/fork"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Delete,
        RefTarget::remote("team/fork/topic"),
    );
    let dialog = modal::<DeleteRemoteBranchDialog>(&mut fixture).await;
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx);
    });
    reported(&mut fixture, "Deleted remote branch team/fork/topic").await;

    assert_eq!(refs(&origin, "refs/heads/topic").await, "");
}

#[gpui::test]
async fn pushing_a_tag_sends_the_annotated_tag_to_the_chosen_remote(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = remote_sandbox(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::PushTag {
            remote: "origin".into(),
        },
        RefTarget::tag("v1"),
    );
    reported(&mut fixture, "Pushed tag v1 to origin").await;

    assert_eq!(
        tip(&origin, "refs/tags/v1").await,
        tip(&root, "refs/tags/v1").await
    );
}

#[gpui::test]
async fn deleting_a_tag_stays_local_until_the_remote_deletion_is_chosen(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = remote_sandbox(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    git(&root, &["push", "-q", "origin", "refs/tags/v1"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::tag("v1"));
    reported(&mut fixture, "Deleted Tag: v1").await;
    assert_eq!(refs(&root, "refs/tags/v1").await, "");
    assert_eq!(refs(&origin, "refs/tags/v1").await, "refs/tags/v1");

    fixture.click_action("Deleted Tag: v1", "Delete on Remote");
    reported(&mut fixture, "Deleted Tag on Remote: v1").await;

    assert_eq!(refs(&origin, "refs/tags/v1").await, "");
}

async fn diverged_main(cx: &mut TestAppContext) -> RemoteSandbox {
    let sandbox = remote_sandbox(cx).await;
    commit_file(&sandbox.root, "local.txt", "local").await;
    advance_remote(&sandbox, "main", "remote.txt").await;
    sandbox
}

async fn update_current(fixture: &mut GitFixture, method: UpdateMethod) {
    fixture.start(move |context, window, cx| {
        integrate::update_current_branch(context, method, window, cx)
    });
    fixture.cx.run_until_parked();
}

#[gpui::test]
async fn updating_by_merge_joins_both_histories(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = diverged_main(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(tip(&root, "HEAD^2").await, tip(&origin, "main").await);
    assert!(root.join("local.txt").exists());
    assert!(root.join("remote.txt").exists());
}

#[gpui::test]
async fn updating_by_rebase_replays_the_local_commit_on_the_remote_tip(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = diverged_main(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Rebase).await;
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert_eq!(tip(&root, "HEAD~1").await, tip(&origin, "main").await);
    assert!(root.join("local.txt").exists());
}

async fn update_with_staged_work(
    cx: &mut TestAppContext,
    method: UpdateMethod,
) -> (GitFixture, PathBuf) {
    let RemoteSandbox {
        directory, root, ..
    } = diverged_main(cx).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    git(&root, &["add", "file.txt"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    update_current(&mut fixture, method).await;
    reported(&mut fixture, "Updated main from origin/main").await;
    (fixture, root)
}

#[gpui::test]
async fn updating_by_merge_keeps_staged_work(cx: &mut TestAppContext) {
    let (_fixture, root) = update_with_staged_work(cx, UpdateMethod::Merge).await;

    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(
        git(&root, &["diff", "--cached", "--name-only"]).await,
        "file.txt"
    );
    assert!(root.join("remote.txt").exists());
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn updating_by_rebase_keeps_staged_work(cx: &mut TestAppContext) {
    let (_fixture, root) = update_with_staged_work(cx, UpdateMethod::Rebase).await;

    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(
        git(&root, &["diff", "--cached", "--name-only"]).await,
        "file.txt"
    );
    assert!(root.join("remote.txt").exists());
    assert_eq!(stashes(&root).await, "");
}

async fn partly_staged_work(root: &Path) -> String {
    write(root, "file.txt", FIRST_LINE_CHANGED);
    git(root, &["add", "file.txt"]).await;
    write(root, "file.txt", BOTH_ENDS_CHANGED);
    write(root, "new.txt", "new\n");
    git(root, &["add", "new.txt"]).await;
    git(root, &["rm", "-q", "local.txt"]).await;
    write(root, "untracked.txt", "untracked\n");
    git(root, &["status", "--porcelain"]).await
}

#[gpui::test]
async fn an_update_gives_back_what_was_staged_as_staged(cx: &mut TestAppContext) {
    for method in [UpdateMethod::Merge, UpdateMethod::Rebase] {
        let RemoteSandbox {
            directory, root, ..
        } = diverged_main(cx).await;
        let status = partly_staged_work(&root).await;
        let mut fixture = GitFixture::open(cx, directory).await;

        update_current(&mut fixture, method).await;
        reported(&mut fixture, "Updated main from origin/main").await;

        assert_eq!(
            git(&root, &["status", "--porcelain"]).await,
            status,
            "{method:?}"
        );
        assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
        assert_eq!(
            git(&root, &["show", ":file.txt"]).await,
            FIRST_LINE_CHANGED.trim()
        );
        assert_eq!(stashes(&root).await, "");
    }
}

#[gpui::test]
async fn work_whose_staged_part_no_longer_applies_is_restored_with_a_warning(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    commit_content(&sandbox.other, "file.txt", FIRST_LINE_OTHER, "theirs").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    write(&root, "file.txt", FIRST_LINE_CHANGED);
    git(&root, &["add", "file.txt"]).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    reported(&mut fixture, "Staged changes were not restored").await;

    assert_eq!(
        read_file(root.join("file.txt")),
        LAST_LINE_CHANGED.replace("one", "uno")
    );
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn a_rejected_push_is_not_repeated_after_resolved_conflicts(cx: &mut TestAppContext) {
    for button in ["Merge", "Rebase"] {
        let sandbox = remote_sandbox(cx).await;
        commit_content(&sandbox.root, "file.txt", FIRST_LINE_OTHER, "ours").await;
        commit_content(&sandbox.other, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
        git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
        let RemoteSandbox {
            directory,
            root,
            origin,
            ..
        } = sandbox;
        let remote_tip = tip(&origin, "main").await;
        let mut fixture = GitFixture::open(cx, directory).await;

        let dialog = push_dialog_ready(&mut fixture, "main").await;
        submit_push(&mut fixture, &dialog);
        answer(&mut fixture, button).await;
        accept_every_conflict(&mut fixture, Side::Left).await;
        close_conflicts(&mut fixture).await;
        reported(&mut fixture, "Updated main from origin/main").await;
        reported(&mut fixture, "Push rejected").await;

        assert_eq!(tip(&origin, "main").await, remote_tip, "{button}");
        assert_eq!(
            git(&root, &["rev-list", "--count", "HEAD..origin/main"]).await,
            "0"
        );
    }
}

async fn pull_unfetched_topic_into_main(
    cx: &mut TestAppContext,
    action: MenuAction,
) -> (GitFixture, PathBuf, PathBuf) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    commit_file(&sandbox.root, "local.txt", "local").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(&mut fixture, action, RefTarget::remote("origin/topic"));
    reported(&mut fixture, "Updated main from origin/topic").await;
    (fixture, root, origin)
}

#[gpui::test]
async fn pulling_with_merge_takes_the_latest_commits_of_the_chosen_remote_branch(
    cx: &mut TestAppContext,
) {
    let (_fixture, root, origin) =
        pull_unfetched_topic_into_main(cx, MenuAction::PullUsingMerge).await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(tip(&root, "HEAD^2").await, tip(&origin, "topic").await);
    assert_eq!(current(&root).await, "main");
}

#[gpui::test]
async fn pulling_with_rebase_replays_local_commits_on_the_chosen_remote_branch(
    cx: &mut TestAppContext,
) {
    let (_fixture, root, origin) =
        pull_unfetched_topic_into_main(cx, MenuAction::PullUsingRebase).await;

    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert_eq!(tip(&root, "HEAD~1").await, tip(&origin, "topic").await);
    assert_eq!(current(&root).await, "main");
}

#[gpui::test]
async fn a_branch_can_be_updated_right_after_it_was_checked_out(cx: &mut TestAppContext) {
    let sandbox = tracked_topic(cx).await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    // The repository is scanned only after the checkout has finished.
    let checkout = fixture
        .context
        .repository
        .update(&mut fixture.cx, |repository, _| {
            repository.change_branch("topic".to_string())
        });
    checkout
        .await
        .expect("the checkout runs")
        .expect("the branch is checked out");
    fixture.start(|context, window, cx| {
        integrate::update_branch(context, RefTarget::local("topic"), window, cx)
    });
    reported(&mut fixture, "Updated topic from origin/topic").await;

    assert_eq!(tip(&root, "HEAD").await, tip(&origin, "topic").await);
}

#[gpui::test]
async fn updating_a_branch_that_is_not_checked_out_moves_only_its_ref(cx: &mut TestAppContext) {
    let sandbox = tracked_topic(cx).await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Update, RefTarget::local("topic"));
    reported(&mut fixture, "Fetched 1 targets").await;

    assert_eq!(tip(&root, "topic").await, tip(&origin, "topic").await);
    assert_eq!(current(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
}

#[gpui::test]
async fn updating_selected_branches_fast_forwards_each_of_them(cx: &mut TestAppContext) {
    let sandbox = tracked_topic(cx).await;
    publish_branch(&sandbox, "second", "second.txt").await;
    git(
        &sandbox.root,
        &["branch", "-q", "--track", "second", "origin/second"],
    )
    .await;
    advance_remote(&sandbox, "topic", "newer.txt").await;
    advance_remote(&sandbox, "second", "newest.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(|context, window, cx| {
        integrate::update_branches(
            context,
            vec![RefTarget::local("topic"), RefTarget::local("second")],
            window,
            cx,
        )
    });
    reported(&mut fixture, "Fetched 2 targets").await;

    assert_eq!(tip(&root, "topic").await, tip(&origin, "topic").await);
    assert_eq!(tip(&root, "second").await, tip(&origin, "second").await);
}

#[gpui::test]
async fn choosing_a_tracked_branch_sets_the_upstream_and_updates(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    git(&sandbox.root, &["branch", "--unset-upstream", "main"]).await;
    advance_remote(&sandbox, "main", "remote.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    reported(&mut fixture, "main has no tracked branch").await;
    fixture.click_action("main has no tracked branch", "Choose upstream branch");
    let dialog = modal::<FixTrackedBranchDialog>(&mut fixture).await;
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.set_as_tracked(true);
        dialog.submit(window, cx);
    });
    reported(&mut fixture, "Updated main from origin/main").await;

    assert_eq!(upstream(&root, "main").await, "refs/remotes/origin/main");
    assert_eq!(tip(&root, "HEAD").await, tip(&origin, "main").await);
}

#[gpui::test]
async fn aborting_a_conflicted_update_gives_the_stashed_work_back(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    commit_content(&sandbox.other, "notes.txt", "notes\n", "notes").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    git(&sandbox.root, &["pull", "-q"]).await;
    commit_content(&sandbox.root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    commit_content(&sandbox.other, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&sandbox.other, &["push", "-q", "origin", "main"]).await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    write(&root, "notes.txt", "work in progress\n");
    git(&root, &["add", "notes.txt"]).await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Local changes were not restored").await;
    assert!(root.join(".git/MERGE_HEAD").exists());
    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Merge abort succeeded").await;

    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(read_file(root.join("notes.txt")), "work in progress\n");
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn merging_a_diverged_branch_creates_a_merge_commit(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    commit_file(&root, "main.txt", "main").await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Merged topic to main").await;

    assert_eq!(tip(&root, "HEAD^1").await, head);
    assert_eq!(tip(&root, "HEAD^2").await, tip(&root, "topic").await);
}

#[gpui::test]
async fn merging_a_contained_branch_reports_up_to_date_and_moves_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("old"),
    );
    reported(&mut fixture, "Already up to date").await;

    assert_eq!(tip(&root, "HEAD").await, head);
}

async fn conflicted_merge(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    (fixture, root)
}

#[gpui::test]
async fn accepting_theirs_and_finishing_commits_the_merge(cx: &mut TestAppContext) {
    let (mut fixture, root) = conflicted_merge(cx).await;

    accept_every_conflict(&mut fixture, Side::Right).await;
    fixture
        .wait_for(
            "the merge to be committed",
            |fixture| match open_conflicts(fixture) {
                Some(mut dialog) => {
                    dialog.accept_and_finish();
                    false
                }
                None => !root.join(".git/MERGE_HEAD").exists(),
            },
        )
        .await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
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

#[gpui::test]
async fn a_smart_merge_keeps_the_colliding_uncommitted_change(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "topic edit").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Merged topic to main").await;

    assert_eq!(tip(&root, "HEAD").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn checkout_and_rebase_moves_a_local_branch_on_top_of_the_current_one(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    commit_file(&root, "main.txt", "main").await;
    let main = tip(&root, "main").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::CheckoutAndRebase,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic and rebased it on main").await;

    assert_eq!(current(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD~1").await, main);
    assert_eq!(tip(&root, "main").await, main);
}

#[gpui::test]
async fn checkout_and_rebase_of_a_remote_branch_leaves_the_remote_ref_alone(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "feature", "feature.txt").await;
    commit_file(&sandbox.root, "main.txt", "main").await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let published = tip(&root, "origin/feature").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::CheckoutAndRebase,
        RefTarget::remote("origin/feature"),
    );
    reported(&mut fixture, "Checked out feature and rebased it on main").await;

    assert_eq!(current(&root).await, "feature");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "main").await);
    assert_eq!(tip(&root, "origin/feature").await, published);
}

async fn rebase_work_onto_topic(
    cx: &mut TestAppContext,
    conflicting: bool,
) -> (GitFixture, PathBuf) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    if conflicting {
        commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    } else {
        commit_file(&root, "work.txt", "work").await;
    }
    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::RebaseCurrentOnto,
        RefTarget::local("topic"),
    );
    (fixture, root)
}

#[gpui::test]
async fn rebasing_the_current_branch_replays_it_on_the_chosen_one(cx: &mut TestAppContext) {
    let (mut fixture, root) = rebase_work_onto_topic(cx, false).await;

    reported(&mut fixture, "Rebased work on topic").await;

    assert_eq!(current(&root).await, "work");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "topic").await);
}

#[gpui::test]
async fn aborting_a_conflicted_rebase_returns_the_branch_to_where_it_was(cx: &mut TestAppContext) {
    let (mut fixture, root) = rebase_work_onto_topic(cx, true).await;
    let work = tip(&root, "refs/heads/work").await;

    close_conflicts(&mut fixture).await;
    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortRebase, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Abort rebase succeeded").await;

    assert_eq!(current(&root).await, "work");
    assert_eq!(tip(&root, "HEAD").await, work);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

#[gpui::test]
async fn resolving_a_conflicted_rebase_continues_it(cx: &mut TestAppContext) {
    let (mut fixture, root) = rebase_work_onto_topic(cx, true).await;

    accept_every_conflict(&mut fixture, Side::Left).await;
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Rebased work on topic").await;

    assert_eq!(current(&root).await, "work");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

#[gpui::test]
async fn the_first_push_publishes_the_branch_and_sets_its_upstream(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = remote_sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    commit_file(&root, "feature.txt", "feature").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    let dialog = push_dialog_ready(&mut fixture, "feature").await;
    submit_push(&mut fixture, &dialog);
    reported(&mut fixture, "Pushed feature to new branch origin/feature").await;

    assert_eq!(tip(&origin, "feature").await, tip(&root, "feature").await);
    assert_eq!(
        upstream(&root, "feature").await,
        "refs/remotes/origin/feature"
    );
}

#[gpui::test]
async fn a_push_goes_to_a_differently_named_upstream(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    git(
        &root,
        &[
            "switch",
            "-q",
            "-c",
            "local-name",
            "--track",
            "origin/topic",
        ],
    )
    .await;
    commit_file(&root, "more.txt", "more").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    let dialog = push_dialog_ready(&mut fixture, "local-name").await;
    submit_push(&mut fixture, &dialog);
    reported(&mut fixture, "Pushed 1 commit to origin/topic").await;

    assert_eq!(tip(&origin, "topic").await, tip(&root, "HEAD").await);
    assert_eq!(refs(&origin, "refs/heads/local-name").await, "");
}

#[gpui::test]
async fn a_feature_branch_tracking_main_is_published_under_its_own_name(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = remote_sandbox(cx).await;
    git(
        &root,
        &["switch", "-q", "-c", "feature", "--track", "origin/main"],
    )
    .await;
    commit_file(&root, "feature.txt", "feature").await;
    let main = tip(&origin, "main").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    let dialog = push_dialog_ready(&mut fixture, "feature").await;
    submit_push(&mut fixture, &dialog);
    reported(&mut fixture, "Pushed feature to new branch origin/feature").await;

    assert_eq!(tip(&origin, "main").await, main);
    assert_eq!(tip(&origin, "feature").await, tip(&root, "feature").await);
}

#[gpui::test]
async fn a_typed_target_name_receives_the_push_and_becomes_the_upstream(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = remote_sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    commit_file(&root, "feature.txt", "feature").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    let dialog = push_dialog_ready(&mut fixture, "feature").await;
    fixture.cx.dispatch_action(editor::actions::SelectAll);
    fixture.cx.simulate_input("custom");
    fixture.cx.run_until_parked();
    submit_push(&mut fixture, &dialog);
    reported(&mut fixture, "Pushed feature to new branch origin/custom").await;

    assert_eq!(tip(&origin, "custom").await, tip(&root, "feature").await);
    assert_eq!(refs(&origin, "refs/heads/feature").await, "");
    assert_eq!(
        upstream(&root, "feature").await,
        "refs/remotes/origin/custom"
    );
}

async fn rejected_push(cx: &mut TestAppContext, reply: &str) -> (GitFixture, PathBuf, PathBuf) {
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = diverged_main(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    let dialog = push_dialog_ready(&mut fixture, "main").await;
    submit_push(&mut fixture, &dialog);
    answer(&mut fixture, reply).await;
    (fixture, root, origin)
}

async fn remote_to_receive(fixture: &mut GitFixture, root: &Path, origin: &Path) {
    let remote_ref = origin.join("refs/heads/main");
    fixture
        .wait_for("the repeated push", |_| {
            let local = std::fs::read_to_string(root.join(".git/refs/heads/main")).ok();
            local.is_some() && std::fs::read_to_string(&remote_ref).ok() == local
        })
        .await;
}

#[gpui::test]
async fn a_rejected_push_can_merge_the_remote_commits_and_push_again(cx: &mut TestAppContext) {
    let (mut fixture, root, origin) = rejected_push(cx, "Merge").await;

    remote_to_receive(&mut fixture, &root, &origin).await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(tip(&origin, "main").await, tip(&root, "HEAD").await);
}

#[gpui::test]
async fn a_rejected_push_can_rebase_onto_the_remote_commits_and_push_again(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, origin) = rejected_push(cx, "Rebase").await;

    remote_to_receive(&mut fixture, &root, &origin).await;

    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert_eq!(tip(&origin, "main").await, tip(&root, "HEAD").await);
}

#[gpui::test]
async fn cancelling_a_rejected_push_changes_neither_side(cx: &mut TestAppContext) {
    let (mut fixture, root, origin) = rejected_push(cx, "Cancel").await;

    reported(&mut fixture, "Push rejected").await;

    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert!(!root.join("remote.txt").exists());
    assert_ne!(tip(&origin, "main").await, tip(&root, "HEAD").await);
}

async fn force_push_rewritten_topic(
    cx: &mut TestAppContext,
    remote_moved: bool,
) -> (GitFixture, PathBuf, PathBuf) {
    let sandbox = remote_sandbox(cx).await;
    publish_branch(&sandbox, "topic", "topic.txt").await;
    git(
        &sandbox.root,
        &["switch", "-q", "-c", "topic", "--track", "origin/topic"],
    )
    .await;
    git(
        &sandbox.root,
        &["commit", "-q", "--amend", "-m", "rewritten"],
    )
    .await;
    if remote_moved {
        advance_remote(&sandbox, "topic", "theirs.txt").await;
    }
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;
    let dialog = push_dialog_ready(&mut fixture, "topic").await;
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.click_force_push(window, cx)
    });
    fixture.cx.run_until_parked();
    submit_push(&mut fixture, &dialog);
    (fixture, root, origin)
}

#[gpui::test]
async fn force_push_replaces_the_remote_branch_with_the_rewritten_one(cx: &mut TestAppContext) {
    let (mut fixture, root, origin) = force_push_rewritten_topic(cx, false).await;

    reported(&mut fixture, "Force pushed topic to origin/topic").await;

    assert_eq!(tip(&origin, "topic").await, tip(&root, "topic").await);
}

#[gpui::test]
async fn force_push_with_lease_keeps_commits_it_never_saw(cx: &mut TestAppContext) {
    let (mut fixture, root, origin) = force_push_rewritten_topic(cx, true).await;

    reported(&mut fixture, "Push rejected").await;

    assert_ne!(tip(&origin, "topic").await, tip(&root, "topic").await);
    assert_eq!(
        git(&origin, &["log", "-1", "--format=%s", "topic"]).await,
        "theirs.txt"
    );
}

#[gpui::test]
async fn pushing_without_a_remote_keeps_the_dialog_and_does_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(&mut fixture, MenuAction::Push, RefTarget::local("main"));
    let dialog = modal::<PushDialog>(&mut fixture).await;
    fixture
        .wait_for("the dialog to look for remotes", |fixture| {
            dialog.read_with(&fixture.cx, |dialog, _| dialog.found_no_remote())
        })
        .await;
    submit_push(&mut fixture, &dialog);

    assert!(has_modal(&mut fixture));
    assert_eq!(tip(&root, "HEAD").await, head);
}

#[gpui::test]
async fn the_popup_data_shows_nothing_outgoing_after_a_push(cx: &mut TestAppContext) {
    let RemoteSandbox {
        directory, root, ..
    } = remote_sandbox(cx).await;
    commit_file(&root, "local.txt", "local").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    let dialog = push_dialog_ready(&mut fixture, "main").await;
    submit_push(&mut fixture, &dialog);
    reported(&mut fixture, "Pushed 1 commit to origin/main").await;

    fixture
        .wait_for("the branch list to refresh", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| {
                    repository.branch_list.iter().any(|branch| {
                        branch.name() == "main"
                            && branch
                                .tracking_status()
                                .is_some_and(|status| status.ahead == 0 && status.behind == 0)
                    })
                })
        })
        .await;
}

#[gpui::test]
async fn comparing_with_current_lists_each_side_on_its_own(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = branches_ahead_of_main(cx).await;
    commit_file(&root, "main.txt", "main").await;
    let main = tip(&root, "main").await;
    let topic = tip(&root, "topic").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::CompareWithCurrent,
        RefTarget::local("topic"),
    );
    let mut selected = None;
    fixture
        .wait_for("both commit lists", |fixture| {
            let view = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
                workspace.items_of_type::<CompareView>(cx).next()
            });
            let Some(view) = view else {
                return false;
            };
            selected = view.update(&mut fixture.cx, |view, cx| {
                view.select_commit(CompareSide::SelectedOnly, 0, cx);
                view.select_commit(CompareSide::CurrentOnly, 0, cx);
                view.selected_commit(CompareSide::SelectedOnly)
                    .zip(view.selected_commit(CompareSide::CurrentOnly))
                    .map(|(selected, current)| (selected.to_string(), current.to_string()))
            });
            selected.is_some()
        })
        .await;

    assert_eq!(selected, Some((topic, main)));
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

#[gpui::test]
async fn a_repository_without_commits_refuses_a_new_branch(cx: &mut TestAppContext) {
    let directory = real_git_directory(cx, json!({}));
    let root = canonical(&directory).join("project");
    initialize_repository(&root).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(checkout::new_branch);
    reported(
        &mut fixture,
        "Cannot create new branch in empty repository. Make initial commit first",
    )
    .await;

    assert!(!has_modal(&mut fixture));
    assert_eq!(refs(&root, "refs/heads").await, "");
}

async fn detached(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let RemoteSandbox {
        directory, root, ..
    } = remote_sandbox(cx).await;
    git(&root, &["switch", "-q", "--detach"]).await;
    (GitFixture::open(cx, directory).await, root)
}

#[gpui::test]
async fn push_is_refused_on_a_detached_head(cx: &mut TestAppContext) {
    let (mut fixture, _root) = detached(cx).await;

    fixture.start(manage::push_current);
    reported(&mut fixture, "Cannot Push").await;

    assert!(!has_modal(&mut fixture));
}

#[gpui::test]
async fn update_is_refused_on_a_detached_head_and_moves_nothing(cx: &mut TestAppContext) {
    let (mut fixture, root) = detached(cx).await;
    let head = tip(&root, "HEAD").await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    reported(&mut fixture, "Cannot Update: No Current Branch").await;

    assert_eq!(tip(&root, "HEAD").await, head);
}

async fn two_repositories(cx: &mut TestAppContext) -> (GitFixture, PathBuf, PathBuf) {
    let sandbox = branches_ahead_of_main(cx).await;
    let second = canonical(&sandbox.directory).join("second");
    initialize_repository(&second).await;
    commit_file(&second, "file.txt", "second base").await;
    git(&second, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&second, "second.txt", "second topic").await;
    git(&second, &["switch", "-q", "main"]).await;
    let Sandbox { directory, root } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;
    let repository = repository_named(&mut fixture, second.clone()).await;
    fixture.context = BranchContext::new(fixture.workspace.downgrade(), repository);
    (fixture, root, second)
}

#[gpui::test]
async fn checkout_acts_on_the_popup_repository_and_not_the_active_one(cx: &mut TestAppContext) {
    let (mut fixture, root, second) = two_repositories(cx).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&second).await, "topic");
    assert_eq!(current(&root).await, "main");
}

#[gpui::test]
async fn delete_acts_on_the_popup_repository_and_keeps_the_same_name_elsewhere(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, second) = two_repositories(cx).await;

    menu(&mut fixture, MenuAction::Delete, RefTarget::local("topic"));
    reported(
        &mut fixture,
        "Deleted Branch: topic\nUnmerged commits were discarded",
    )
    .await;

    assert_eq!(refs(&second, "refs/heads/topic").await, "");
    assert_eq!(refs(&root, "refs/heads/topic").await, "refs/heads/topic");
}

async fn stop_git(directory: &Path, arguments: &[&str]) {
    let output = util::command::new_command("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .await
        .expect("git runs");
    assert!(
        !output.status.success(),
        "git {arguments:?} was meant to stop"
    );
}

async fn reject_commit_messages(directory: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    git(directory, &["config", "core.hooksPath", ".git/hooks"]).await;
    let hooks = directory.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("the hooks directory is created");
    write(&hooks, "commit-msg", "#!/bin/sh\nexit 1\n");
    std::fs::set_permissions(
        hooks.join("commit-msg"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("the hook is executable");
}

#[gpui::test]
async fn a_merge_refused_by_a_hook_is_not_announced_and_keeps_the_stash(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "topic edit").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    reject_commit_messages(&root).await;
    write(&root, "file.txt", LAST_LINE_CHANGED);
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Local changes were not restored").await;

    assert!(fixture.reported("Could Not Merge topic"));
    assert!(!fixture.reported("Merged topic to main"));
    assert_eq!(tip(&root, "HEAD").await, head);
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    assert_ne!(stashes(&root).await, "");
}

#[gpui::test]
async fn a_failed_exec_during_continue_is_shown_and_not_continued(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    commit_file(&root, "second.txt", "second").await;
    commit_file(&root, "third.txt", "third").await;
    stop_git(&root, &["rebase", "-x", "false", "HEAD~2"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::ContinueRebase, window, cx)
    });
    reported(&mut fixture, "Rebase Error").await;
    fixture.cx.run_until_parked();

    assert!(root.join(".git/rebase-merge").exists());
    assert!(!fixture.reported("Rebase successful"));
}

#[gpui::test]
async fn updating_by_rebase_does_not_bring_back_a_commit_dropped_upstream(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    commit_file(&sandbox.other, "secret.txt", "secret").await;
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

    assert_eq!(tip(&root, "HEAD~1").await, tip(&origin, "main").await);
    assert!(!root.join("secret.txt").exists());
    assert!(root.join("local.txt").exists());
}

#[gpui::test]
async fn updating_from_a_branch_deleted_on_the_remote_is_an_error(cx: &mut TestAppContext) {
    let sandbox = tracked_topic(cx).await;
    git(&sandbox.root, &["switch", "-q", "topic"]).await;
    git(
        &sandbox.other,
        &["push", "-q", "origin", "--delete", "topic"],
    )
    .await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let head = tip(&root, "HEAD").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    update_current(&mut fixture, UpdateMethod::Merge).await;
    reported(&mut fixture, "Update failed").await;

    assert!(!fixture.reported("Already up to date"));
    assert_eq!(tip(&root, "HEAD").await, head);
}

#[gpui::test]
async fn a_reset_is_refused_after_the_branch_changed_behind_the_prompt(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    git(&sandbox.root, &["switch", "-q", "-c", "feature"]).await;
    commit_file(&sandbox.root, "feature.txt", "feature work").await;
    git(&sandbox.root, &["switch", "-q", "main"]).await;
    advance_remote(&sandbox, "main", "remote.txt").await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let feature = tip(&root, "feature").await;
    let main = tip(&root, "main").await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(integrate::reset_to_remote_branch);
    asked(&mut fixture).await;
    git(&root, &["switch", "-q", "feature"]).await;
    answer(&mut fixture, "Reset").await;
    reported(&mut fixture, "Reset failed").await;

    assert_eq!(tip(&root, "feature").await, feature);
    assert_eq!(tip(&root, "main").await, main);
}

#[cfg(unix)]
#[gpui::test]
async fn a_reset_keeps_a_change_saved_while_it_was_fetching(cx: &mut TestAppContext) {
    let sandbox = remote_sandbox(cx).await;
    advance_remote(&sandbox, "main", "remote.txt").await;
    let RemoteSandbox {
        directory,
        root,
        origin,
        ..
    } = sandbox;
    // The fetch runs this script, so the file changes exactly while the fetch is running.
    let edited = canonical(&directory).join("edited");
    std::fs::write(&edited, FIRST_LINE_CHANGED).expect("the edit is prepared");
    let upload_pack = canonical(&directory).join("upload-pack");
    std::fs::write(
        &upload_pack,
        format!(
            "cp '{}' '{}'\nexec git upload-pack \"$@\"\n",
            edited.display(),
            root.join("file.txt").display()
        ),
    )
    .expect("the script is written");
    let command = format!("sh '{}'", upload_pack.display());
    git(&root, &["config", "remote.origin.uploadpack", &command]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    fixture.start(integrate::reset_to_remote_branch);
    answer(&mut fixture, "Reset").await;
    reported(&mut fixture, "Reset to the Remote Branch").await;

    assert_eq!(tip(&root, "HEAD").await, tip(&origin, "main").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn an_old_remembered_stash_is_not_popped_by_an_unrelated_abort(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    let base = tip(&root, "HEAD").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    write(
        &root,
        "file.txt",
        &FIRST_LINE_OTHER.replace("seven", "SEVEN"),
    );
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::MergeIntoCurrent,
        RefTarget::local("topic"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    close_conflicts(&mut fixture).await;
    reported(&mut fixture, "Local changes were not restored").await;
    let kept = stashes(&root).await;
    assert_ne!(kept, "");
    git(&root, &["checkout", "-q", "--theirs", "file.txt"]).await;
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
    git(&root, &["switch", "-q", "-c", "later", &base]).await;
    commit_content(
        &root,
        "file.txt",
        &BASE.replace("one", "eins"),
        "later work",
    )
    .await;
    stop_git(&root, &["rebase", "main"]).await;

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortRebase, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    reported(&mut fixture, "Abort rebase succeeded").await;

    assert_eq!(stashes(&root).await, kept);
    assert_eq!(
        read_file(root.join("file.txt")),
        BASE.replace("one", "eins")
    );
}
