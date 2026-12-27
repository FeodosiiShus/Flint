use super::*;

async fn view_commit(harness: &mut Harness, sha: String, files: &[&str]) {
    let repository = harness.repository();
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            CommitView::open(
                sha,
                repository.downgrade(),
                workspace.weak_handle(),
                None,
                None,
                window,
                cx,
            );
        });
    harness.wait_for_files(files).await;
}

#[gpui::test]
async fn the_commit_view_of_a_rename_shows_both_names(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "old.txt", "a file that is renamed\n", "base");
    git(&root, &["mv", "old.txt", "new.txt"]);
    commit_all(&root, "rename");
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["new.txt", "old.txt"]).await;
}

#[gpui::test]
async fn the_commit_view_of_a_merge_shows_what_the_merge_brought_in(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "base.txt", "base\n", "base");
    git(&root, &["switch", "-q", "-c", "side"]);
    commit_file(&root, "side.txt", "side\n", "side");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "main.txt", "main\n", "main");
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "merge side", "side"],
    );
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["side.txt"]).await;
}

#[gpui::test]
async fn the_commit_view_of_the_first_commit_lists_its_files(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "dir/b.txt", "b\n");
    commit_all(&root, "first");
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["a.txt", "dir/b.txt"]).await;
}
