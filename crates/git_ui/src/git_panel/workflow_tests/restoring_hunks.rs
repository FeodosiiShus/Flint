use super::*;

#[gpui::test]
async fn restoring_a_hunk_in_the_unstaged_diff_keeps_what_is_staged(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "committed\n", "base");
    write(&root, "file.txt", "staged\n");
    git(&root, &["add", "file.txt"]);
    write(&root, "file.txt", "unstaged\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness
        .show(zed_actions::git::ViewUnstagedChanges, &["file.txt"])
        .await;

    let buffer = restore_first_hunk(&mut harness, "staged\n").await;
    let saved = harness.project.update(&mut harness.cx, |project, cx| {
        project.save_buffer(buffer, cx)
    });
    saved.await.expect("the file is saved");

    assert_eq!(read(&root, "file.txt"), "staged\n");
    assert_eq!(status(&root), ["M  file.txt"]);
}

#[gpui::test]
async fn restoring_a_hunk_in_the_uncommitted_diff_leaves_the_other_hunk(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    let lines = (1..=30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    commit_file(&root, "file.txt", &lines, "base");
    let changed = lines
        .replace("line 1\n", "first change\n")
        .replace("line 30\n", "last change\n");
    write(&root, "file.txt", &changed);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    let expected = lines.replace("line 30\n", "last change\n");

    let buffer = restore_first_hunk(&mut harness, &expected).await;
    let saved = harness.project.update(&mut harness.cx, |project, cx| {
        project.save_buffer(buffer, cx)
    });
    saved.await.expect("the file is saved");

    assert_eq!(read(&root, "file.txt"), expected);
}
