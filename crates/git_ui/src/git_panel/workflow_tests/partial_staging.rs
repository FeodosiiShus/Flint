use super::*;

fn two_changes(root: &Path) -> (String, String) {
    let lines = (1..=30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    commit_file(root, "file.txt", &lines, "base");
    let first_only = lines.replace("line 1\n", "first change\n");
    let both = first_only.replace("line 30\n", "last change\n");
    (first_only, both)
}

#[gpui::test]
async fn staging_one_hunk_and_committing_leaves_the_other_hunk_uncommitted(
    cx: &mut TestAppContext,
) {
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
    harness.place_cursor_on_first_row();

    harness.cx.dispatch_action(git::ToggleStaged);
    harness.wait_for_status(&root, &["MM file.txt"]).await;
    harness
        .wait_for("the panel to see the staged hunk", |harness| {
            harness
                .panel
                .read_with(&harness.cx, |panel, _| panel.has_staged_changes())
        })
        .await;
    harness.set_message("First hunk");
    harness.commit().await;

    let committed = git(&root, &["show", "HEAD:file.txt"]);
    assert!(committed.starts_with("first change\n"), "{committed}");
    assert!(committed.ends_with("line 30"), "{committed}");
    assert_eq!(read(&root, "file.txt"), changed);
    assert_eq!(status(&root), [" M file.txt"]);
}

#[gpui::test]
async fn a_commit_keeps_a_staged_hunk_apart_before_the_panel_sees_it(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    let (first_only, both) = two_changes(&root);
    write(&root, "file.txt", &both);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    // Holds back every status scan, so that the panel keeps what it saw before the staging.
    let (finish_job, job_finished) = futures::channel::oneshot::channel::<()>();
    let running_job = harness
        .repository()
        .update(&mut harness.cx, |repository, _| {
            repository.send_job("blocked", None, move |_, _| job_finished)
        });
    write(&root, "file.txt", &first_only);
    git(&root, &["add", "file.txt"]);
    write(&root, "file.txt", &both);
    harness.set_message("First hunk");
    harness.open_commit_modal().await;
    assert!(
        !harness
            .panel
            .read_with(&harness.cx, |panel, _| panel.has_staged_changes())
    );

    harness.click(COMMIT_BUTTON);
    finish_job.send(()).expect("the job is still running");
    running_job
        .await
        .expect("the job completes")
        .expect("the job is not cancelled");
    harness.wait_for_idle().await;

    assert_eq!(
        git(&root, &["show", "HEAD:file.txt"]),
        first_only.trim_end()
    );
    assert_eq!(read(&root, "file.txt"), both);
    assert_eq!(status(&root), [" M file.txt"]);
}
