use editor::test::editor_test_context::EditorTestContext;
use git::status::StatusCode;
use multi_buffer::MultiBufferOffset;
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

    (fs, cx, editor, diff)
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
    let (fs, mut cx, editor, _diff) = open_uncommitted_changes(cx).await;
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
    editor_cx.dispatch_action(editor::actions::Undo);
    editor_cx.run_until_parked();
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
    editor_cx.dispatch_action(editor::actions::Redo);
    editor_cx.run_until_parked();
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
    let (fs, mut cx, editor, _diff) = open_uncommitted_changes(cx).await;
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
    let (fs, mut cx, editor, _diff) = open_uncommitted_changes(cx).await;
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
}

#[gpui::test]
async fn edits_in_unstaged_changes_autosave_after_delay(cx: &mut TestAppContext) {
    let (fs, mut cx, _editor, diff) = open_uncommitted_changes(cx).await;

    // The unstaged view shares the same DiffMultibuffer; open it the way
    // the user does. Its workspace is the one holding the ProjectDiff.
    let workspace = diff.read_with(&cx, |diff, cx| diff.workspace_clone_for_test(cx));
    let workspace = workspace.expect("the diff belongs to a workspace");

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
