use super::*;

/// Without the "Git Commit" language, the buffer still loads and committing
/// works: highlighting is optional, it must not block the commit.
#[gpui::test]
async fn commit_works_without_the_git_commit_language(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open_without_commit_languages(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.wait_for_commit_buffer().await;
    harness.set_message("Still commits");
    harness.open_commit_modal().await;
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Still commits");
}
