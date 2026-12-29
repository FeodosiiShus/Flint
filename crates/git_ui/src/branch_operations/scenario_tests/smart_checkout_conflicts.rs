use std::path::PathBuf;

use gpui::{MouseButton, TestAppContext, VisualTestContext};
use merge_diff::Side;
use serde_json::json;

use super::*;
use crate::merge_tool::conflicts_dialog::messages;

async fn smart_checkout_with_conflicting_stash(
    cx: &mut TestAppContext,
) -> (GitFixture, PathBuf, OpenConflictsDialog) {
    let directory = real_git_directory(cx, json!({ "project": {} }));
    let root = canonical(&directory).join("project");
    initialize_repository(&root).await;
    commit_content(&root, "config.txt", "port = 3030\n", "base").await;
    git(&root, &["switch", "-q", "-c", "conflict2"]).await;
    commit_content(&root, "config.txt", "port = 7070\n", "conflict2").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "config.txt", "port = 5050\n");

    let mut fixture = GitFixture::open(cx, directory).await;
    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("conflict2"),
    );
    modal::<SmartOperationDialog>(&mut fixture).await;
    fixture.cx.dispatch_action(menu::Confirm);
    fixture
        .wait_for("the conflicts dialog", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;

    assert_eq!(current(&root).await, "conflict2");
    assert_eq!(
        git(&root, &["diff", "--name-only", "--diff-filter=U"]).await,
        "config.txt"
    );
    assert_eq!(git(&root, &["show", ":2:config.txt"]).await, "port = 7070");
    assert_eq!(git(&root, &["show", ":3:config.txt"]).await, "port = 5050");

    let dialog = open_conflicts(&mut fixture).expect("the conflicts dialog is open");
    (fixture, root, dialog)
}

fn accept_from_conflicts_menu(
    fixture: &mut GitFixture,
    dialog: &mut OpenConflictsDialog,
    side: Side,
) {
    let side_label = match side {
        Side::Left => dialog.column_titles().0,
        Side::Right => dialog.column_titles().1,
    };
    let selector = format!("MENU_ITEM-{}", messages::accept_menu_label(&side_label));
    let mut dialog_cx = VisualTestContext::from_window(dialog.window.into(), &fixture.cx);
    dialog_cx.update(|window, cx| window.simulate_next_frame(cx));
    dialog_cx.run_until_parked();
    let file_name = dialog_cx
        .debug_bounds("merge-conflict-file-name")
        .expect("the conflict row is drawn");
    dialog_cx.simulate_mouse_down(file_name.center(), MouseButton::Right, Modifiers::none());
    dialog_cx.simulate_mouse_up(file_name.center(), MouseButton::Right, Modifiers::none());
    dialog_cx.update(|window, cx| window.simulate_next_frame(cx));
    dialog_cx.run_until_parked();
    let item = dialog_cx
        .debug_bounds_with_prefix("MENU_ITEM-")
        .into_iter()
        .find(|(text, _)| text == &selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("the context menu has no {selector:?}"));
    dialog_cx.simulate_click(item.center(), Modifiers::none());
    dialog_cx.run_until_parked();
}

async fn wait_for_accepted_file(fixture: &mut GitFixture, path: &'static str) {
    fixture
        .wait_for("the accepted conflict", |fixture| {
            open_conflicts(fixture).is_some_and(|dialog| dialog.resolved_files() == [path])
        })
        .await;
}

fn assert_smart_restore_columns(dialog: &OpenConflictsDialog) {
    let (yours, theirs) = dialog.column_titles();
    assert!(
        yours.contains("Yours") && yours.contains("conflict2"),
        "the first column should name the checked-out branch, got {yours:?}"
    );
    let theirs_lower = theirs.to_lowercase();
    assert!(
        theirs_lower.contains("stash") || theirs_lower.contains("local change"),
        "the second column should name the stashed local changes, got {theirs:?}"
    );
}

#[gpui::test]
async fn smart_checkout_conflict_accept_yours_writes_the_checked_out_branch(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, mut dialog) = smart_checkout_with_conflicting_stash(cx).await;

    accept_from_conflicts_menu(&mut fixture, &mut dialog, Side::Left);
    wait_for_accepted_file(&mut fixture, "config.txt").await;

    assert_eq!(read_file(root.join("config.txt")), "port = 7070\n");
    assert_smart_restore_columns(&dialog);
    dialog.close();
    fixture
        .wait_for("the conflicts dialog to close", |fixture| {
            open_conflicts(fixture).is_none()
        })
        .await;
}

#[gpui::test]
async fn smart_checkout_conflict_accept_theirs_writes_the_stashed_changes(cx: &mut TestAppContext) {
    let (mut fixture, root, mut dialog) = smart_checkout_with_conflicting_stash(cx).await;

    accept_from_conflicts_menu(&mut fixture, &mut dialog, Side::Right);
    wait_for_accepted_file(&mut fixture, "config.txt").await;

    assert_eq!(read_file(root.join("config.txt")), "port = 5050\n");
    assert_smart_restore_columns(&dialog);
    dialog.close();
    fixture
        .wait_for("the conflicts dialog to close", |fixture| {
            open_conflicts(fixture).is_none()
        })
        .await;
}
