use std::path::Path;
use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;
use util::test::TempTree;

use super::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, real_git_directory,
};
use crate::branch_refs::RefTarget;
use crate::branches_popup::ref_menu::{MenuAction, run_menu_action};

const LONGER_THAN_A_NOTICE_STAYS: Duration = Duration::from_secs(30);

/// `main` with one commit, and one more commit that is only on `ahead`.
async fn repository_ahead_of_main(cx: &mut TestAppContext) -> (TempTree, String) {
    let directory = real_git_directory(cx, json!({ "project": {} }));
    let root = directory.path().join("project");
    initialize_repository(&root).await;
    commit_file(&root, "base.txt", "base").await;
    git(&root, &["switch", "-q", "-c", "ahead"]).await;
    commit_file(&root, "work.txt", "work").await;
    let tip = git(&root, &["rev-parse", "HEAD"]).await;
    git(&root, &["switch", "-q", "main"]).await;
    (directory, tip)
}

async fn delete_wait_and_restore(
    fixture: &mut GitFixture,
    target: RefTarget,
    message: &str,
    reference: &Path,
) {
    fixture.start(move |context, window, cx| {
        run_menu_action(MenuAction::Delete, context, target, window, cx)
    });
    fixture
        .wait_for(message, |fixture| fixture.reported(message))
        .await;
    assert!(!reference.exists(), "the ref was not deleted");

    fixture
        .cx
        .executor()
        .advance_clock(LONGER_THAN_A_NOTICE_STAYS);
    fixture.cx.run_until_parked();
    fixture.click_action(message, "Restore");
    fixture
        .wait_for("the ref to return", |_| reference.exists())
        .await;
}

#[gpui::test]
async fn restore_of_a_deleted_branch_is_still_offered_later(cx: &mut TestAppContext) {
    let (directory, tip) = repository_ahead_of_main(cx).await;
    let root = directory.path().join("project");
    let mut fixture = GitFixture::open(cx, directory).await;

    delete_wait_and_restore(
        &mut fixture,
        RefTarget::local("ahead"),
        "Deleted Branch: ahead\nUnmerged commits were discarded",
        &root.join(".git/refs/heads/ahead"),
    )
    .await;

    assert_eq!(git(&root, &["rev-parse", "refs/heads/ahead"]).await, tip);
}

#[gpui::test]
async fn restore_of_a_deleted_tag_is_still_offered_later(cx: &mut TestAppContext) {
    let (directory, tip) = repository_ahead_of_main(cx).await;
    let root = directory.path().join("project");
    git(&root, &["tag", "v1", "ahead"]).await;
    git(&root, &["branch", "-q", "-D", "ahead"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    delete_wait_and_restore(
        &mut fixture,
        RefTarget::tag("v1"),
        "Deleted Tag: v1",
        &root.join(".git/refs/tags/v1"),
    )
    .await;

    assert_eq!(git(&root, &["rev-parse", "refs/tags/v1"]).await, tip);
}
