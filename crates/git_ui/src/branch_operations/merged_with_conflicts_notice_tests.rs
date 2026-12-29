use std::path::{Path, PathBuf};

use gpui::{AnyWindowHandle, Entity, TestAppContext};
use merge_diff::Side;
use serde_json::json;

use super::branch_notification::BranchNotification;
use super::ongoing::{OngoingOperationAction, run_ongoing_action};
use super::operation_tests::{GitFixture, git, initialize_repository, real_git_directory};
use crate::branch_refs::RefTarget;
use crate::branches_popup::ref_menu::{MenuAction, run_menu_action};
use crate::merge_tool::conflicts_dialog::test_driver::{OpenConflictsDialog, find_open_dialog};

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_OTHER: &str = "uno\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const MERGED_WITH_CONFLICTS: &str = "topic Merged with Conflicts";
const PENDING_UNRESOLVED: &str = "Pending Unresolved conflicts";
const RESOLVE_LABEL: &str = "Resolve\u{2026}";

async fn commit_content(directory: &Path, name: &str, content: &str, message: &str) {
    std::fs::write(directory.join(name), content).expect("the file is written");
    git(directory, &["add", name]).await;
    git(directory, &["commit", "-q", "-m", message]).await;
}

async fn conflicted_merge(cx: &mut TestAppContext) -> (GitFixture, PathBuf) {
    let directory = real_git_directory(cx, json!({}));
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("project");
    initialize_repository(&root).await;
    commit_content(&root, "file.txt", BASE, "base").await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_content(&root, "file.txt", FIRST_LINE_OTHER, "ours").await;
    git(&root, &["branch", "-q", "spare"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    fixture.start(|context, window, cx| {
        run_menu_action(
            MenuAction::MergeIntoCurrent,
            context,
            RefTarget::local("topic"),
            window,
            cx,
        )
    });
    fixture.cx.run_until_parked();
    (fixture, root)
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

async fn answer(fixture: &mut GitFixture, button: &str) {
    fixture
        .wait_for("the confirmation", |fixture| {
            fixture.cx.has_pending_prompt()
        })
        .await;
    fixture.cx.simulate_prompt_answer(button);
    fixture.cx.run_until_parked();
}

fn find_notification(fixture: &GitFixture, title: &str) -> Option<Entity<BranchNotification>> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .find(|notification| notification.read(cx).notice().title.as_deref() == Some(title))
    })
}

fn notification_action_index(fixture: &GitFixture, title: &str, label: &str) -> Option<usize> {
    let notification = find_notification(fixture, title)?;
    notification.read_with(&fixture.cx, |notification, _| {
        notification
            .notice()
            .actions
            .iter()
            .position(|action| action.label.as_ref() == label)
    })
}

fn click_notification_action(fixture: &mut GitFixture, title: &str, label: &str) {
    let notification =
        find_notification(fixture, title).unwrap_or_else(|| panic!("no notification {title:?}"));
    let index = notification
        .read_with(&fixture.cx, |notification, _| {
            notification
                .notice()
                .actions
                .iter()
                .position(|action| action.label.as_ref() == label)
        })
        .unwrap_or_else(|| panic!("{title:?} has no action {label:?}"));
    notification.update_in(&mut fixture.cx, |notification, window, cx| {
        notification.invoke_action(index, window, cx);
    });
    fixture.cx.run_until_parked();
}

async fn finish_open_conflicts(fixture: &mut GitFixture, root: &Path) {
    fixture
        .wait_for("the merge to finish", |fixture| {
            match open_conflicts(fixture) {
                Some(mut dialog) => {
                    if dialog.unresolved_files().is_empty() && !dialog.resolved_files().is_empty() {
                        dialog.accept_and_finish();
                    } else {
                        dialog.accept(Side::Left);
                    }
                    false
                }
                None => !root.join(".git/MERGE_HEAD").exists(),
            }
        })
        .await;
}

#[gpui::test]
async fn aborting_the_merge_dismisses_the_merged_with_conflicts_notification(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicted_merge(cx).await;

    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notification", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
        })
        .await;
    assert!(
        notification_action_index(&fixture, MERGED_WITH_CONFLICTS, RESOLVE_LABEL).is_some(),
        "the notification offers no {RESOLVE_LABEL:?} action"
    );
    assert!(root.join(".git/MERGE_HEAD").exists());

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    fixture
        .wait_for("the merge abort", |fixture| {
            fixture.reported("Merge abort succeeded")
        })
        .await;
    fixture.cx.run_until_parked();
    fixture
        .wait_for(
            "the merged with conflicts notification to close",
            |fixture| !fixture.reported(MERGED_WITH_CONFLICTS),
        )
        .await;

    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert!(
        !fixture.reported(MERGED_WITH_CONFLICTS),
        "the merged with conflicts notification stayed after Abort Merge"
    );
}

#[gpui::test]
async fn finishing_the_merge_from_another_entry_dismisses_the_merged_with_conflicts_notification(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicted_merge(cx).await;

    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notification", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
        })
        .await;
    assert!(root.join(".git/MERGE_HEAD").exists());

    fixture.start(|context, window, cx| {
        run_menu_action(
            MenuAction::MergeIntoCurrent,
            context,
            RefTarget::local("spare"),
            window,
            cx,
        )
    });
    fixture.cx.run_until_parked();
    fixture
        .wait_for("the unfinished merge notice", |fixture| {
            fixture.reported("Cannot Merge")
        })
        .await;
    click_notification_action(&mut fixture, "Cannot Merge", RESOLVE_LABEL);
    finish_open_conflicts(&mut fixture, &root).await;
    fixture.cx.run_until_parked();
    fixture
        .wait_for(
            "the merged with conflicts notification to close",
            |fixture| !fixture.reported(MERGED_WITH_CONFLICTS),
        )
        .await;

    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert!(
        !fixture.reported(MERGED_WITH_CONFLICTS),
        "the merged with conflicts notification stayed after the merge finished"
    );
}

#[gpui::test]
async fn aborting_the_merge_dismisses_the_pending_unresolved_conflicts_notification(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = conflicted_merge(cx).await;

    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the merged with conflicts notification", |fixture| {
            fixture.reported(MERGED_WITH_CONFLICTS)
        })
        .await;
    click_notification_action(&mut fixture, MERGED_WITH_CONFLICTS, RESOLVE_LABEL);
    fixture
        .wait_for("the conflicts dialog to reopen", |fixture| {
            open_conflicts(fixture).is_some()
        })
        .await;
    close_conflicts(&mut fixture).await;
    fixture
        .wait_for("the pending unresolved conflicts notification", |fixture| {
            fixture.reported(PENDING_UNRESOLVED)
        })
        .await;
    assert!(
        notification_action_index(&fixture, PENDING_UNRESOLVED, RESOLVE_LABEL).is_some(),
        "the pending notification offers no {RESOLVE_LABEL:?} action"
    );

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    answer(&mut fixture, "Abort").await;
    fixture
        .wait_for("the merge abort", |fixture| {
            fixture.reported("Merge abort succeeded")
        })
        .await;
    fixture.cx.run_until_parked();
    fixture
        .wait_for(
            "the pending unresolved conflicts notification to close",
            |fixture| !fixture.reported(PENDING_UNRESOLVED),
        )
        .await;

    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert!(
        !fixture.reported(PENDING_UNRESOLVED),
        "the pending unresolved conflicts notification stayed after Abort Merge"
    );
}
