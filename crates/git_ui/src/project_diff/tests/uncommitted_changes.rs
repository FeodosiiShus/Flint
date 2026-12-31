use editor::test::editor_test_context::EditorTestContext;
use git::status::StatusCode;
use multi_buffer::MultiBufferOffset;
use project::Fs as _;
use settings::{AutosaveSetting, KeybindSource, KeymapFile};
use std::time::Duration;

use super::*;

fn repeated(word: &str, lines: usize) -> String {
    (0..lines).map(|_| format!("{word}\n")).collect()
}

#[gpui::test]
async fn an_already_open_empty_diff_starts_at_the_conflict_after_a_merge(cx: &mut TestAppContext) {
    init_test(cx);

    let ours = repeated("ours", 80);
    let base = repeated("base", 80);
    let theirs = repeated("theirs", 80);
    let other = "other base\n";

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "file.txt": ours.clone(),
            "other.txt": other,
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[("file.txt", ours.clone()), ("other.txt", other.to_string())],
    );

    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    cx.run_until_parked();

    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();
    let diff = workspace.update(cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    assert!(diff.read_with(cx, |diff, cx| { diff.multibuffer(cx).read(cx).is_empty() }));

    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    fs.insert_file(
        Path::new(util::path!("/project/file.txt")),
        format!("intermediate\n{ours}").into_bytes(),
    )
    .await;
    fs.insert_file(
        Path::new(util::path!("/project/other.txt")),
        b"other changed\n".to_vec(),
    )
    .await;
    fs.set_status_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("file.txt", StatusCode::Modified.worktree()),
            ("other.txt", StatusCode::Modified.worktree()),
        ],
    );
    cx.run_until_parked();

    fs.set_conflict_for_repo(
        Path::new(util::path!("/project/.git")),
        "file.txt",
        Some(base.as_str()),
        Some(ours.as_str()),
        Some(theirs.as_str()),
    );
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();

    let editor = diff.read_with(cx, |diff, cx| diff.editor(cx).read(cx).rhs_editor().clone());
    let text = editor.read_with(cx, |editor, cx| {
        editor.buffer().read(cx).snapshot(cx).text()
    });
    assert!(
        text.contains("<<<<<<<"),
        "the diff shows the conflict: {text}"
    );
    let scroll_y = editor.update_in(cx, |editor, window, cx| {
        editor.snapshot(window, cx).scroll_position().y
    });
    assert_eq!(
        scroll_y, 0.0,
        "the Uncommitted Changes tab starts at the top of the conflict"
    );
    let mut editor_cx = EditorTestContext::for_editor_in(editor, cx).await;
    editor_cx.assert_editor_selections(vec![0..0]);
}

#[gpui::test]
async fn removing_the_file_under_the_cursor_keeps_the_scrolled_view(cx: &mut TestAppContext) {
    init_test(cx);

    let long_a = repeated("a", 300);
    let long_b = repeated("b", 300);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "a.txt": long_a,
            "b.txt": long_b,
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[("a.txt", "a0\n".to_string()), ("b.txt", "b0\n".to_string())],
    );

    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    cx.run_until_parked();
    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let diff = workspace.update(cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    let editor = diff.read_with(cx, |diff, cx| diff.editor(cx).read(cx).rhs_editor().clone());
    let path_b = project.read_with(cx, |project, cx| {
        project
            .find_project_path(Path::new(util::path!("/project/b.txt")), cx)
            .expect("b.txt belongs to the project")
    });
    diff.update_in(cx, |diff, window, cx| {
        diff.move_to_project_path(&path_b, window, cx);
    });
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let before = editor.update_in(cx, |editor, window, cx| {
        editor.snapshot(window, cx).scroll_position().y
    });
    assert!(
        before > 0.0,
        "the diff scrolled to the file under the cursor, got {before}"
    );

    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[("a.txt", "a0\n".to_string()), ("b.txt", repeated("b", 300))],
    );
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let after = editor.update_in(cx, |editor, window, cx| {
        editor.snapshot(window, cx).scroll_position().y
    });
    assert!(
        after > 0.0,
        "removing the cursor's file should keep the scrolled view, got {after}"
    );
}

fn disk_text(fs: &Arc<FakeFs>, path: &str) -> String {
    String::from_utf8(fs.read_file_sync(path).expect("the file is on disk")).expect("text")
}

fn file_on_disk(fs: &Arc<FakeFs>, path: &str) -> bool {
    fs.read_file_sync(path).is_ok()
}

/// Opens "Uncommitted Changes" the way the user does, with three files that
/// each differ from HEAD by one line: an older edit, a hunk to restore, and a
/// file to type in.
async fn open_uncommitted_changes(
    cx: &mut TestAppContext,
) -> (
    Arc<FakeFs>,
    VisualTestContext,
    Entity<Editor>,
    Entity<ProjectDiff>,
    Entity<Workspace>,
) {
    init_test(cx);

    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(AutosaveSetting::AfterDelay {
                    milliseconds: 500.into(),
                });
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "edited.txt": "older edit here\n",
            "restored.txt": "RESTORED\n",
            "typed.txt": "origXinal\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("edited.txt", "older edit\n".to_owned()),
            ("restored.txt", "restored\n".to_owned()),
            ("typed.txt", "original\n".to_owned()),
        ],
    );

    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(&cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the window is open");
    cx.run_until_parked();

    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let diff = workspace.update(&mut cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    let editor = diff.read_with(&cx, |diff, cx| {
        diff.editor(cx).read(cx).rhs_editor().clone()
    });

    // Separate undo steps per edit, as after a pause in real use (the
    // multibuffer groups edits within 300ms; the scheduler clock does not
    // move the real-clock transaction timestamps).
    diff.update(&mut cx, |diff, cx| {
        diff.multibuffer(cx).update(cx, |multibuffer, cx| {
            multibuffer.set_group_interval(Duration::ZERO, cx)
        });
    });

    (fs, cx, editor, diff, workspace)
}

fn editor_text(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| {
        editor.buffer().read(cx).snapshot(cx).text()
    })
}

fn offset_of(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in multibuffer text {haystack:?}"))
}

#[gpui::test]
async fn undo_after_saving_a_restored_hunk_brings_the_hunk_back(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // An older edit in another file of the same tab. Undo must never silently
    // walk past the restore into this edit.
    let edited_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "older edit here");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections
                .select_ranges([MultiBufferOffset(edited_start)..MultiBufferOffset(edited_start)]);
        });
    });
    editor_cx.simulate_input("OLDER");
    editor_cx.run_until_parked();

    // Restore the hunk of restored.txt, the way the user does.
    let restored_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "RESTORED");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([
                MultiBufferOffset(restored_start)..MultiBufferOffset(restored_start)
            ]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();

    // Save everything, as with Cmd+S.
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "OLDERolder edit here\n"
    );

    // Undo brings the restored hunk back...
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n",
        "the undone hunk is not written at once"
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "RESTORED\n",
        "undo after the save brings the restored hunk back"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "OLDERolder edit here\n",
        "undo does not touch the older edit in the other file"
    );

    // ...and redo makes it disappear again.
    cx.simulate_keystrokes("cmd-shift-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "OLDERolder edit here\n"
    );
}

#[gpui::test]
async fn edits_and_restored_hunks_in_uncommitted_changes_autosave_after_delay(
    cx: &mut TestAppContext,
) {
    let (fs, mut cx, editor, _diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Type in the diff, as a user would.
    let typed_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "origXinal");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            let cursor = typed_start + 4;
            selections.select_ranges([MultiBufferOffset(cursor)..MultiBufferOffset(cursor)]);
        });
    });
    editor_cx.simulate_input("X");
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "nothing is saved before the delay passes"
    );

    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n",
        "the edit is autosaved half a second after the last edit"
    );

    // A restored hunk is an edit too, and gets the same delay.
    let restored_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "RESTORED");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([
                MultiBufferOffset(restored_start)..MultiBufferOffset(restored_start)
            ]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "RESTORED\n",
        "the restore is not saved before the delay passes"
    );

    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n",
        "the restored hunk is autosaved half a second later"
    );
}

#[gpui::test]
async fn a_refresh_of_the_diff_does_not_delay_the_autosave(cx: &mut TestAppContext) {
    let (fs, mut cx, editor, _diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    let typed_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "origXinal");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            let cursor = typed_start + 4;
            selections.select_ranges([MultiBufferOffset(cursor)..MultiBufferOffset(cursor)]);
        });
    });
    editor_cx.simulate_input("X");
    editor_cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_millis(250));
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "nothing is saved before the delay passes"
    );

    // Refresh the diff without touching typed.txt: edited.txt now matches
    // HEAD, so the view reshapes its excerpts.
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("edited.txt", "older edit here\n".to_owned()),
            ("restored.txt", "restored\n".to_owned()),
            ("typed.txt", "original\n".to_owned()),
        ],
    );
    editor_cx.run_until_parked();

    // The refresh must actually have reshaped the view (edited.txt is gone),
    // otherwise this would pass even if a refresh restarted the delay.
    let text = editor_text(&editor, &mut editor_cx.cx);
    assert!(
        !text.contains("older edit here"),
        "the refresh removed edited.txt from the view: {text:?}"
    );
    assert!(
        text.contains("origXXinal"),
        "the typed edit is still shown after the refresh: {text:?}"
    );

    cx.executor().advance_clock(Duration::from_millis(250));
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n",
        "a refresh of the diff is not an edit and does not restart the autosave delay"
    );
}

fn bind_shipped_keymaps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut bindings =
            KeymapFile::load_asset_allow_partial_failure("keymaps/default-macos.json", cx)
                .expect("the shipped keymap should load");
        for binding in &mut bindings {
            binding.set_meta(KeybindSource::Default.meta());
        }
        cx.bind_keys(bindings);
    });
}

/// The reported case: the restored hunk is the only file, so after the save
/// the diff is empty, the editor is not rendered, and only the wrapper has
/// focus. ⌘Z must still reach the view through the shipped keymap.
#[gpui::test]
async fn undo_after_saving_the_only_restored_hunk_brings_it_back_with_cmd_z(
    cx: &mut TestAppContext,
) {
    bind_shipped_keymaps(cx);
    init_test(cx);

    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(AutosaveSetting::AfterDelay {
                    milliseconds: 500.into(),
                });
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "only.txt": "RESTORED\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[("only.txt", "restored\n".to_owned())],
    );

    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(&cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the window is open");
    cx.run_until_parked();

    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let diff = workspace.update(&mut cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    let editor = diff.read_with(&cx, |diff, cx| {
        diff.editor(cx).read(cx).rhs_editor().clone()
    });
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Restore the only hunk, the way the user does, then save with Cmd+S.
    let restored_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "RESTORED");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([
                MultiBufferOffset(restored_start)..MultiBufferOffset(restored_start)
            ]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n"
    );
    assert!(
        diff.read_with(&cx, |diff, cx| { diff.multibuffer(cx).read(cx).is_empty() }),
        "the saved file left the empty view"
    );

    // ⌘Z through the shipped keymap, with the diff itself focused.
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();

    assert!(
        !diff.read_with(&cx, |diff, cx| { diff.multibuffer(cx).read(cx).is_empty() }),
        "cmd-z brought the hunk back into the view"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n",
        "the undone hunk is not written at once"
    );

    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "RESTORED\n",
        "the undone hunk is autosaved like any other edit"
    );

    // And ⌘⇧Z makes it disappear again.
    cx.simulate_keystrokes("cmd-shift-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n"
    );

    // After the redo the file has left the view again with its edit still
    // undoable: undoing once more brings the hunk back, so the buffer was
    // retained a second time.
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "RESTORED\n",
        "an undone-then-redone hunk can be undone again"
    );
}

#[gpui::test]
async fn edits_in_unstaged_changes_autosave_after_delay(cx: &mut TestAppContext) {
    let (fs, mut cx, _editor, _diff, workspace) = open_uncommitted_changes(cx).await;

    // The unstaged view shares the same DiffMultibuffer; open it the way
    // the user does.

    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(zed_actions::git::ViewUnstagedChanges.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let unstaged_editor = workspace.update(&mut cx, |workspace, cx| {
        let active_item = workspace.active_item(cx).expect("an item is active");
        active_item
            .act_as::<DiffMultibuffer>(cx)
            .expect("the unstaged diff is open")
            .read(cx)
            .editor()
            .read(cx)
            .rhs_editor()
            .clone()
    });

    let mut editor_cx = EditorTestContext::for_editor_in(unstaged_editor.clone(), &mut cx).await;
    let typed_start = offset_of(
        &editor_text(&unstaged_editor, &mut editor_cx.cx),
        "origXinal",
    );
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            let cursor = typed_start + 4;
            selections.select_ranges([MultiBufferOffset(cursor)..MultiBufferOffset(cursor)]);
        });
    });
    editor_cx.simulate_input("X");
    editor_cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "nothing is saved before the delay passes"
    );

    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n",
        "an edit in Unstaged Changes autosaves half a second later"
    );
}

/// An edit typed while a diff refresh is still running (its buffer loads
/// have not finished) starts the autosave like any other edit.
#[gpui::test]
async fn an_edit_typed_while_the_diff_is_refreshing_still_autosaves(cx: &mut TestAppContext) {
    let (fs, mut cx, editor, _diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Trigger a refresh that removes edited.txt (its new HEAD matches the
    // worktree) and registers many new files, so the refresh is still in
    // flight after its first poll.
    let mut head: Vec<(String, String)> = vec![
        ("edited.txt".to_owned(), "older edit here\n".to_owned()),
        ("restored.txt".to_owned(), "restored\n".to_owned()),
        ("typed.txt".to_owned(), "original\n".to_owned()),
    ];
    for index in 0..40 {
        let name = format!("many{index:02}.txt");
        let content = format!("changed {index}\n");
        let path = format!("/project/{name}");
        fs.insert_file(Path::new(&path), content.into_bytes()).await;
        head.push((name, format!("original {index}\n")));
    }
    let head_refs: Vec<(&str, String)> = head
        .iter()
        .map(|(path, content)| (path.as_str(), content.clone()))
        .collect();
    fs.set_head_and_index_for_repo(Path::new(util::path!("/project/.git")), &head_refs);

    // Pump one runnable at a time until the refresh's removal phase has run
    // (edited.txt leaving the view is its first visible effect). After that
    // tick the refresh is in flight but has not finished, because the new
    // files are still loading.
    let executor = cx.executor();
    while editor_text(&editor, &mut editor_cx.cx).contains("older edit here") {
        assert!(
            executor.tick(),
            "the scheduler ran dry before the refresh started"
        );
    }
    let text = editor_text(&editor, &mut editor_cx.cx);
    assert!(
        !text.contains("changed 39"),
        "the refresh must still be running for this test to mean anything: {text:?}"
    );
    assert!(
        text.contains("origXinal"),
        "the typed file is still shown: {text:?}"
    );

    // Type without draining the scheduler, so the refresh cannot finish
    // before the edit lands.
    let typed_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "origXinal");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            let cursor = typed_start + 4;
            selections.select_ranges([MultiBufferOffset(cursor)..MultiBufferOffset(cursor)]);
        });
    });
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "nothing is saved before the delay passes"
    );
    editor_cx.simulate_keystroke("x");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origxXinal\n",
        "an edit typed during a diff refresh is autosaved half a second later"
    );
}

/// Retained buffers of files restored from a saved hunk belong to the
/// repository that was open when they left. Switching repository forgets
/// them: undoing there must not bring the other repository's file back.
#[gpui::test]
async fn switching_repository_forgets_retained_buffers(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    init_test(cx);

    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(AutosaveSetting::AfterDelay {
                    milliseconds: 500.into(),
                });
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "only.txt": "RESTORED\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[("only.txt", "restored\n".to_owned())],
    );
    fs.insert_tree(
        util::path!("/other"),
        serde_json::json!({
            ".git": {},
            "other.txt": "OTHER\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/other/.git")),
        &[("other.txt", "other\n".to_owned())],
    );

    let project = Project::test(
        fs.clone(),
        [
            Path::new(util::path!("/project")),
            Path::new(util::path!("/other")),
        ],
        cx,
    )
    .await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(&cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the window is open");
    cx.run_until_parked();

    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let diff = workspace.update(&mut cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    let editor = diff.read_with(&cx, |diff, cx| {
        diff.editor(cx).read(cx).rhs_editor().clone()
    });
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Restore the only hunk and save, so the file leaves the view retained.
    let restored_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "RESTORED");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([
                MultiBufferOffset(restored_start)..MultiBufferOffset(restored_start)
            ]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n"
    );

    // Switch the open repository to the other one.
    let other_repo = project.read_with(&cx, |project, cx| {
        project
            .git_store()
            .read(cx)
            .repositories()
            .values()
            .find(|repo| {
                &*repo.read(cx).work_directory_abs_path == Path::new(util::path!("/other"))
            })
            .expect("the other repository exists")
            .clone()
    });
    diff.update(&mut cx, |diff, cx| {
        diff.set_repo(Some(other_repo), cx);
    });
    cx.run_until_parked();

    // Positive control: the other repository's file really is shown, so a
    // dead ⌘Z cannot pass this test by doing nothing.
    assert!(
        editor_text(&editor, &mut cx).contains("OTHER"),
        "the other repository's file is shown after the switch"
    );

    // ⌘Z in the other repository must not bring the first repository's hunk
    // back, and must not touch the other repository's file either.
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n",
        "switching repository forgot the retained buffer"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/other/other.txt")),
        "OTHER\n",
        "undo in the other repository did not touch its file"
    );

    // ⌘Z works there like anywhere: restore, save, undo.
    restore_and_save(&editor, &["OTHER"], &mut editor_cx).await;
    assert_eq!(disk_text(&fs, util::path!("/other/other.txt")), "other\n");
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/other/other.txt")),
        "OTHER\n",
        "undo brings the other repository's own hunk back"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/only.txt")),
        "restored\n"
    );
}

/// An edit typed in the diff and saved, so its file leaves the view
/// retained: a later refresh must not forget the retained buffer while
/// its edit is still undoable — undo still brings the edit back, and the
/// delayed autosave writes it like any other edit.
#[gpui::test]
async fn a_retained_edit_survives_a_refresh_and_autosaves_after_undo(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Type in typed.txt, as a user would. Autosave has not fired yet.
    let typed_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "origXinal");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            let cursor = typed_start + 4;
            selections.select_ranges([MultiBufferOffset(cursor)..MultiBufferOffset(cursor)]);
        });
    });
    editor_cx.simulate_input("X");
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "nothing is saved before the delay passes"
    );

    // Save, so the file is clean and can leave the view retained with its
    // edit still undoable.
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n"
    );

    // An external commit now makes typed.txt match its base again, so a
    // refresh runs while the file is retained: the retained buffer must
    // survive it with its undo history intact.
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("edited.txt", "older edit\n".to_owned()),
            ("restored.txt", "restored\n".to_owned()),
            ("typed.txt", "origXXinal\n".to_owned()),
        ],
    );
    cx.run_until_parked();
    assert!(
        !editor_text(&editor, &mut cx).contains("origXXinal"),
        "the saved file left the view"
    );

    // Undo brings the typed edit back (its buffer was retained), and the
    // delayed autosave writes it like any other edit.
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert!(
        editor_text(&editor, &mut cx).contains("origXXinal"),
        "undo brought the retained edit back into the view"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n",
        "the undone edit is not written at once"
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXinal\n",
        "the undone edit is autosaved half a second later"
    );
}

/// A file deleted on disk after an undone hunk brought it back into the
/// diff is left alone by the autosave: undoing must not recreate it.
#[gpui::test]
async fn an_undone_hunk_of_a_deleted_file_is_not_autosaved_back(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Restore restored.txt and save, so it leaves the view retained.
    let restored_start = offset_of(&editor_text(&editor, &mut editor_cx.cx), "RESTORED");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([
                MultiBufferOffset(restored_start)..MultiBufferOffset(restored_start)
            ]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n"
    );

    // Undo brings the hunk back into the view as an ordinary edit.
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert!(
        editor_text(&editor, &mut cx).contains("RESTORED"),
        "undo brought the hunk back"
    );

    // Another program deletes the file before the autosave fires.
    fs.remove_file(
        Path::new(util::path!("/project/restored.txt")),
        Default::default(),
    )
    .await
    .expect("the file is removed");
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert!(
        !file_on_disk(&fs, util::path!("/project/restored.txt")),
        "autosave must not recreate a file deleted on disk"
    );
}

/// Two files restored and saved one after the other: undo brings back only
/// the file of the last transaction. The other file's disk content is
/// unchanged, and a further undo after that history is forgotten saves
/// nothing at all.
#[gpui::test]
async fn undoing_after_saving_two_restored_hunks_brings_back_only_the_last_one(
    cx: &mut TestAppContext,
) {
    bind_shipped_keymaps(cx);
    init_test(cx);

    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(AutosaveSetting::AfterDelay {
                    milliseconds: 500.into(),
                });
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        util::path!("/project"),
        serde_json::json!({
            ".git": {},
            "edited.txt": "edited\n",
            "first.txt": "FIRST\n",
            "second.txt": "SECOND\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("edited.txt", "older edit\n".to_owned()),
            ("first.txt", "first\n".to_owned()),
            ("second.txt", "second\n".to_owned()),
        ],
    );

    let project = Project::test(fs.clone(), [Path::new(util::path!("/project"))], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(&cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the window is open");
    cx.run_until_parked();
    cx.focus(&workspace);
    cx.update(|window, cx| {
        window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
    });
    cx.run_until_parked();

    let diff = workspace.update(&mut cx, |workspace, cx| {
        workspace
            .active_item_as::<ProjectDiff>(cx)
            .expect("the diff is open")
    });
    let editor = diff.read_with(&cx, |diff, cx| {
        diff.editor(cx).read(cx).rhs_editor().clone()
    });
    diff.update(&mut cx, |diff, cx| {
        diff.multibuffer(cx).update(cx, |multibuffer, cx| {
            multibuffer.set_group_interval(Duration::ZERO, cx)
        });
    });
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    // Restore the first file's hunk and save.
    let first_start = offset_of(&editor_text(&editor, &mut cx), "FIRST");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections
                .select_ranges([MultiBufferOffset(first_start)..MultiBufferOffset(first_start)]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(disk_text(&fs, util::path!("/project/first.txt")), "first\n");

    // Restore the second file's hunk and save, as a later transaction.
    let second_start = offset_of(&editor_text(&editor, &mut cx), "SECOND");
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections
                .select_ranges([MultiBufferOffset(second_start)..MultiBufferOffset(second_start)]);
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/second.txt")),
        "second\n"
    );

    // One ⌘Z brings back only the second file's hunk.
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/second.txt")),
        "second\n",
        "the undone hunk is not written at once"
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/second.txt")),
        "SECOND\n",
        "undo brings back the last transaction's file"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/first.txt")),
        "first\n",
        "the other restored file is unchanged"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "edited\n",
        "undo does not touch a file that was never restored"
    );

    // Forget the retained history (as a repository switch does): a further
    // ⌘Z undoes nothing and therefore saves nothing.
    let repo = diff
        .read_with(&cx, |diff, cx| diff.repo(cx))
        .expect("a repository");
    diff.update(&mut cx, |diff, cx| {
        diff.set_repo(Some(repo), cx);
    });
    cx.run_until_parked();
    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/first.txt")),
        "first\n",
        "nothing is saved when nothing was undone"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/second.txt")),
        "SECOND\n",
        "nothing is saved when nothing was undone"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "edited\n",
        "nothing is saved when nothing was undone"
    );
}

/// Restores the hunks at the given texts with one action and saves, as with
/// Restore and ⌘S.
async fn restore_and_save(
    editor: &Entity<Editor>,
    needles: &[&str],
    editor_cx: &mut EditorTestContext,
) {
    let text = editor_text(editor, &mut editor_cx.cx);
    let cursors: Vec<_> = needles
        .iter()
        .map(|needle| MultiBufferOffset(offset_of(&text, needle)))
        .collect();
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges(cursors.iter().map(|cursor| *cursor..*cursor));
        });
    });
    editor_cx.dispatch_action(git::Restore);
    editor_cx.run_until_parked();
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
}

/// One Restore over two files is one transaction: one ⌘Z brings both back.
#[gpui::test]
async fn undoing_a_restore_over_two_files_brings_both_back(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;

    restore_and_save(&editor, &["older edit here", "RESTORED"], &mut editor_cx).await;
    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "older edit\n"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "restored\n"
    );

    cx.focus(&diff);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert_eq!(
        disk_text(&fs, util::path!("/project/edited.txt")),
        "older edit here\n"
    );
    assert_eq!(
        disk_text(&fs, util::path!("/project/restored.txt")),
        "RESTORED\n"
    );
}

/// What another program does to a restored file before ⌘Z's autosave fires.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OtherProgram {
    DeletesBeforeUndo,
    DeletesAfterUndo,
    RewritesAfterUndo,
}

async fn other_program_acts(fs: &Arc<FakeFs>, action: OtherProgram, cx: &mut VisualTestContext) {
    let path = Path::new(util::path!("/project/restored.txt"));
    match action {
        OtherProgram::RewritesAfterUndo => fs.insert_file(path, b"theirs\n".to_vec()).await,
        OtherProgram::DeletesBeforeUndo | OtherProgram::DeletesAfterUndo => fs
            .remove_file(path, Default::default())
            .await
            .expect("the file is removed"),
    }
    cx.run_until_parked();
}

/// A deleted or conflicted file that ⌘Z brings back is left alone by the
/// autosave.
#[gpui::test]
async fn an_undone_hunk_does_not_overwrite_what_another_program_did(cx: &mut TestAppContext) {
    bind_shipped_keymaps(cx);
    for action in [
        OtherProgram::DeletesBeforeUndo,
        OtherProgram::DeletesAfterUndo,
        OtherProgram::RewritesAfterUndo,
    ] {
        let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
        let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;
        restore_and_save(&editor, &["RESTORED"], &mut editor_cx).await;

        if action == OtherProgram::DeletesBeforeUndo {
            other_program_acts(&fs, action, &mut cx).await;
        }
        cx.focus(&diff);
        cx.simulate_keystrokes("cmd-z");
        cx.run_until_parked();
        assert!(
            editor_text(&editor, &mut cx).contains("RESTORED"),
            "{action:?}: undo brought the hunk back"
        );
        if action != OtherProgram::DeletesBeforeUndo {
            other_program_acts(&fs, action, &mut cx).await;
        }
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();

        let on_disk = fs.read_file_sync(util::path!("/project/restored.txt")).ok();
        let expected = (action == OtherProgram::RewritesAfterUndo).then(|| b"theirs\n".to_vec());
        assert_eq!(on_disk, expected, "{action:?}");
    }
}

/// An unsaved edit whose file stops differing from HEAD (another program
/// committed the version on disk) stays in the tab until it is saved.
#[gpui::test]
async fn an_unsaved_edit_stays_in_the_diff_when_its_file_matches_head(cx: &mut TestAppContext) {
    let (fs, mut cx, editor, diff, _workspace) = open_uncommitted_changes(cx).await;
    cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(AutosaveSetting::Off);
            });
        });
    });
    let mut editor_cx = EditorTestContext::for_editor_in(editor.clone(), &mut cx).await;
    let cursor = MultiBufferOffset(offset_of(&editor_text(&editor, &mut cx), "origXinal") + 4);
    editor_cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([cursor..cursor]);
        });
    });
    editor_cx.simulate_input("X");
    editor_cx.run_until_parked();

    fs.set_head_and_index_for_repo(
        Path::new(util::path!("/project/.git")),
        &[
            ("edited.txt", "older edit\n".to_owned()),
            ("restored.txt", "restored\n".to_owned()),
            ("typed.txt", "origXinal\n".to_owned()),
        ],
    );
    cx.run_until_parked();

    assert!(
        editor_text(&editor, &mut cx).contains("origXXinal"),
        "the unsaved edit is still shown"
    );
    assert!(
        diff.read_with(&cx, |diff, cx| workspace::Item::is_dirty(diff, cx)),
        "the tab is marked as unsaved"
    );
    editor_cx.dispatch_action(workspace::Save { save_intent: None });
    editor_cx.run_until_parked();
    assert_eq!(
        disk_text(&fs, util::path!("/project/typed.txt")),
        "origXXinal\n"
    );
}
