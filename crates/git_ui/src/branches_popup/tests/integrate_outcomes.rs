//! Merge, rebase, pull and update entries of the branches popup, driven the way a user drives
//! them: the popup opens over a real repository, a row is searched for, its menu opens with the
//! keyboard, and the entry is clicked with the mouse. Each test then checks the real repository
//! and what the user sees afterwards.
//!
//! The underlying git operations are covered by `branch_operations/scenario_tests.rs`; these
//! tests prove the popup wiring reaches them with the right ref, and that the popup dismisses,
//! notices, and reopens in the new state.

use std::path::{Path, PathBuf};

use gpui::{AnyWindowHandle, TestAppContext};
use merge_diff::Side;

use super::checkout_outcomes::{
    RemotePopup, current_branch, popup_with_base, popup_with_remote, publish_branch, stashes, tip,
};
use crate::branch_operations::operation_tests::{GitFixture, commit_file, git, read_file};
use crate::branch_operations::update_dialog::UpdateOptionsDialog;
use crate::merge_tool::conflicts_dialog::test_driver::{
    OpenConflictsDialog, close_without_settling, find_open_dialog,
};

const FIRST_LINE_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_OTHER: &str = "uno\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const LAST_LINE_CHANGED: &str = "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";
const BOTH_ENDS_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";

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

async fn accept_sides(fixture: &mut GitFixture, side: Side) {
    let mut accepted = false;
    fixture
        .wait_for("the conflicts to be accepted", |fixture| {
            let Some(mut dialog) = open_conflicts(fixture) else {
                return false;
            };
            if !dialog.unresolved_files().is_empty() {
                dialog.accept(side);
                accepted = true;
                return false;
            }
            accepted && !dialog.resolved_files().is_empty()
        })
        .await;
}

struct CommitContent<'a> {
    directory: &'a Path,
    name: &'a str,
    content: &'a str,
}

async fn commit_content(commit: CommitContent<'_>) {
    std::fs::write(commit.directory.join(commit.name), commit.content)
        .expect("the file is written");
    git(commit.directory, &["add", commit.name]).await;
    git(commit.directory, &["commit", "-q", "-m", commit.name]).await;
}

async fn commit_file_content(directory: &Path, content: &str) {
    commit_content(CommitContent {
        directory,
        name: "file.txt",
        content,
    })
    .await;
}

/// Opens a ref row's menu from the keyboard: search, select the row, Enter.
async fn open_menu_via_keyboard(fixture: &mut super::checkout_outcomes::PopupFixture, query: &str) {
    fixture.open_in_modal_layer();
    if fixture
        .rows()
        .iter()
        .any(|row| row.starts_with("section:Remote"))
    {
        fixture.wait_for_remote_names().await;
    }
    fixture.set_query(query);
    fixture.wait_for_query_rows(query).await;
    let row = fixture
        .selected()
        .unwrap_or_else(|| panic!("search {query:?} selects a row; rows: {:?}", fixture.rows()));
    fixture.select_row(&row);
    fixture.press_enter();
    for _ in 0..20 {
        fixture
            .fixture
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
        fixture.draw();
        fixture.fixture.cx.run_until_parked();
        if !fixture
            .fixture
            .cx
            .debug_bounds_with_prefix("MENU_ITEM-")
            .is_empty()
        {
            return;
        }
    }
    panic!(
        "the ref menu is open after Enter; selected: {:?}, rows: {:?}, found: {:?}",
        fixture.selected(),
        fixture.rows(),
        fixture.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
    );
}

async fn parent_count(directory: &Path, revision: &str) -> usize {
    git(directory, &["rev-list", "--parents", "-n", "1", revision])
        .await
        .split_whitespace()
        .count()
        - 1
}

// ---- Merge -------------------------------------------------------------------

#[gpui::test]
async fn merge_from_the_popup_of_a_diverged_branch_creates_a_merge_commit(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    let main_tip = tip(&root, "HEAD").await;
    let topic_tip = tip(&root, "topic").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    fixture.wait_for_notice("Merged topic to main").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD^1").await, main_tip);
    assert_eq!(tip(&root, "HEAD^2").await, topic_tip);
    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert!(root.join("topic.txt").exists());
    assert!(root.join("main.txt").exists());
}

#[gpui::test]
async fn merge_from_the_popup_of_a_contained_branch_fast_forwards(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    let topic_tip = tip(&root, "HEAD").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    fixture.wait_for_notice("Merged topic to main").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, topic_tip);
    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert!(root.join("topic.txt").exists());
}

async fn conflicting_merge_from_the_popup(
    cx: &mut TestAppContext,
) -> (super::checkout_outcomes::PopupFixture, PathBuf, String) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    let head = tip(&root, "HEAD").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    (fixture, root, head)
}

#[gpui::test]
async fn a_conflicted_merge_from_the_popup_opens_conflicts_and_finishing_commits_it(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _head) = conflicting_merge_from_the_popup(cx).await;

    fixture
        .fixture
        .wait_for("the conflicts dialog", |f| open_conflicts(f).is_some())
        .await;
    let dialog = open_conflicts(&mut fixture.fixture).expect("the dialog is open");
    assert_eq!(
        dialog.column_titles(),
        ("Yours (main)".to_string(), "Theirs (topic)".to_string())
    );

    accept_sides(&mut fixture.fixture, Side::Right).await;
    fixture
        .fixture
        .wait_for("the merge to be committed", |f| match open_conflicts(f) {
            Some(mut dialog) => {
                dialog.accept_and_finish();
                false
            }
            None => !root.join(".git/MERGE_HEAD").exists(),
        })
        .await;

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    fixture.wait_for_notice("Merged topic to main").await;
    fixture.assert_popup_closed();
}

#[gpui::test]
async fn aborting_a_conflicted_merge_from_the_popup_restores_head_and_the_local_change(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    let head = tip(&root, "HEAD").await;
    std::fs::write(root.join("notes.txt"), "work in progress\n").expect("notes");
    git(&root, &["add", "notes.txt"]).await;
    fixture.reload().await;
    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    // A staged colliding change first asks the smart-operation question.
    for _ in 0..40 {
        fixture.fixture.cx.run_until_parked();
        if fixture.has_smart_dialog() {
            fixture.click_smart_button("smart-operation-smart");
            break;
        }
        if open_conflicts(&mut fixture.fixture).is_some() {
            break;
        }
        fixture
            .fixture
            .cx
            .executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    close_conflicts(&mut fixture.fixture).await;
    fixture.fixture.cx.run_until_parked();
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "the merge is unfinished"
    );

    // Reopen the popup: the merge is in progress, so Abort Merge is a row.
    fixture.open_in_modal_layer();
    fixture.wait_for_row("action:Abort Merge").await;
    fixture.select_row("action:Abort Merge");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
    for _ in 0..40 {
        fixture.fixture.cx.run_until_parked();
        if fixture.fixture.cx.has_pending_prompt()
            || fixture.fixture.reported("Merge abort succeeded")
        {
            break;
        }
        fixture
            .fixture
            .cx
            .executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    if fixture.fixture.cx.has_pending_prompt() {
        fixture.fixture.cx.simulate_prompt_answer("Abort");
    }
    fixture.fixture.cx.run_until_parked();
    fixture.wait_for_notice("Merge abort succeeded").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&root, "HEAD").await, head);
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
    assert_eq!(read_file(root.join("notes.txt")), "work in progress\n");
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn merge_from_the_popup_with_a_colliding_change_keeps_it_after_the_merge(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "main"]).await;
    std::fs::write(root.join("file.txt"), LAST_LINE_CHANGED).expect("local file");
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    fixture.fixture.cx.run_until_parked();
    fixture.wait_for_smart_dialog().await;
    fixture.click_smart_button("smart-operation-smart");
    fixture.wait_for_notice("Merged topic to main").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&root, "HEAD").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

// ---- Rebase ------------------------------------------------------------------

#[gpui::test]
async fn rebase_from_the_popup_replays_the_current_branch_onto_the_chosen_one(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    let topic_tip = tip(&root, "topic").await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_file(&root, "work.txt", "work").await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    fixture.click_menu_item_settled("Rebase 'work' onto 'topic'");
    fixture.wait_for_notice("Rebased work on topic").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "work");
    assert_eq!(tip(&root, "HEAD~1").await, topic_tip);
    assert!(root.join("topic.txt").exists());
    assert!(root.join("work.txt").exists());
}

async fn conflicted_rebase_from_the_popup(
    cx: &mut TestAppContext,
) -> (super::checkout_outcomes::PopupFixture, PathBuf, String) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    let work = tip(&root, "work").await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    fixture.click_menu_item_settled("Rebase 'work' onto 'topic'");
    close_conflicts_probe(&mut fixture).await;
    (fixture, root, work)
}

async fn close_conflicts_probe(fixture: &mut super::checkout_outcomes::PopupFixture) {
    // The rebase stops with the conflicts dialog open; close it untouched.
    fixture
        .fixture
        .wait_for("the conflicts dialog", |f| open_conflicts(f).is_some())
        .await;
    close_conflicts(&mut fixture.fixture).await;
}

#[gpui::test]
async fn resolving_a_conflicted_rebase_from_the_popup_continues_it(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    fixture.click_menu_item_settled("Rebase 'work' onto 'topic'");
    accept_sides(&mut fixture.fixture, Side::Left).await;
    close_conflicts(&mut fixture.fixture).await;
    fixture.wait_for_notice("Rebased work on topic").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "work");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

async fn answer_abort_prompt(fixture: &mut super::checkout_outcomes::PopupFixture) {
    for _ in 0..40 {
        fixture.fixture.cx.run_until_parked();
        if fixture.fixture.cx.has_pending_prompt()
            || fixture.fixture.reported("Merge abort succeeded")
        {
            break;
        }
        fixture
            .fixture
            .cx
            .executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    if fixture.fixture.cx.has_pending_prompt() {
        fixture.fixture.cx.simulate_prompt_answer("Abort");
    }
    fixture.fixture.cx.run_until_parked();
}

async fn assert_branch_restored(root: &Path, work: &str) {
    assert_eq!(current_branch(root).await, "work");
    assert_eq!(tip(root, "HEAD").await, work);
}

fn assert_rebase_still_stopped(root: &Path) {
    assert!(
        root.join(".git/rebase-merge").exists(),
        "closing the dialog must not continue the rebase behind the user"
    );
}

async fn assert_work_rebased_onto_topic(root: &Path) {
    assert_eq!(current_branch(root).await, "work");
    assert_eq!(tip(root, "HEAD~1").await, tip(root, "topic").await);
}

#[gpui::test]
async fn aborting_a_conflicted_rebase_from_the_popup_restores_the_branch(cx: &mut TestAppContext) {
    let (mut fixture, root, work) = conflicted_rebase_from_the_popup(cx).await;

    fixture.open_in_modal_layer();
    fixture.wait_for_row("action:Abort Rebase").await;
    fixture.select_row("action:Abort Rebase");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
    answer_abort_prompt(&mut fixture).await;
    fixture.wait_for_notice("Abort rebase succeeded").await;
    fixture.assert_popup_closed();

    assert_branch_restored(&root, &work).await;
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

fn add_file_synchronously(directory: &Path, name: &str) {
    let mut command = util::command::new_command("git");
    command.args(["add", name]).current_dir(directory);
    let output = futures::executor::block_on(command.output()).expect("git runs");
    assert!(
        output.status.success(),
        "git add {name:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn conflicted_rebase_with_dialog_open(
    cx: &mut TestAppContext,
) -> (super::checkout_outcomes::PopupFixture, PathBuf) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    fixture.click_menu_item_settled("Rebase 'work' onto 'topic'");
    (fixture, root)
}

async fn open_conflicts_dialog(
    fixture: &mut super::checkout_outcomes::PopupFixture,
) -> OpenConflictsDialog {
    let mut dialog = None;
    fixture
        .fixture
        .wait_for("the conflicts dialog", |fixture| {
            dialog = open_conflicts(fixture);
            dialog.is_some()
        })
        .await;
    dialog.expect("the conflicts dialog is open")
}

async fn settle_repository(fixture: &mut super::checkout_outcomes::PopupFixture) {
    let repository = fixture.fixture.context.repository.clone();
    for _ in 0..6 {
        let barrier = repository.update(&mut fixture.fixture.cx, |repository, _| {
            repository.barrier()
        });
        barrier.await.expect("the repository is open");
        fixture.fixture.cx.run_until_parked();
    }
}

async fn continue_rebase_from_popup(fixture: &mut super::checkout_outcomes::PopupFixture) {
    fixture.open_in_modal_layer();
    fixture.wait_for_row("action:Continue Rebase").await;
    fixture.select_row("action:Continue Rebase");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
    fixture.wait_for_notice("Rebase completed").await;
    fixture.assert_popup_closed();
}

#[gpui::test]
async fn resolving_outside_while_closing_the_conflicts_dialog_does_not_continue_the_rebase(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicted_rebase_with_dialog_open(cx).await;
    let mut dialog = open_conflicts_dialog(&mut fixture).await;
    // The user dismisses the dialog, then resolves and stages the file outside
    // before the dialog's continuation gets to check the working tree.
    close_without_settling(&mut dialog);
    std::fs::write(root.join("file.txt"), FIRST_LINE_OTHER).expect("resolved file");
    add_file_synchronously(&root, "file.txt");
    fixture.fixture.cx.run_until_parked();
    settle_repository(&mut fixture).await;
    assert_rebase_still_stopped(&root);

    continue_rebase_from_popup(&mut fixture).await;

    assert_work_rebased_onto_topic(&root).await;
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

#[gpui::test]
async fn continuing_a_conflicted_rebase_from_the_popups_row_completes_it(cx: &mut TestAppContext) {
    // Resolve on disk while the rebase is stopped (as a user editing the file
    // would), then continue it from the popup's own Continue row.
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file_content(&root, FIRST_LINE_CHANGED).await;
    git(&root, &["switch", "-q", "-c", "work", "main"]).await;
    commit_file_content(&root, FIRST_LINE_OTHER).await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    fixture.click_menu_item_settled("Rebase 'work' onto 'topic'");
    close_conflicts(&mut fixture.fixture).await;
    std::fs::write(root.join("file.txt"), FIRST_LINE_OTHER).expect("resolved file");
    git(&root, &["add", "file.txt"]).await;

    fixture.open_in_modal_layer();
    fixture.wait_for_row("action:Continue Rebase").await;
    fixture.select_row("action:Continue Rebase");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
    fixture.wait_for_notice("Rebase completed").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "work");
    assert_eq!(tip(&root, "HEAD~1").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_OTHER);
}

#[gpui::test]
async fn skipping_a_conflicted_rebase_from_the_popup_drops_the_commit(cx: &mut TestAppContext) {
    let (mut fixture, root, _work) = conflicted_rebase_from_the_popup(cx).await;

    fixture.open_in_modal_layer();
    fixture.wait_for_row("action:Skip Commit").await;
    fixture.select_row("action:Skip Commit");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
    fixture
        .fixture
        .wait_for("the skipped rebase to finish", |f| {
            f.cx.run_until_parked();
            !root.join(".git/rebase-merge").exists()
        })
        .await;
    fixture.fixture.cx.run_until_parked();
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "work");
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "topic").await);
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
}

// ---- Pull --------------------------------------------------------------------

async fn pull_setup(
    cx: &mut TestAppContext,
) -> (
    super::checkout_outcomes::PopupFixture,
    PathBuf,
    RemotePopup,
    PathBuf,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    git(&remote.other, &["switch", "-q", "topic"]).await;
    commit_file(&remote.other, "newer.txt", "newer").await;
    git(&remote.other, &["push", "-q", "origin", "topic"]).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    git(&root, &["fetch", "-q", "origin"]).await;
    commit_file(&root, "local.txt", "local").await;
    let origin_dir = root
        .parent()
        .expect("the origin lives beside the project")
        .join("origin.git");
    fixture.reload().await;
    (fixture, root, remote, origin_dir)
}

#[gpui::test]
async fn pull_using_merge_from_the_popup_joins_the_remote_branch(cx: &mut TestAppContext) {
    let (mut fixture, root, _remote, origin_dir) = pull_setup(cx).await;

    fixture.wait_for_snapshot_branch("origin/topic").await;
    fixture.reload().await;
    fixture.wait_for_snapshot_branch("origin/topic").await;
    open_menu_via_keyboard(&mut fixture, "origin/topic").await;
    fixture.click_menu_item_settled("Pull into 'main' Using Merge");
    fixture.fixture.cx.run_until_parked();
    // Bounded wait: if the merge never lands, fail fast with the repo state.
    for _ in 0..40 {
        fixture.fixture.cx.run_until_parked();
        if root.join("newer.txt").exists()
            || fixture.fixture.reported("Updated main from origin/topic")
        {
            break;
        }
        fixture
            .fixture
            .cx
            .executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    assert!(
        root.join("newer.txt").exists(),
        "the pull-merge landed newer.txt; reported updated: {}, already: {}",
        fixture.fixture.reported("Updated main from origin/topic"),
        fixture.fixture.reported("Already up to date")
    );
    fixture
        .wait_for_notice("Updated main from origin/topic")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(tip(&root, "HEAD^2").await, tip(&origin_dir, "topic").await);
    assert!(root.join("newer.txt").exists());
    assert!(root.join("local.txt").exists());
}

#[gpui::test]
async fn pull_using_rebase_from_the_popup_replays_local_commits_on_the_remote_branch(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _remote, origin_dir) = pull_setup(cx).await;

    fixture.wait_for_snapshot_branch("origin/topic").await;
    fixture.reload().await;
    fixture.wait_for_snapshot_branch("origin/topic").await;
    open_menu_via_keyboard(&mut fixture, "origin/topic").await;
    fixture.click_menu_item_settled("Pull into 'main' Using Rebase");
    fixture
        .wait_for_notice("Updated main from origin/topic")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert_eq!(tip(&root, "HEAD~1").await, tip(&origin_dir, "topic").await);
    assert!(root.join("newer.txt").exists());
    assert!(root.join("local.txt").exists());
}

// ---- Update ------------------------------------------------------------------

#[gpui::test]
async fn update_from_the_popup_of_the_checked_out_branch_takes_the_incoming_commits(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    commit_file(&remote.other, "remote.txt", "remote").await;
    git(&remote.other, &["push", "-q", "origin", "main"]).await;
    git(&root, &["fetch", "-q", "origin"]).await;
    let remote_tip = tip(&remote.other, "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("main").await;
    fixture.click_menu_item_settled("Update");
    fixture
        .wait_for_notice("Updated main from origin/main")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, remote_tip);
    assert!(root.join("remote.txt").exists());
}

#[gpui::test]
async fn update_from_the_popup_of_a_branch_that_is_not_checked_out_moves_only_its_ref(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    git(&root, &["branch", "-q", "--track", "topic", "origin/topic"]).await;
    git(&remote.other, &["switch", "-q", "topic"]).await;
    commit_file(&remote.other, "newer.txt", "newer").await;
    git(&remote.other, &["push", "-q", "origin", "topic"]).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    git(&root, &["fetch", "-q", "origin"]).await;
    let head = tip(&root, "HEAD").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item_settled("Update");
    fixture.wait_for_notice("Fetched 1 targets").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&root, "topic").await, tip(&remote.other, "topic").await);
    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, head);
}

async fn diverged_from_remote(
    cx: &mut TestAppContext,
) -> (super::checkout_outcomes::PopupFixture, PathBuf, PathBuf) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    commit_file(&root, "local.txt", "local").await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    commit_file(&remote.other, "remote.txt", "remote").await;
    git(&remote.other, &["push", "-q", "origin", "main"]).await;
    let origin_dir = root
        .parent()
        .expect("the origin lives beside the project")
        .join("origin.git");
    fixture.reload().await;
    (fixture, root, origin_dir)
}

fn click_update_card(fixture: &mut super::checkout_outcomes::PopupFixture) {
    for _ in 0..40 {
        fixture
            .fixture
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
        fixture.draw();
        fixture.fixture.cx.run_until_parked();
        if let Some(bounds) = fixture.fixture.cx.debug_bounds("CHOICE_CARD-update-rebase") {
            fixture
                .fixture
                .cx
                .simulate_click(bounds.center(), gpui::Modifiers::none());
            fixture.fixture.cx.run_until_parked();
            return;
        }
    }
    panic!(
        "update-rebase is rendered; found {:?}",
        fixture.fixture.cx.debug_bounds_with_prefix("CHOICE_CARD-")
    );
}

async fn run_update_project_row(fixture: &mut super::checkout_outcomes::PopupFixture) {
    fixture.open_in_modal_layer();
    fixture.set_query("Update Project");
    fixture.wait_for_query_rows("Update Project").await;
    fixture.select_row("action:Update Project…");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();
}

#[gpui::test]
async fn update_project_from_the_popup_with_merge_joins_both_histories(cx: &mut TestAppContext) {
    let (mut fixture, root, origin_dir) = diverged_from_remote(cx).await;

    run_update_project_row(&mut fixture).await;
    fixture
        .fixture
        .wait_for("the update options dialog", |f| {
            f.workspace
                .read_with(&f.cx, |w, cx| w.active_modal::<UpdateOptionsDialog>(cx))
                .is_some()
        })
        .await;
    // The merge card is selected by default; confirm with the dialog's Confirm action.
    fixture.fixture.cx.dispatch_action(menu::Confirm);
    fixture.fixture.cx.run_until_parked();
    fixture
        .wait_for_notice("Updated main from origin/main")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(parent_count(&root, "HEAD").await, 2);
    assert_eq!(tip(&root, "HEAD^2").await, tip(&origin_dir, "main").await);
    assert!(root.join("local.txt").exists());
    assert!(root.join("remote.txt").exists());
}

#[gpui::test]
async fn update_project_from_the_popup_with_rebase_replays_on_the_remote_tip(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, origin_dir) = diverged_from_remote(cx).await;

    run_update_project_row(&mut fixture).await;
    fixture
        .fixture
        .wait_for("the update options dialog", |f| {
            f.workspace
                .read_with(&f.cx, |w, cx| w.active_modal::<UpdateOptionsDialog>(cx))
                .is_some()
        })
        .await;
    click_update_card(&mut fixture);
    fixture.fixture.cx.dispatch_action(menu::Confirm);
    fixture.fixture.cx.run_until_parked();
    fixture
        .wait_for_notice("Updated main from origin/main")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(parent_count(&root, "HEAD").await, 1);
    assert_eq!(tip(&root, "HEAD~1").await, tip(&origin_dir, "main").await);
    assert!(root.join("local.txt").exists());
}

// ---- Blocked second operation ------------------------------------------------

#[gpui::test]
async fn a_second_operation_from_the_popup_while_a_merge_is_in_progress_changes_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, head) = conflicting_merge_from_the_popup(cx).await;
    close_conflicts(&mut fixture.fixture).await;
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "the merge is unfinished"
    );

    fixture.reopen();
    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Merge 'topic' into 'main'");
    fixture.wait_for_notice("Cannot Merge").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&root, "HEAD").await, head);
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "the unfinished merge is untouched"
    );
}

#[gpui::test]
async fn a_second_operation_from_the_popup_while_a_rebase_is_in_progress_changes_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, work) = conflicted_rebase_from_the_popup(cx).await;

    open_menu_via_keyboard(&mut fixture, "topic").await;
    // During the rebase HEAD is detached, so the Rebase entry is disabled;
    // Merge stays enabled and must be refused by the in-progress check.
    let merge_label = fixture
        .fixture
        .cx
        .debug_bounds_with_prefix("MENU_ITEM-Merge 'topic' into '")
        .into_iter()
        .next()
        .map(|(name, _)| name.strip_prefix("MENU_ITEM-").unwrap_or(&name).to_string())
        .expect("the Merge entry is in the menu");
    fixture.click_menu_item_settled(&merge_label);
    fixture.wait_for_notice("Cannot Merge").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&root, "work").await, work);
    assert!(root.join(".git/rebase-merge").exists() || root.join(".git/rebase-apply").exists());
}
