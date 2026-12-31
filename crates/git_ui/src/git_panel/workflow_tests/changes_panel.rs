use super::*;

#[gpui::test]
async fn the_changes_panel_counts_the_lines_of_new_files(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "new.txt", "one line\n");
    write(&root, "folder/unterminated.txt", "first\nsecond");
    write(&root, "empty.txt", "");
    write(&root, "binary.bin", "\0\n\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(4).await;

    let changes = harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            crate::changes_panel::ChangesPanel::new(workspace, window, cx)
        });
    harness.cx.run_until_parked();

    changes.read_with(&harness.cx, |changes, _| {
        assert_eq!(changes.line_totals(), (3, 0));
    });
}

fn diff_text(harness: &mut Harness) -> String {
    let Some(editor) = harness.active_editor() else {
        return String::new();
    };
    editor.update(&mut harness.cx, |editor, cx| editor.display_text(cx))
}

fn excerpt_file_paths(harness: &mut Harness) -> Vec<String> {
    let diff = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_item_as::<crate::project_diff::ProjectDiff>(cx)
        })
        .expect("the diff is open");
    diff.read_with(&harness.cx, |diff, cx| diff.excerpt_file_paths(cx))
}

fn active_file_path(harness: &Harness) -> Option<String> {
    harness.workspace.read_with(&harness.cx, |workspace, cx| {
        workspace
            .active_item(cx)?
            .project_path(cx)
            .map(|project_path| project_path.path.as_unix_str().to_string())
    })
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("the mode is changed");
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .expect("the file exists")
        .permissions()
        .mode()
        & 0o111
        != 0
}

#[gpui::test]
async fn line_ending_only_changes_get_a_row_saying_why(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\nthree\r\n", "crlf");
    commit_file(&root, "src/edit.txt", "before\n", "edit");
    write(&root, "src/crlf.txt", "one\ntwo\nthree\n");
    write(&root, "src/edit.txt", "after\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the changed line", |harness| {
            diff_text(harness).contains("after\n")
        })
        .await;

    let paths = excerpt_file_paths(&mut harness);
    assert!(
        paths.contains(&"src/crlf.txt".to_string()),
        "every changed file has a row, also the one with only changed line endings: {paths:?}"
    );
    assert!(
        paths.contains(&"src/edit.txt".to_string()),
        "the file with a text change has a row: {paths:?}"
    );
    let text = diff_text(&mut harness);
    assert!(
        text.contains("Only line endings changed"),
        "the row says why it has no lines: {text}"
    );
}

#[cfg(unix)]
#[gpui::test]
async fn permission_only_changes_get_a_row_saying_why(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/greet.ts", "hello\n", "greet");
    commit_file(&root, "src/edit.txt", "before\n", "edit");
    make_executable(&root.join("src/greet.ts"));
    write(&root, "src/edit.txt", "after\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the changed line", |harness| {
            diff_text(harness).contains("after\n")
        })
        .await;

    let paths = excerpt_file_paths(&mut harness);
    assert!(
        paths.contains(&"src/greet.ts".to_string()),
        "every changed file has a row, also the one with only changed permissions: {paths:?}"
    );
    assert!(
        paths.contains(&"src/edit.txt".to_string()),
        "the file with a text change has a row: {paths:?}"
    );
    let text = diff_text(&mut harness);
    assert!(
        text.contains("No text changes"),
        "the row says why it has no lines: {text}"
    );
}

#[cfg(unix)]
fn open_changes_panel(harness: &mut Harness) {
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            let panel = crate::changes_panel::ChangesPanel::new(workspace, window, cx);
            workspace.add_panel(panel, window, cx);
            workspace.open_panel::<crate::changes_panel::ChangesPanel>(window, cx);
        });
    harness.cx.run_until_parked();
}

#[cfg(unix)]
fn click_changes_row(harness: &mut Harness, repo_path: &str) {
    let selector = format!("git_changes_entry_{repo_path}");
    let bounds = harness
        .cx
        .debug_bounds_with_prefix(&selector)
        .into_iter()
        .find(|(name, _)| *name == selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("{selector} is rendered"));
    harness
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    harness.cx.run_until_parked();
}

#[cfg(unix)]
fn focus_diff_editor(harness: &mut Harness) {
    let editor = harness.active_editor().expect("the diff is open");
    editor.update_in(&mut harness.cx, |editor, window, cx| {
        editor.focus_handle(cx).focus(window, cx);
    });
    harness.cx.run_until_parked();
}

#[cfg(unix)]
#[gpui::test]
async fn staging_and_restoring_work_from_a_row_without_text_changes(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    commit_file(&root, "src/greet.ts", "hello\n", "greet");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    make_executable(&root.join("src/greet.ts"));
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    open_changes_panel(&mut harness);

    // Stage the line-ending change from its row, the way the user does.
    click_changes_row(&mut harness, "src/crlf.txt");
    // The click opens a fresh diff whose files load from git in the
    // background; wait until the clicked file's row is there.
    harness
        .wait_for("the clicked file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/crlf.txt")
        })
        .await;
    assert_eq!(
        active_file_path(&harness).as_deref(),
        Some("src/crlf.txt"),
        "a click on the row goes to it"
    );
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(git::ToggleStaged);
    harness
        .wait_for_status(&root, &[" M src/greet.ts", "M  src/crlf.txt"])
        .await;

    // Restore the permission change from its row.
    click_changes_row(&mut harness, "src/greet.ts");
    harness
        .wait_for("the restored file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/greet.ts")
        })
        .await;
    assert_eq!(
        active_file_path(&harness).as_deref(),
        Some("src/greet.ts"),
        "a click on the row goes to it"
    );
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(git::Restore);
    harness.wait_for_status(&root, &["M  src/crlf.txt"]).await;
    assert!(
        !is_executable(&root.join("src/greet.ts")),
        "restoring the row took the changed permission back"
    );
}

#[gpui::test]
async fn unstaged_changes_show_a_row_for_a_file_without_changed_lines(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    commit_file(&root, "src/edit.txt", "before\n", "edit");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    write(&root, "src/edit.txt", "after\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness
        .show(
            zed_actions::git::ViewUnstagedChanges,
            &["src/crlf.txt", "src/edit.txt"],
        )
        .await;
    harness
        .wait_for("the unstaged reason row", |harness| {
            diff_text(harness).contains("Only line endings changed")
        })
        .await;
    let text = diff_text(&mut harness);
    assert!(
        text.contains("Only line endings changed"),
        "the unstaged row says why it has no lines: {text}"
    );
}

#[gpui::test]
async fn a_file_that_gains_changed_lines_loses_its_reason_row(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the reason row", |harness| {
            diff_text(harness).contains("Only line endings changed")
        })
        .await;

    // A real text change appears: the reason row is replaced by the lines.
    write(&root, "src/crlf.txt", "one\nchanged\n");
    harness
        .wait_for("the changed line", |harness| {
            diff_text(harness).contains("changed\n")
        })
        .await;
    harness
        .wait_for("the reason row gone", |harness| {
            !diff_text(harness).contains("Only line endings changed")
        })
        .await;
    let text = diff_text(&mut harness);
    assert!(
        !text.contains("Only line endings changed"),
        "the reason is gone once the file shows lines: {text}"
    );
}

#[gpui::test]
async fn the_header_counts_a_line_ending_change_the_way_git_counts_it(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\nthree\r\n", "crlf");
    commit_file(&root, "src/edit.txt", "before\n", "edit");
    write(&root, "src/crlf.txt", "one\ntwo\nthree\n");
    write(&root, "src/edit.txt", "after\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    // The Changes list counts the line-ending change as +3 −3.
    let changes = harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            crate::changes_panel::ChangesPanel::new(workspace, window, cx)
        });
    harness.cx.run_until_parked();
    let (panel_added, panel_deleted) =
        changes.read_with(&harness.cx, |changes, _| changes.line_totals());
    assert_eq!(
        (panel_added, panel_deleted),
        (4, 4),
        "the Changes list counts every rewritten line: 3 for the endings, 1 for the edit"
    );

    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the changed line", |harness| {
            diff_text(harness).contains("after\n")
        })
        .await;
    let diff = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_item_as::<crate::project_diff::ProjectDiff>(cx)
        })
        .expect("the diff is open");
    let (added, deleted) = diff.read_with(&harness.cx, |diff, cx| diff.calculate_changed_lines(cx));
    assert_eq!(
        (added, deleted),
        (panel_added, panel_deleted),
        "the diff header agrees with the Changes list"
    );
    assert_eq!(
        (added, deleted),
        (4, 4),
        "the line-ending file counts its 3 lines, the edit its 1"
    );
}

#[gpui::test]
async fn a_staged_file_with_lines_is_not_folded_behind_a_reason(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/edit.txt", "before\n", "edit");
    write(&root, "src/edit.txt", "staged\n");
    git(&root, &["add", "src/edit.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;

    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the staged line", |harness| {
            diff_text(harness).contains("staged\n")
        })
        .await;

    let text = diff_text(&mut harness);
    assert!(
        !text.contains("No text changes"),
        "a file with staged lines shows them, not a reason: {text}"
    );
}

#[gpui::test]
async fn a_branch_diff_shows_a_row_for_a_file_without_changed_lines(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    publish(&root);
    git(&root, &["switch", "-q", "-c", "feature"]);
    write(&root, "src/crlf.txt", "one\ntwo\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;

    harness.show(DeployBranchDiff, &["src/crlf.txt"]).await;
    harness
        .wait_for("the branch reason row", |harness| {
            diff_text(harness).contains("Only line endings changed")
        })
        .await;
    let text = diff_text(&mut harness);
    assert!(
        text.contains("Only line endings changed"),
        "the branch diff row says why it has no lines: {text}"
    );
}
