use gpui::TestAppContext;
use serde_json::json;
use util::command::new_command;

use super::ongoing::{OngoingOperationAction, run_ongoing_action};
use super::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, read_file, real_git_directory,
};

#[gpui::test]
async fn abort_merge_names_the_branches_and_warns_resolved_conflicts_are_lost(
    cx: &mut TestAppContext,
) {
    let directory = real_git_directory(cx, json!({ "project": {} }));
    let root = directory.path().join("project");
    initialize_repository(&root).await;
    commit_file(&root, "a.txt", "base").await;
    commit_file(&root, "b.txt", "base").await;
    git(&root, &["switch", "-q", "-c", "feature/x"]).await;
    commit_file(&root, "a.txt", "theirs").await;
    commit_file(&root, "b.txt", "theirs").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "a.txt", "ours").await;
    commit_file(&root, "b.txt", "ours").await;
    let merge = new_command("git")
        .args(["merge", "feature/x"])
        .current_dir(&root)
        .output()
        .await
        .expect("git runs");
    assert!(!merge.status.success(), "the merge was meant to conflict");
    let resolved = "resolved a";
    std::fs::write(root.join("a.txt"), resolved).expect("the resolved file is written");
    git(&root, &["add", "a.txt"]).await;

    let mut fixture = GitFixture::open(cx, directory).await;
    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    fixture
        .wait_for("the Abort Merge question", |fixture| {
            fixture.cx.has_pending_prompt()
        })
        .await;
    assert_eq!(
        fixture.cx.pending_prompt(),
        Some((
            "Abort Merge".to_string(),
            "Stop merging feature/x into main? The conflicts you resolved so far will be lost."
                .to_string()
        ))
    );

    fixture.cx.simulate_prompt_answer("Cancel");
    fixture.cx.run_until_parked();
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "Cancel keeps the merge"
    );
    assert_eq!(read_file(root.join("a.txt")), resolved);
    assert_eq!(
        git(&root, &["diff", "--name-only", "--diff-filter=U"]).await,
        "b.txt"
    );

    fixture.start(|context, window, cx| {
        run_ongoing_action(context, OngoingOperationAction::AbortMerge, window, cx)
    });
    fixture
        .wait_for("the Abort Merge question again", |fixture| {
            fixture.cx.has_pending_prompt()
        })
        .await;
    fixture.cx.simulate_prompt_answer("Abort");
    fixture
        .wait_for("the merge to abort", |fixture| {
            fixture.reported("Merge abort succeeded")
        })
        .await;
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert_eq!(read_file(root.join("a.txt")), "ours");
}
