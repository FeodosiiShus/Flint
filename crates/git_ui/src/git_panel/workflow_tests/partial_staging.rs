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
                .read_with(&harness.cx, |panel, _| panel.changes.has_staged_changes())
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
            .read_with(&harness.cx, |panel, _| panel.changes.has_staged_changes())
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

#[gpui::test]
async fn commit_tracked_with_an_empty_index_commits_every_tracked_change(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "first.txt", "base\n", "base");
    commit_file(&root, "second.txt", "base\n", "second");
    write(&root, "first.txt", "changed\n");
    write(&root, "second.txt", "changed\n");
    write(&root, "new.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;
    harness.set_message("Everything tracked");

    harness.commit().await;

    assert_eq!(
        git(&root, &["show", "--name-only", "--format=%s", "HEAD"]),
        "Everything tracked\n\nfirst.txt\nsecond.txt"
    );
    assert_eq!(status(&root), ["?? new.txt"]);
}

#[gpui::test]
async fn the_commit_dialog_names_what_the_index_will_make_it_commit(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
    let fs = fs::FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        util::path!("/project"),
        json!({ ".git": {}, "file.txt": "changed\n" }),
    )
    .await;
    let dot_git = Path::new(util::path!("/project/.git"));
    fs.set_head_and_index_for_repo(dot_git, &[("file.txt", "base\n".to_string())]);
    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = GitPanel::new_test(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        panel
    });
    cx.executor().advance_clock(TIMEOUT);
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(CommitButton.commit_button_title(panel), "Commit Tracked");
    });
    // The index changes without the file watcher reporting it.
    fs.pause_events();
    fs.set_index_for_repo(dot_git, &[("file.txt", "changed\n".to_string())]);

    workspace.update_in(cx, |workspace, window, cx| {
        let focus_handle = workspace.focus_handle(cx);
        window.focus(&focus_handle, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(git::Commit);
    cx.run_until_parked();
    cx.executor().advance_clock(TIMEOUT);
    cx.run_until_parked();

    workspace.read_with(cx, |workspace, cx| {
        assert!(
            workspace
                .active_modal::<crate::commit_modal::CommitModal>(cx)
                .is_some()
        );
    });
    panel.read_with(cx, |panel, _| {
        assert_eq!(CommitButton.commit_button_title(panel), "Commit");
    });
}
