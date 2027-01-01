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
async fn click_changes_row(harness: &mut Harness, repo_path: &str) {
    let selector = format!("git_changes_entry_{repo_path}");
    let bounds_selector = selector.clone();
    harness
        .wait_for(&selector, |harness| {
            harness.cx.update(|window, _| window.refresh());
            harness.cx.run_until_parked();
            harness
                .cx
                .debug_bounds_with_prefix(&bounds_selector)
                .into_iter()
                .any(|(name, _)| name == bounds_selector)
        })
        .await;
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
    click_changes_row(&mut harness, "src/crlf.txt").await;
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

    // The same row unstages it again: Toggle Staged on a fully staged file
    // with no lines to show unstages the whole file.
    click_changes_row(&mut harness, "src/crlf.txt").await;
    harness
        .wait_for("the staged file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/crlf.txt")
        })
        .await;
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(git::ToggleStaged);
    harness
        .wait_for_status(&root, &[" M src/crlf.txt", " M src/greet.ts"])
        .await;

    // Restore the line-ending change from its row: the file goes back to
    // HEAD on disk, line endings included.
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(git::Restore);
    harness.wait_for_status(&root, &[" M src/greet.ts"]).await;
    assert_eq!(
        std::fs::read_to_string(root.join("src/crlf.txt")).expect("the file is read back"),
        "one\r\ntwo\r\n",
        "restoring the row put the committed line endings back"
    );

    // Restore a change that is both staged and unstaged: stage the
    // line-ending change, rewrite the endings again in the worktree, and
    // Restore from the row brings the file back to HEAD anyway.
    write(&root, "src/crlf.txt", "one\ntwo\n");
    git(&root, &["add", "src/crlf.txt"]);
    harness.wait_for_changes(2).await;
    write(&root, "src/crlf.txt", "one\r\ntwo\r\n");
    harness
        .wait_for_status(&root, &[" M src/greet.ts", "MM src/crlf.txt"])
        .await;
    click_changes_row(&mut harness, "src/crlf.txt").await;
    harness
        .wait_for("the staged and unstaged file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/crlf.txt")
        })
        .await;
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(git::Restore);
    harness.wait_for_status(&root, &[" M src/greet.ts"]).await;
    assert_eq!(
        std::fs::read_to_string(root.join("src/crlf.txt")).expect("the file is read back"),
        "one\r\ntwo\r\n",
        "restoring a staged and unstaged row took both changes back"
    );

    // Restore the permission change from its row.
    click_changes_row(&mut harness, "src/greet.ts").await;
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
    harness.wait_for_status(&root, &[]).await;
    assert!(
        !is_executable(&root.join("src/greet.ts")),
        "restoring the row took the changed permission back"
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
async fn a_file_staged_then_put_back_to_head_still_has_its_row(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/aaa.txt", "before\n", "edit");
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    write(&root, "src/aaa.txt", "staged\n");
    git(&root, &["add", "src/aaa.txt"]);
    // The worktree copy goes back to HEAD text without unstaging: against
    // HEAD nothing changed (the primary diff is empty), but against the
    // index it did. The excerpt ranges come from the primary diff alone.
    write(&root, "src/aaa.txt", "before\n");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the reason rows", |harness| {
            diff_text(harness).contains("No text changes")
                && diff_text(harness).contains("Only line endings changed")
        })
        .await;
    let paths = excerpt_file_paths(&mut harness);
    assert!(
        paths.contains(&"src/aaa.txt".to_string()),
        "the staged-then-reverted file has a row: {paths:?}"
    );
    assert!(
        paths.contains(&"src/crlf.txt".to_string()),
        "the line-ending file has a row: {paths:?}"
    );

    // Toggling Staged on that row stages the revert (the file then matches
    // the index again).
    focus_diff_editor(&mut harness);
    harness.place_cursor_on_first_row();
    assert_eq!(
        active_file_path(&harness).as_deref(),
        Some("src/aaa.txt"),
        "the cursor is on the staged-then-reverted file's row"
    );
    harness.cx.dispatch_action(git::ToggleStaged);
    harness.wait_for_status(&root, &[" M src/crlf.txt"]).await;
    assert_eq!(
        git(&root, &["diff", "--cached", "--numstat"]),
        "",
        "staging the row cleared the staged change"
    );
    write(&root, "src/crlf.txt", "one\r\ntwo\r\n");
    harness.wait_for_status(&root, &[]).await;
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

    // Restore in this view has nothing to restore from disk for such a row:
    // it must not discard the unstaged change (or the file) — the editor's
    // hunk restore sees no hunks and does nothing. Clicking the toolbar's
    // Restore button says the same by staying on disk unchanged.
    harness.place_cursor_on_first_row();
    harness.cx.dispatch_action(git::Restore);
    harness.cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(root.join("src/crlf.txt")).expect("the file is read back"),
        "one\ntwo\n",
        "Restore in Unstaged Changes left the row's file alone"
    );
    assert_eq!(
        status(&root),
        [" M src/crlf.txt".to_string(), " M src/edit.txt".to_string()]
    );
    assert!(
        diff_text(&mut harness).contains("Only line endings changed"),
        "the row is still there after the no-op Restore"
    );
}

fn toolbar_button_bounds(harness: &mut Harness, label: &str) -> gpui::Bounds<gpui::Pixels> {
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    harness
        .cx
        .debug_bounds_with_prefix(label)
        .into_iter()
        .find(|(name, _)| *name == label)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("{label} is rendered"))
}

/// The app adds the diff's toolbar in `zed`; this test window has none, so
/// add the one this test clicks on.
fn add_project_diff_toolbar(harness: &mut Harness) {
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            let toolbar = cx.new(|cx| crate::project_diff::ProjectDiffToolbar::new(workspace, cx));
            let pane = workspace.active_pane().clone();
            pane.update(cx, |pane, cx| {
                pane.toolbar().update(cx, |toolbar_view, cx| {
                    toolbar_view.add_item(toolbar, window, cx);
                });
            });
        });
    harness.cx.run_until_parked();
}

#[cfg(unix)]
#[gpui::test]
async fn the_toolbar_buttons_act_on_a_row_without_changed_lines(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    commit_file(&root, "src/greet.ts", "hello\n", "greet");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    make_executable(&root.join("src/greet.ts"));
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    add_project_diff_toolbar(&mut harness);
    open_changes_panel(&mut harness);

    // The Stage button on the row stages the whole file.
    click_changes_row(&mut harness, "src/crlf.txt").await;
    harness
        .wait_for("the clicked file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/crlf.txt")
        })
        .await;
    focus_diff_editor(&mut harness);
    harness.wait_for_button("stage").await;
    let bounds = toolbar_button_bounds(&mut harness, "stage");
    harness
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    harness
        .wait_for_status(&root, &[" M src/greet.ts", "M  src/crlf.txt"])
        .await;

    // The Unstage button on the same row unstages it again.
    click_changes_row(&mut harness, "src/crlf.txt").await;
    harness
        .wait_for("the staged file's row", |harness| {
            active_file_path(harness).as_deref() == Some("src/crlf.txt")
        })
        .await;
    focus_diff_editor(&mut harness);
    harness.wait_for_button("unstage").await;
    let bounds = toolbar_button_bounds(&mut harness, "unstage");
    harness
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    harness
        .wait_for_status(&root, &[" M src/crlf.txt", " M src/greet.ts"])
        .await;
    assert_eq!(
        std::fs::read_to_string(root.join("src/crlf.txt")).expect("the file is read back"),
        "one\ntwo\n",
        "the toolbar Buttons staged and unstaged the row's file"
    );
}

#[gpui::test]
async fn a_selection_over_several_files_acts_on_its_hunks(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "src/a.txt", "привет 🐙\n", "lines");
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    write(&root, "src/a.txt", "пока 🐙\n");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("both files", |harness| {
            let text = diff_text(harness);
            text.contains("пока") && text.contains("Only line endings changed")
        })
        .await;

    // The selection ends in the file without changed lines.
    focus_diff_editor(&mut harness);
    harness.cx.dispatch_action(editor::actions::SelectAll);
    harness.cx.dispatch_action(git::ToggleStaged);
    harness
        .wait_for_status(&root, &[" M src/crlf.txt", "M  src/a.txt"])
        .await;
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
async fn switching_repository_removes_the_previous_reason_rows(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    commit_file(&root, "src/crlf.txt", "one\r\ntwo\r\n", "crlf");
    commit_file(&second, "src/other.txt", "other\n", "other");
    write(&root, "src/crlf.txt", "one\ntwo\n");
    write(&second, "src/other.txt", "changed\n");
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.wait_for_changes(1).await;
    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness
        .wait_for("the reason row", |harness| {
            diff_text(harness).contains("Only line endings changed")
        })
        .await;

    // Switch the open diff to the other repository, the way the panel does.
    let other = harness.repository_at("second");
    let diff = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_item_as::<crate::project_diff::ProjectDiff>(cx)
        })
        .expect("the diff is open");
    diff.update(&mut harness.cx, |diff, cx| diff.set_repo(Some(other), cx));
    harness.activate_repository("second");
    harness
        .wait_for("the other repository's line", |harness| {
            diff_text(harness).contains("changed\n")
        })
        .await;
    let text = diff_text(&mut harness);
    assert!(
        !text.contains("Only line endings changed") && !text.contains("one\n"),
        "the previous repository's reason row is gone: {text}"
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
