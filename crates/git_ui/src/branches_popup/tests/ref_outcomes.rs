//! Push, rename and delete entries of the branches popup, driven the way a user drives them:
//! the popup opens over a real repository, a row is searched for, its menu opens with the
//! keyboard, and the entry is clicked with the mouse. Each test then checks the real repository
//! and what the user sees afterwards.
//!
//! The underlying git operations are covered by `branch_operations/scenario_tests.rs`; these
//! tests prove the popup wiring reaches them with the right ref, and that the popup dismisses,
//! notices, and reopens in the new state.

use std::path::{Path, PathBuf};

use gpui::{Focusable as _, Modifiers, TestAppContext};

use super::checkout_outcomes::{
    PopupFixture, current_branch, popup_with_base, popup_with_remote, publish_branch, tip,
    upstream_of,
};
use crate::branch_operations::delete_dialogs::DeleteRemoteBranchDialog;
use crate::branch_operations::operation_tests::{GitFixture, commit_file, git};
use crate::branch_operations::push_dialog::PushDialog;
use crate::branch_operations::rename_dialog::RenameBranchDialog;
use workspace::ModalView;

fn origin_dir(root: &Path) -> PathBuf {
    root.parent()
        .expect("the origin lives beside the project")
        .join("origin.git")
}

async fn refs(directory: &Path, pattern: &str) -> String {
    git(directory, &["for-each-ref", "--format=%(refname)", pattern]).await
}

async fn wait_for_push_dialog(fixture: &mut PopupFixture) -> gpui::Entity<PushDialog> {
    let mut found = None;
    fixture
        .fixture
        .wait_for("the push dialog", |f| {
            found = f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace.active_modal::<PushDialog>(cx)
            });
            found.is_some()
        })
        .await;
    let dialog = found.expect("the push dialog is open");
    fixture
        .fixture
        .wait_for("the outgoing commits", |f| {
            dialog.read_with(&f.cx, |dialog, _| dialog.outgoing_subjects().is_some())
        })
        .await;
    dialog
}

/// Opens (via the keyboard) the "Tracked Branch 'origin/topic'" submenu and clicks an
/// entry in it, by hovering the submenu trigger with the mouse.
async fn click_tracked_branch_entry(fixture: &mut PopupFixture, trigger: &str, entry: &str) {
    open_menu_via_keyboard(fixture, "topic").await;
    let selector: &'static str = Box::leak(format!("MENU_ITEM-{trigger}").into_boxed_str());
    let mut opened = false;
    for _ in 0..20 {
        fixture
            .fixture
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
        fixture.draw();
        fixture.fixture.cx.run_until_parked();
        let Some(bounds) = fixture.fixture.cx.debug_bounds(selector) else {
            continue;
        };
        fixture
            .fixture
            .cx
            .simulate_mouse_move(bounds.center(), None, Modifiers::none());
        fixture.fixture.cx.run_until_parked();
        fixture.draw();
        let entry_selector: &'static str = Box::leak(format!("MENU_ITEM-{entry}").into_boxed_str());
        if fixture.fixture.cx.debug_bounds(entry_selector).is_some() {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "the tracked-branch submenu opened with {entry:?} inside; found {:?}",
        fixture.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
    );
    fixture.click_menu_item_settled(entry);
}

/// Opens a ref row's menu from the keyboard: search, select the row, Enter.
async fn open_menu_via_keyboard(fixture: &mut PopupFixture, query: &str) {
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

async fn wait_for_modal<V: ModalView + 'static>(fixture: &mut GitFixture) -> gpui::Entity<V> {
    let mut found = None;
    fixture
        .wait_for("the dialog", |f| {
            found = f
                .workspace
                .read_with(&f.cx, |workspace, cx| workspace.active_modal::<V>(cx));
            found.is_some()
        })
        .await;
    found.expect("the dialog is open")
}

fn assert_modal_open<V: ModalView + 'static>(fixture: &mut GitFixture) -> bool {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace.active_modal::<V>(cx).is_some()
    })
}

// ---- Search --------------------------------------------------------------------

#[gpui::test]
async fn a_branch_that_arrives_while_the_query_is_typed_shows_its_row(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    fixture.open_in_modal_layer();
    fixture.wait_for_snapshot_branch("main").await;
    fixture.set_query("feature/login");
    assert!(
        fixture.rows().iter().all(|row| !row.contains("ref:login")),
        "no branch matches yet: {:?}",
        fixture.rows()
    );

    git(&root, &["branch", "feature/login"]).await;
    fixture.wait_for_snapshot_branch("feature/login").await;
    fixture.fixture.cx.run_until_parked();

    assert!(
        fixture.rows().iter().any(|row| row.ends_with("ref:login")),
        "the branch that arrived while searching shows its row: {:?}",
        fixture.rows()
    );
}

#[gpui::test]
async fn collapsing_a_search_result_folder_keeps_it_closed(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["branch", "feature/login"]).await;
    fixture.wait_for_snapshot_branch("feature/login").await;
    fixture.reload().await;
    fixture.open_in_modal_layer();
    fixture.set_query("feature/login");
    fixture.wait_for_query_rows("feature/login").await;
    fixture.select_row("  folder:feature:open");
    fixture.press_enter();
    fixture.fixture.cx.run_until_parked();

    assert!(
        fixture
            .rows()
            .iter()
            .any(|row| row == "  folder:feature:closed"),
        "the explicitly collapsed folder stays closed: {:?}",
        fixture.rows()
    );
    assert!(
        fixture.rows().iter().all(|row| !row.ends_with("ref:login")),
        "the collapsed folder hides its branch again: {:?}",
        fixture.rows()
    );
}

// ---- Push ----------------------------------------------------------------------

#[gpui::test]
async fn push_of_the_current_branch_from_the_popup_opens_the_push_dialog_and_pushes(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    commit_file(&root, "local.txt", "local").await;
    fixture.reload().await;

    fixture.open_menu_for_query("main").await;
    fixture.click_menu_item("Push…");
    fixture.assert_popup_closed();

    let dialog = wait_for_push_dialog(&mut fixture).await;
    dialog.update_in(&mut fixture.fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture
        .wait_for_notice("Pushed 1 commit to origin/main")
        .await;

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(
        tip(&origin_dir(&root), "main").await,
        tip(&root, "HEAD").await
    );

    fixture.reopen();
    fixture.wait_for_ref_row("main").await;
    assert!(fixture.ref_is_current("main"));
}

#[gpui::test]
async fn push_of_another_branch_from_the_popup_publishes_it_without_switching(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let topic_tip = tip(&root, "topic").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Push…");
    fixture.assert_popup_closed();

    let dialog = wait_for_push_dialog(&mut fixture).await;
    dialog.update_in(&mut fixture.fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture
        .wait_for_notice("Pushed topic to new branch origin/topic")
        .await;

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&origin_dir(&root), "topic").await, topic_tip);
    assert_eq!(
        upstream_of(&root, "topic").await,
        "refs/remotes/origin/topic"
    );
    drop(remote);

    fixture.reload().await;
    fixture.open_in_modal_layer();
    fixture.wait_for_snapshot_branch("origin/topic").await;
    fixture.select_row("section:Remote:closed");
    fixture
        .popup
        .update_in(&mut fixture.fixture.cx, |popup, window, cx| {
            popup.select_child(&menu::SelectChild, window, cx);
        });
    fixture.fixture.cx.run_until_parked();
    // The remote-tracking branch may sit in a collapsed origin folder; a
    // search is the way a user reaches it regardless.
    fixture.set_query("origin/topic");
    fixture.wait_for_query_rows("origin/topic").await;
    let row = fixture
        .selected()
        .unwrap_or_else(|| panic!("search selects origin/topic; rows: {:?}", fixture.rows()));
    assert!(row.ends_with("ref:topic"), "rows: {:?}", fixture.rows());
}

#[gpui::test]
async fn push_without_a_remote_from_the_popup_opens_the_dialog_with_no_push_target(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Push…");
    fixture.assert_popup_closed();

    // Without a remote the dialog has nothing to push to: confirming it the way
    // Enter would leaves it open (Push disabled) and pushes nothing.
    let dialog = wait_for_modal::<PushDialog>(&mut fixture.fixture).await;
    dialog.update_in(&mut fixture.fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture.fixture.cx.run_until_parked();
    assert!(
        assert_modal_open::<PushDialog>(&mut fixture.fixture),
        "the push dialog stays open when there is no remote to push to"
    );

    assert_eq!(
        upstream_of(&root, "topic").await,
        "",
        "no upstream was set without a remote"
    );
    assert_eq!(refs(&root, "refs/remotes/").await, "");
    assert_eq!(current_branch(&root).await, "main");
}

// ---- Push Tag ------------------------------------------------------------------

#[gpui::test]
async fn push_tag_to_one_remote_from_the_popup_sends_the_tag_there(cx: &mut TestAppContext) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    let tag_tip = tip(&root, "refs/tags/v1").await;
    fixture.reload().await;

    fixture
        .open_menu_for_row("section:Tags:closed", "  ref:v1")
        .await;
    fixture.click_menu_item("Push to origin");
    fixture.wait_for_notice("Pushed tag v1 to origin").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&origin_dir(&root), "refs/tags/v1").await, tag_tip);
    assert_eq!(current_branch(&root).await, "main");
}

#[gpui::test]
async fn push_tag_from_the_submenu_with_many_remotes_reaches_the_chosen_remote_only(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    let base = root
        .parent()
        .expect("the project lives in a sandbox")
        .to_path_buf();
    for index in 0..6 {
        let bare = base.join(format!("bare{index}.git"));
        git(
            &base,
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                &format!("bare{index}.git"),
            ],
        )
        .await;
        git(
            &root,
            &[
                "remote",
                "add",
                &format!("remote{index}"),
                bare.to_str().expect("the bare path is text"),
            ],
        )
        .await;
    }
    git(&root, &["tag", "v1"]).await;
    let tag_tip = tip(&root, "refs/tags/v1").await;
    fixture.reload().await;

    fixture
        .open_menu_for_row("section:Tags:closed", "  ref:v1")
        .await;
    // Six remotes collapse behind the "Push Tag" submenu; open it with the mouse.
    let trigger_selector: &'static str =
        Box::leak("MENU_ITEM-Push Tag".to_string().into_boxed_str());
    let mut opened = false;
    for _ in 0..20 {
        fixture
            .fixture
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
        fixture.draw();
        fixture.fixture.cx.run_until_parked();
        let Some(bounds) = fixture.fixture.cx.debug_bounds(trigger_selector) else {
            continue;
        };
        fixture
            .fixture
            .cx
            .simulate_mouse_move(bounds.center(), None, Modifiers::none());
        fixture.fixture.cx.run_until_parked();
        fixture.draw();
        if fixture
            .fixture
            .cx
            .debug_bounds("MENU_ITEM-Push to remote5")
            .is_some()
        {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "the Push Tag submenu opened with its remotes; found {:?}",
        fixture.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
    );
    fixture.click_menu_item_settled("Push to remote5");
    fixture.wait_for_notice("Pushed tag v1 to remote5").await;
    fixture.assert_popup_closed();

    assert_eq!(tip(&base.join("bare5.git"), "refs/tags/v1").await, tag_tip);
    for index in 0..5 {
        assert_eq!(
            refs(&base.join(format!("bare{index}.git")), "refs/tags/v1").await,
            "",
            "remote{index} received nothing"
        );
    }
    assert_eq!(current_branch(&root).await, "main");
}

// ---- Tracked Branch submenu ----------------------------------------------------

#[gpui::test]
async fn the_tracked_branch_delete_from_the_popup_deletes_the_remote_branch_only(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    git(&root, &["branch", "-q", "--track", "topic", "origin/topic"]).await;
    let local_tip = tip(&root, "topic").await;
    fixture.reload().await;

    click_tracked_branch_entry(&mut fixture, "Tracked Branch 'origin/topic'", "Delete").await;
    fixture.assert_popup_closed();
    let dialog = wait_for_modal::<DeleteRemoteBranchDialog>(&mut fixture.fixture).await;
    dialog.update_in(&mut fixture.fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture
        .wait_for_notice("Deleted remote branch origin/topic")
        .await;

    assert_eq!(refs(&origin_dir(&root), "refs/heads/topic").await, "");
    assert_eq!(tip(&root, "topic").await, local_tip);
    assert_eq!(
        upstream_of(&root, "topic").await,
        "refs/remotes/origin/topic"
    );
}

#[gpui::test]
async fn the_tracked_branch_pull_from_the_popup_acts_on_the_remote_branch_not_the_local_one(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    git(&root, &["branch", "-q", "--track", "topic", "origin/topic"]).await;
    // The remote topic moves on; pulling into main through the tracked-branch
    // submenu takes those commits into main, leaving the local topic alone.
    git(&remote.other, &["switch", "-q", "topic"]).await;
    commit_file(&remote.other, "newer.txt", "newer").await;
    git(&remote.other, &["push", "-q", "origin", "topic"]).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    git(&root, &["fetch", "-q", "origin"]).await;
    commit_file(&root, "local.txt", "local").await;
    let remote_tip = tip(&remote.other, "topic").await;
    let local_tip = tip(&root, "topic").await;
    fixture.reload().await;

    click_tracked_branch_entry(
        &mut fixture,
        "Tracked Branch 'origin/topic'",
        "Pull into 'main' Using Merge",
    )
    .await;
    fixture
        .wait_for_notice("Updated main from origin/topic")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD^2").await, remote_tip);
    assert!(root.join("newer.txt").exists());
    assert_eq!(
        tip(&root, "topic").await,
        local_tip,
        "the local topic was not moved by the tracked entry"
    );
}

// ---- Rename --------------------------------------------------------------------

#[gpui::test]
async fn rename_of_another_branch_from_the_popup_moves_only_that_ref(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    let topic_tip = tip(&root, "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Rename…");
    fixture.assert_popup_closed();

    let _dialog = wait_for_modal::<RenameBranchDialog>(&mut fixture.fixture).await;
    fixture.fixture.cx.simulate_input("renamed");
    fixture.confirm_dialog();
    fixture
        .wait_for_notice("Branch topic was renamed to renamed")
        .await;

    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(tip(&root, "renamed").await, topic_tip);
    assert_eq!(current_branch(&root).await, "main");

    fixture.wait_for_snapshot_branch("renamed").await;
    fixture.reopen();
    fixture.set_query("renamed");
    fixture.wait_for_query_rows("renamed").await;
    let row = fixture
        .selected()
        .unwrap_or_else(|| panic!("search selects renamed; rows: {:?}", fixture.rows()));
    assert!(row.ends_with("ref:renamed"), "rows: {:?}", fixture.rows());
}

#[gpui::test]
async fn rename_of_the_current_branch_from_the_popup_keeps_head_on_it(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    let head = tip(&root, "HEAD").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    // The current branch's menu still offers Rename…, like IntelliJ's.
    fixture.open_menu_for_query("main").await;
    fixture.click_menu_item("Rename…");
    fixture.assert_popup_closed();

    let _dialog = wait_for_modal::<RenameBranchDialog>(&mut fixture.fixture).await;
    fixture.fixture.cx.simulate_input("trunk");
    fixture.confirm_dialog();
    fixture
        .wait_for_notice("Branch main was renamed to trunk")
        .await;

    assert_eq!(current_branch(&root).await, "trunk");
    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(refs(&root, "refs/heads/main").await, "");

    fixture.wait_for_snapshot_branch("trunk").await;
    fixture.reopen();
    fixture.set_query("trunk");
    fixture.wait_for_query_rows("trunk").await;
    assert!(
        fixture.ref_is_current("trunk"),
        "rows: {:?}",
        fixture.rows()
    );
}

#[gpui::test]
async fn rename_to_a_taken_name_from_the_popup_shows_the_error_and_renames_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    let topic_tip = tip(&root, "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let main_tip = tip(&root, "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Rename…");
    fixture.assert_popup_closed();

    let _dialog = wait_for_modal::<RenameBranchDialog>(&mut fixture.fixture).await;
    fixture.fixture.cx.simulate_input("main");
    fixture.confirm_dialog();
    fixture.fixture.cx.run_until_parked();

    assert!(
        assert_modal_open::<RenameBranchDialog>(&mut fixture.fixture),
        "the rename dialog stays open on a taken name, like IntelliJ shows the error there"
    );
    fixture.wait_for_input_error().await;
    assert_eq!(tip(&root, "topic").await, topic_tip);
    assert_eq!(tip(&root, "main").await, main_tip);
    assert_eq!(current_branch(&root).await, "main");
}

// ---- Delete --------------------------------------------------------------------

#[gpui::test]
async fn delete_of_a_merged_local_branch_from_the_popup_removes_its_ref(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    git(
        &root,
        &["merge", "-q", "--no-ff", "topic", "-m", "merge topic"],
    )
    .await;
    let head = tip(&root, "HEAD").await;
    assert!(root.join("topic.txt").exists());
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Delete");
    fixture.wait_for_notice("Deleted Branch: topic").await;
    fixture.assert_popup_closed();

    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(current_branch(&root).await, "main");

    fixture.reopen();
    fixture.fixture.cx.run_until_parked();
    assert!(
        !fixture.rows().iter().any(|row| row.ends_with("ref:topic")),
        "the reopened popup no longer lists topic: {:?}",
        fixture.rows()
    );
}

#[gpui::test]
async fn delete_of_an_unmerged_local_branch_from_the_popup_force_deletes_it(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Delete");
    fixture
        .wait_for_notice("Deleted Branch: topic\nUnmerged commits were discarded")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(current_branch(&root).await, "main");
    assert!(root.join("main.txt").exists());
}

#[gpui::test]
async fn delete_of_a_remote_branch_from_the_popup_asks_then_deletes_it_there(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    fixture.wait_for_snapshot_branch("origin/topic").await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "origin/topic").await;
    fixture.click_menu_item_settled("Delete");
    fixture.assert_popup_closed();

    let dialog = wait_for_modal::<DeleteRemoteBranchDialog>(&mut fixture.fixture).await;
    dialog.update_in(&mut fixture.fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx)
    });
    fixture
        .wait_for_notice("Deleted remote branch origin/topic")
        .await;

    assert_eq!(refs(&origin_dir(&root), "refs/heads/topic").await, "");
    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(current_branch(&root).await, "main");
}

#[gpui::test]
async fn delete_of_a_tag_from_the_popup_removes_the_local_tag_only(cx: &mut TestAppContext) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    git(&root, &["push", "-q", "origin", "refs/tags/v1"]).await;
    let tag_tip = tip(&root, "refs/tags/v1").await;
    fixture.reload().await;

    fixture
        .open_menu_for_row("section:Tags:closed", "  ref:v1")
        .await;
    fixture.click_menu_item("Delete");
    fixture.wait_for_notice("Deleted Tag: v1").await;
    fixture.assert_popup_closed();

    assert_eq!(refs(&root, "refs/tags/v1").await, "");
    assert_eq!(tip(&origin_dir(&root), "refs/tags/v1").await, tag_tip);

    // The only tag is gone, so the reopened popup has no Tags section at all.
    fixture.reopen();
    fixture.fixture.cx.run_until_parked();
    assert!(
        !fixture
            .rows()
            .iter()
            .any(|row| row == "section:Tags:open" || row == "section:Tags:closed"),
        "the reopened popup has no Tags section once its only tag is deleted: {:?}",
        fixture.rows()
    );
}

#[gpui::test]
async fn delete_with_the_keyboard_from_the_popup_deletes_the_selected_branch(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("topic");
    fixture.wait_for_query_rows("topic").await;
    let row = fixture
        .selected()
        .unwrap_or_else(|| panic!("search selects topic; rows: {:?}", fixture.rows()));
    fixture.select_row(&row);
    // Open the ref menu with the keyboard, then send the real backspace
    // keystroke IntelliJ's $Delete binds to DeleteRef in the ref menu's key
    // context (assets/keymaps/default-macos.json binds it under context
    // "BranchRefMenu"; the menu itself carries "menu BranchRefMenu").
    fixture.fixture.cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new(
            "backspace",
            crate::branches_popup::DeleteRef,
            Some("BranchRefMenu"),
        )]);
    });
    fixture.press_enter();
    let mut menu_open = false;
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
            menu_open = true;
            break;
        }
    }
    assert!(menu_open, "Enter opened the ref menu of topic");
    // The keystroke goes to the focused element: focus the open ref menu
    // itself, whose key context ("menu BranchRefMenu") the shipped $Delete
    // binding matches, then send the real backspace keystroke to it.
    fixture
        .picker()
        .update_in(&mut fixture.fixture.cx, |picker, window, cx| {
            let menu = picker
                .delegate
                .rows()
                .iter()
                .find_map(|row| match row {
                    crate::branches_popup::rows::PopupRow::Ref(entry)
                        if entry.menu_handle.is_deployed() =>
                    {
                        entry.menu_handle.deployed_menu()
                    }
                    _ => None,
                })
                .expect("the ref menu is deployed");
            menu.update(cx, |menu, cx| {
                let handle = menu.focus_handle(cx);
                window.focus(&handle, cx);
            });
        });
    fixture.fixture.cx.run_until_parked();
    fixture.fixture.cx.simulate_keystrokes("backspace");
    fixture
        .wait_for_notice("Deleted Branch: topic\nUnmerged commits were discarded")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(refs(&root, "refs/heads/topic").await, "");
    assert_eq!(current_branch(&root).await, "main");
}

#[gpui::test]
async fn delete_of_a_protected_remote_branch_from_the_popup_is_refused_and_stays(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    fixture.reload().await;

    open_menu_via_keyboard(&mut fixture, "origin/main").await;
    let found: Vec<String> = fixture
        .fixture
        .cx
        .debug_bounds_with_prefix("MENU_ITEM-")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(
        found.iter().any(|name| name == "MENU_ITEM-Delete"),
        "Delete is listed for the protected remote branch: {found:?}"
    );
    // The entry is disabled with IntelliJ's reason, so a user cannot delete a
    // protected remote branch: clicking it does nothing, no confirmation
    // dialog opens and the branch stays.
    let plan = fixture
        .picker()
        .read_with(&fixture.fixture.cx, |picker, cx| {
            picker
                .delegate
                .menu_plan_for(&crate::branch_refs::RefTarget::remote("origin/main"), cx)
        });
    let delete = plan.iter().find_map(|planned| match planned {
        crate::branches_popup::ref_menu::MenuItemPlan::Item(item)
            if item.action == crate::branches_popup::ref_menu::MenuAction::Delete =>
        {
            Some(item.clone())
        }
        _ => None,
    });
    let delete = delete.expect("the protected remote branch menu offers Delete");
    assert!(
        !delete.enabled,
        "Delete is disabled for a protected remote branch"
    );
    assert_eq!(
        delete.tooltip.as_deref(),
        Some(crate::branches_popup::ref_menu::PROTECTED_BRANCH_DELETE_TOOLTIP),
        "the reason shown beside the disabled entry"
    );
    fixture.click_menu_item_settled("Delete");
    fixture.fixture.cx.run_until_parked();
    assert!(
        !assert_modal_open::<DeleteRemoteBranchDialog>(&mut fixture.fixture),
        "clicking the disabled Delete opens no confirmation dialog"
    );
    assert!(
        fixture
            .picker()
            .read_with(&fixture.fixture.cx, |picker, cx| {
                picker.delegate.has_another_open_menu_for_tests(cx)
            }),
        "the ref menu is still open after clicking the disabled entry"
    );

    assert_eq!(
        refs(&origin_dir(&root), "refs/heads/main").await,
        "refs/heads/main",
        "the protected remote branch was not deleted"
    );
}

#[gpui::test]
async fn delete_of_a_branch_checked_out_in_another_worktree_from_the_popup_is_refused(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let linked = root
        .parent()
        .expect("the linked worktree lives beside the project")
        .join("linked");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("the path is text"),
            "topic",
        ],
    )
    .await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Delete");
    fixture.wait_for_notice("Branch topic wasn't deleted").await;
    fixture.assert_popup_closed();

    assert_eq!(refs(&root, "refs/heads/topic").await, "refs/heads/topic");
    assert_eq!(current_branch(&linked).await, "topic");
}

#[gpui::test]
async fn restore_link_in_the_delete_notice_from_the_popup_brings_back_the_commit(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    let topic_tip = tip(&root, "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Delete");
    let message = "Deleted Branch: topic\nUnmerged commits were discarded";
    fixture.wait_for_notice(message).await;
    fixture.assert_popup_closed();
    assert_eq!(refs(&root, "refs/heads/topic").await, "");

    fixture.fixture.click_action(message, "Restore");
    fixture
        .fixture
        .wait_for("the branch to return", |_| {
            root.join(".git/refs/heads/topic").exists()
        })
        .await;

    assert_eq!(tip(&root, "topic").await, topic_tip);
    assert_eq!(current_branch(&root).await, "main");
}
