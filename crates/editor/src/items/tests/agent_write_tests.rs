//! An agent writes a file that it read before the user's last edit, straight to the disk.

use super::*;
use std::sync::Arc;

mod disk_banner_tests;
mod split_right_state_tests;

const PATH: &str = path!("/dir/file.txt");

async fn agent_writes(fs: &FakeFs, content: &str) {
    fs.save(PATH.as_ref(), &content.into(), language::LineEnding::Unix)
        .await
        .expect("the agent writes the file");
}

#[gpui::test]
async fn an_agent_write_before_the_autosave_is_shown_as_a_conflict(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    cx.simulate_input("mine ");

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n");
        assert!(editor.has_conflict(cx));
    });
}

#[gpui::test]
async fn an_agent_write_of_an_older_version_does_not_drop_the_edit_silently(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();

    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "mine original\n");

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();

    let shown = editor.read_with(cx, |editor, cx| editor.text(cx));
    assert!(
        shown.contains("mine") || cx.debug_bounds("disk-restore").is_some(),
        "the edit is gone without a word: {shown:?}"
    );
}

async fn type_and_save(fs: &FakeFs, cx: &mut VisualTestContext) {
    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "mine original\n");
}

#[gpui::test]
async fn the_edit_that_an_agent_write_removed_can_be_restored_next_to_the_agents(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;

    agent_writes(&fs, "original\n\nend\nagent\n").await;
    cx.run_until_parked();
    agent_writes(&fs, "original\n\nend\nagent\nmore\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n\nend\nagent\nmore\n");
    });
}

#[gpui::test]
async fn an_agent_write_that_keeps_the_edit_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "mine original\nagent\n").await;
    cx.run_until_parked();

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\nagent\n");
    });
    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

#[gpui::test]
async fn a_write_long_after_the_edit_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;
    cx.executor().advance_clock(Duration::from_secs(11 * 60));

    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

#[gpui::test]
async fn an_overlapping_restore_leaves_the_file_and_opens_the_users_version(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "agent original\n").await;
    cx.run_until_parked();
    restore_edits(cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();

    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "agent original\n");
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "agent original\n");
        assert!(!editor.is_dirty(cx));
    });
    let draft = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("a tab with the user's version");
    draft.read_with(cx, |draft, cx| {
        assert_eq!(draft.text(cx), "mine original\n");
        assert!(draft.is_dirty(cx));
    });
    cx.dispatch_action(workspace::CloseActiveItem::default());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "closing the draft asks");
}

/// Clicks the offer, and says whether it is still shown.
fn restore_edits(cx: &mut VisualTestContext) -> bool {
    let restore = cx
        .debug_bounds("disk-restore")
        .expect("the lost edit is offered back");
    cx.simulate_click(restore.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.debug_bounds("disk-restore").is_some()
}

#[gpui::test]
async fn the_offer_stays_until_it_is_used_and_leaves_typing_alone(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;
    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_secs(60 * 60));
    cx.simulate_input("!");

    editor.read_with(cx, |editor, cx| assert!(editor.text(cx).contains('!')));
    assert!(cx.debug_bounds("disk-restore").is_some());
}

#[gpui::test]
async fn a_reformat_of_the_edit_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "mine    original\n\n").await;
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

/// `file.txt` of a repository, open in an editor, with "mine " typed and saved.
async fn edited_file_of_a_repository(
    cx: &mut gpui::TestAppContext,
) -> (
    Arc<FakeFs>,
    Entity<project::Project>,
    &mut VisualTestContext,
) {
    let (_, _, cx) = open_file_saved_after_a_delay(cx).await;
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/repo"),
        json!({ ".git": {}, "file.txt": "original\n" }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(path!("/repo/.git")),
        &[("file.txt", "original\n".to_string())],
    );
    let project = Project::test(fs.clone(), [path!("/repo").as_ref()], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    workspace
        .update_in(cx, |workspace, window, cx| {
            let file = PathBuf::from(path!("/repo/file.txt"));
            workspace.open_abs_path(file, Default::default(), window, cx)
        })
        .await
        .expect("the file opens");
    cx.run_until_parked();
    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    (fs, project, cx)
}

async fn agent_writes_the_repository_file(fs: &FakeFs, content: &str) {
    fs.save(
        path!("/repo/file.txt").as_ref(),
        &content.into(),
        language::LineEnding::Unix,
    )
    .await
    .expect("the agent writes the file");
}

#[gpui::test]
async fn discarding_the_edit_in_flint_says_nothing(cx: &mut gpui::TestAppContext) {
    let (_fs, project, cx) = edited_file_of_a_repository(cx).await;
    let repository = project
        .read_with(cx, |project, cx| project.active_repository(cx))
        .expect("the project has a repository");

    repository
        .update(cx, |repository, cx| {
            let path = git::repository::repo_path("file.txt");
            repository.checkout_files("HEAD", vec![path], cx)
        })
        .await
        .expect("the file is restored");
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

#[gpui::test]
async fn a_write_that_removes_a_committed_edit_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _project, cx) = edited_file_of_a_repository(cx).await;
    fs.set_head_and_index_for_repo(
        Path::new(path!("/repo/.git")),
        &[("file.txt", "mine original\n".to_string())],
    );
    cx.run_until_parked();

    agent_writes_the_repository_file(&fs, "original\n").await;
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

#[gpui::test]
async fn a_commit_without_the_edit_does_not_settle_it(cx: &mut gpui::TestAppContext) {
    let (fs, _project, cx) = edited_file_of_a_repository(cx).await;
    fs.set_head_and_index_for_repo(
        Path::new(path!("/repo/.git")),
        &[
            ("file.txt", "original\n".to_string()),
            ("other.txt", "committed\n".to_string()),
        ],
    );
    cx.run_until_parked();

    agent_writes_the_repository_file(&fs, "original\nagent\n").await;
    cx.run_until_parked();

    assert!(cx.debug_bounds("disk-restore").is_some());
}

#[gpui::test]
async fn a_file_in_two_panes_gets_one_offer_that_restores_once(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    cx.dispatch_action(workspace::SplitRight::default());
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |workspace, cx| workspace
            .items_of_type::<Editor>(cx)
            .count()),
        2
    );
    type_and_save_at_the_top(&fs, cx).await;

    agent_writes(&fs, "original\n\nend\nagent\n").await;
    cx.run_until_parked();
    let shown = workspace.read_with(cx, |workspace, _| workspace.notification_ids().len());
    assert_eq!(shown, 0, "the strip says it, and nothing else");
    assert!(!restore_edits(cx));

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n\nend\nagent\n");
    });
}

#[gpui::test]
async fn a_file_over_the_limit_reloads_without_an_offer(cx: &mut gpui::TestAppContext) {
    init_test(cx, |_| {});
    let fs = FakeFs::new(cx.executor());
    let large = format!("{}\n", "original ".repeat(120)).repeat(1000);
    fs.insert_tree(path!("/dir"), json!({ "file.txt": large.clone() }))
        .await;
    let project = Project::test(fs.clone(), [path!("/dir").as_ref()], cx).await;
    let buffer = project
        .update(cx, |project, cx| project.open_local_buffer(PATH, cx))
        .await
        .expect("the file opens");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "mine ")], None, cx));
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");

    agent_writes(&fs, &large).await;
    cx.run_until_parked();

    buffer.update(cx, |buffer, _| {
        assert_eq!(buffer.text(), large);
        assert!(buffer.take_replaced_edits().is_none());
    });
}

#[gpui::test]
async fn an_older_write_after_one_that_kept_the_edit_is_still_offered_back(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;
    agent_writes(&fs, "mine original\nagent\n").await;
    cx.run_until_parked();

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();

    assert!(cx.debug_bounds("disk-restore").is_some());
}

/// An editor on a file with an empty line between its first and its last, so that changes of
/// both don't overlap.
async fn open_with_room(
    cx: &mut gpui::TestAppContext,
) -> (Arc<FakeFs>, Entity<Editor>, &mut VisualTestContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    agent_writes(&fs, "original\n\nend\n").await;
    cx.run_until_parked();
    (fs, editor, cx)
}

async fn type_and_save_at_the_top(fs: &FakeFs, cx: &mut VisualTestContext) {
    cx.dispatch_action(crate::actions::MoveToBeginning);
    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(
        fs.load(PATH.as_ref()).await.unwrap(),
        "mine original\n\nend\n"
    );
}

#[gpui::test]
async fn a_second_loss_leaves_the_first_one_on_offer(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;
    agent_writes(&fs, "original\n\nend\n").await;
    cx.run_until_parked();

    cx.dispatch_action(crate::actions::MoveToEnd);
    cx.simulate_input("tail\n");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    agent_writes(&fs, "original\n\nend\n").await;
    cx.run_until_parked();

    assert!(restore_edits(cx), "the other offer stays");
    restore_edits(cx);

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n\nend\ntail\n");
    });
}

#[gpui::test]
async fn restoring_keeps_blank_lines_at_the_start_and_the_end(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    cx.simulate_input("\n\nmine ");
    cx.dispatch_action(crate::actions::MoveToEnd);
    cx.simulate_input("\n\n");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let saved = fs.load(PATH.as_ref()).await.unwrap();

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    let draft = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("a tab with the user's version");
    draft.read_with(cx, |draft, cx| assert_eq!(draft.text(cx), saved));
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "original\nagent\n")
    });
}

#[gpui::test]
async fn a_restore_that_the_user_asked_for_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    cx.update(|_, cx| language::note_user_restore(PathBuf::from(path!("/dir")), cx));
    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-restore"), None);
}

#[gpui::test]
async fn changes_of_different_words_of_one_line_are_not_glued(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "original agent\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "original agent\n");
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    let draft = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("a tab with the user's version");
    draft.read_with(cx, |draft, cx| {
        assert_eq!(draft.text(cx), "mine original\n")
    });
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "original agent\n")
    });
}

#[gpui::test]
async fn the_draft_keeps_windows_line_breaks_and_survives_a_restart(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    let windows_write = async |content: &str| {
        fs.save(
            PATH.as_ref(),
            &content.into(),
            language::LineEnding::Windows,
        )
        .await
        .expect("the file is written");
    };
    windows_write("original\n").await;
    cx.run_until_parked();
    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    windows_write("agent original\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    let draft = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("a tab with the user's version");
    let line_ending = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let buffer = editor.buffer().read(cx).as_singleton().expect("one buffer");
            buffer.read(cx).line_ending()
        })
    };
    assert_eq!(line_ending(&draft, cx), language::LineEnding::Windows);

    // The restart finds the draft by the workspace's row, as a real window has one.
    let db = cx.update(|_, cx| workspace::WorkspaceDb::global(cx));
    let workspace_id = db.next_id().await.expect("a workspace id");
    workspace.update(cx, |workspace, _| workspace.set_database_id(workspace_id));
    let item_id = 4321;
    let serialized = workspace.update_in(cx, |workspace, _, cx| {
        draft.update(cx, |draft, cx| {
            workspace::SerializableItem::serialize(draft, workspace, item_id, false, cx)
        })
    });
    serialized
        .expect("the draft is kept")
        .await
        .expect("it is stored");
    let project = workspace.read_with(cx, |workspace, _| workspace.project().clone());
    let restored = workspace
        .update_in(cx, |workspace, window, cx| {
            let handle = workspace.weak_handle();
            workspace.active_pane().update(cx, |_, cx| {
                <Editor as workspace::SerializableItem>::deserialize(
                    project,
                    handle,
                    workspace_id,
                    item_id,
                    window,
                    cx,
                )
            })
        })
        .await
        .expect("the draft comes back");

    restored.read_with(cx, |restored, cx| {
        assert_eq!(restored.text(cx), "mine original\n");
        assert!(restored.is_dirty(cx));
    });
}

#[gpui::test]
async fn an_offer_whose_tab_cannot_open_stays_and_says_why(cx: &mut gpui::TestAppContext) {
    let (_, editor, cx) = open_file_saved_after_a_delay(cx).await;
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/other"), json!({ "file.txt": "original\n" }))
        .await;
    let project = Project::test(fs.clone(), [path!("/other").as_ref()], cx).await;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/other/file.txt"), cx)
        })
        .await
        .expect("the file opens");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "mine ")], None, cx));
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");
    fs.save(
        path!("/other/file.txt").as_ref(),
        &"agent original\n".into(),
        language::LineEnding::Unix,
    )
    .await
    .expect("the agent writes");
    cx.run_until_parked();
    let replaced = buffer
        .update(cx, |buffer, _| buffer.take_replaced_edits())
        .expect("the edit was replaced");

    let offer =
        cx.update(|_, cx| crate::disk_banner::replaced_edits::Offer::new(&buffer, replaced, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        crate::disk_banner::replaced_edits::show_draft(
            workspace,
            Err(anyhow::anyhow!("no new buffer")),
            std::sync::Arc::new(offer),
            "mine original\n".to_string(),
            "unused".to_string(),
            window,
            cx,
        )
    });
    cx.run_until_parked();

    let shown = workspace.read_with(cx, |workspace, _| workspace.notification_ids().len());
    assert_eq!(shown, 2, "the error and the offer");
    assert!(cx.debug_bounds("BALLOON_ACTION_0").is_some());
}

#[gpui::test]
async fn restoring_after_the_tab_was_closed_opens_the_users_version(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    type_and_save(&fs, cx).await;
    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();
    drop(editor);
    cx.dispatch_action(workspace::CloseActiveItem::default());
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("disk-banner"), None);
    let restore = cx
        .debug_bounds("BALLOON_ACTION_0")
        .expect("the offer outlives the tab");
    cx.simulate_click(restore.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    let draft = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("a tab with the user's version");
    draft.read_with(cx, |draft, cx| {
        assert_eq!(draft.text(cx), "mine original\n")
    });
    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "original\n");
}

#[gpui::test]
async fn an_edit_that_one_write_kept_is_still_protected_after_the_next_save(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;
    agent_writes(&fs, "mine original\n\nend\nmiddle\n").await;
    cx.run_until_parked();
    cx.dispatch_action(crate::actions::MoveToEnd);
    cx.simulate_input("tail\n");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    agent_writes(&fs, "original\n\nend\nmiddle\ntail\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n\nend\nmiddle\ntail\n");
    });
}

/// The same without an overlap: the blank lines come back into the file itself.
#[gpui::test]
async fn a_clean_restore_keeps_blank_lines_at_the_start_and_the_end(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    cx.simulate_input("\n\nmine ");
    cx.dispatch_action(crate::actions::MoveToEnd);
    cx.simulate_input("\n\n");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let saved = fs.load(PATH.as_ref()).await.unwrap();

    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();
    restore_edits(cx);

    editor.read_with(cx, |editor, cx| assert_eq!(editor.text(cx), saved));
}

/// Real files for the history, in a directory of its own.
fn keep_history(cx: &mut VisualTestContext) -> (tempfile::TempDir, Arc<edit_history::History>) {
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("a directory");
    let history = Arc::new(edit_history::History::new(
        directory.path().join("history"),
        edit_history::SIZE_LIMIT,
    ));
    cx.update(|_, cx| language::set_edit_history(history.clone(), cx));
    (directory, history)
}

/// What another start of Flint would read, and whether it was written over.
fn kept(directory: &tempfile::TempDir) -> Vec<(edit_history::Texts, bool)> {
    let history =
        edit_history::History::new(directory.path().join("history"), edit_history::SIZE_LIMIT);
    history
        .versions(PATH.as_ref())
        .expect("the versions")
        .iter()
        .map(|version| (version.texts().expect("the texts"), version.is_overwritten))
        .collect()
}

fn mine() -> edit_history::Texts {
    edit_history::Texts {
        before: "original\n".into(),
        saved: "mine original\n".into(),
    }
}

#[gpui::test]
async fn an_edit_is_on_disk_when_another_program_writes_over_it(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    fs.pause_events();
    type_and_save(&fs, cx).await;
    agent_writes(&fs, "original\n").await;

    // Flint has noticed nothing yet, so a kill here leaves this.
    assert_eq!(kept(&directory), [(mine(), false)]);

    fs.unpause_events_and_flush();
    cx.run_until_parked();

    assert_eq!(kept(&directory), [(mine(), true)]);
}

#[gpui::test]
async fn a_write_that_keeps_the_edit_marks_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "mine original\nagent\n").await;
    cx.run_until_parked();

    assert_eq!(kept(&directory), [(mine(), false)]);
}

#[gpui::test]
async fn a_private_file_is_not_written_to_the_history(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (_directory, history) = keep_history(cx);
    fs.insert_file(path!("/dir/.env"), b"KEY=1\n".to_vec())
        .await;
    fs.unpause_events_and_flush();
    let project = Project::test(fs.clone(), [path!("/dir").as_ref()], cx).await;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/dir/.env"), cx)
        })
        .await
        .expect("the file opens");

    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "SECRET=2\n")], None, cx)
    });
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");
    cx.run_until_parked();

    assert!(history.paths().expect("the paths").is_empty());
}

#[gpui::test]
async fn a_history_that_cannot_be_written_is_reported_and_the_file_is_saved(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    std::fs::write(directory.path().join("history"), "a file").expect("written");
    fs.unpause_events_and_flush();

    type_and_save(&fs, cx).await;
    cx.run_until_parked();

    let workspace = cx
        .update(|window, _| window.root::<MultiWorkspace>().flatten())
        .expect("the window has a workspace");
    let shown = workspace.read_with(cx, |multi_workspace, cx| {
        multi_workspace
            .workspace()
            .read(cx)
            .notification_ids()
            .len()
    });
    assert_eq!(shown, 1);
}

async fn save_an_edit(
    fs: &Arc<FakeFs>,
    cx: &mut VisualTestContext,
) -> (Entity<Project>, Entity<language::Buffer>) {
    let project = Project::test(fs.clone(), [path!("/dir").as_ref()], cx).await;
    let buffer = project
        .update(cx, |project, cx| project.open_local_buffer(PATH, cx))
        .await
        .expect("the file opens");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "mine ")], None, cx));
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");
    (project, buffer)
}

#[gpui::test]
async fn a_save_right_before_quitting_is_in_the_history(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    let _open = save_an_edit(&fs, cx).await;

    // The app as a whole, since quitting closes the window.
    gpui::TestAppContext::update(cx, |cx| cx.shutdown());

    assert_eq!(kept(&directory), [(mine(), false)]);
}

#[gpui::test(iterations = 20)]
async fn the_saved_version_is_in_the_history_before_the_file_is_read_again(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    fs.unpause_events_and_flush();
    let (_project, buffer) = save_an_edit(&fs, cx).await;
    let kept_at_reload = Arc::new(std::sync::Mutex::new(None));
    cx.update(|_, cx| {
        let kept_at_reload = kept_at_reload.clone();
        let path = directory.path().join("history");
        cx.subscribe(&buffer, move |_, event, _| {
            if matches!(event, language::BufferEvent::Reloaded) {
                let history = edit_history::History::new(path.clone(), edit_history::SIZE_LIMIT);
                let count = history.paths().expect("the paths").len();
                *kept_at_reload.lock().expect("not poisoned") = Some(count);
            }
        })
        .detach();
    });

    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();

    assert_eq!(*kept_at_reload.lock().expect("not poisoned"), Some(1));
}

#[gpui::test]
async fn a_save_that_takes_an_edit_back_is_in_the_history(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    // As often as it takes to take all of the typing back.
    for _ in 0.."mine ".len() {
        cx.dispatch_action(crate::actions::Undo);
    }
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "original\n");

    let newest = kept(&directory).pop().expect("a version");
    assert_eq!(newest.0.saved, "original\n");
}

#[gpui::test]
async fn versions_that_are_too_old_go_when_flint_starts(cx: &mut gpui::TestAppContext) {
    let (_fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("a directory");
    let history = Arc::new(edit_history::History::new(
        directory.path().join("history"),
        edit_history::SIZE_LIMIT,
    ));
    history
        .record(PATH.as_ref(), &mine(), std::time::SystemTime::UNIX_EPOCH)
        .expect("recorded");
    let later = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(20);
    history
        .record(PATH.as_ref(), &mine(), later)
        .expect("recorded");

    cx.update(|_, cx| language::set_edit_history(history.clone(), cx));
    cx.run_until_parked();

    assert_eq!(kept(&directory).len(), 1);
}

#[gpui::test]
async fn switching_the_history_off_removes_it_and_records_no_more(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, history) = keep_history(cx);
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;
    assert_eq!(kept(&directory).len(), 1);

    cx.update_global(|store: &mut settings::SettingsStore, cx| {
        store.update_user_settings(cx, |content| {
            content.keep_file_history = Some(false);
        });
    });
    cx.run_until_parked();
    cx.simulate_input("more ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();

    assert!(history.paths().expect("the paths").is_empty());
    assert!(!directory.path().join("history").exists());
}

#[gpui::test]
async fn a_private_file_opened_on_its_own_is_not_written_to_the_history(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (_directory, history) = keep_history(cx);
    fs.insert_file(path!("/dir/.env"), b"KEY=1\n".to_vec())
        .await;
    fs.unpause_events_and_flush();
    let project = Project::test(fs.clone(), [path!("/dir/.env").as_ref()], cx).await;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/dir/.env"), cx)
        })
        .await
        .expect("the file opens");

    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "SECRET=2\n")], None, cx)
    });
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");
    cx.run_until_parked();

    assert!(history.paths().expect("the paths").is_empty());
}

#[cfg(unix)]
#[gpui::test]
async fn a_link_to_a_private_file_is_not_written_to_the_history(cx: &mut gpui::TestAppContext) {
    let (_fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (_directory, history) = keep_history(cx);
    // Links are followed on the real disk, so the same paths are made there.
    let real = tempfile::tempdir().expect("a directory");
    std::fs::write(real.path().join(".env"), "KEY=1\n").expect("written");
    let link = real.path().join("link.txt");
    std::os::unix::fs::symlink(".env", &link).expect("linked");
    let fs = FakeFs::new(cx.executor());
    fs.create_dir(real.path()).await.expect("a directory");
    fs.insert_file(&link, b"KEY=1\n".to_vec()).await;
    let project = Project::test(fs.clone(), [real.path()], cx).await;
    let buffer = project
        .update(cx, |project, cx| project.open_local_buffer(&link, cx))
        .await
        .expect("the file opens");

    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "SECRET=2\n")], None, cx)
    });
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .expect("the file is saved");
    cx.run_until_parked();

    assert!(history.paths().expect("the paths").is_empty());
}

#[gpui::test]
async fn copies_that_could_not_be_removed_are_reported(cx: &mut gpui::TestAppContext) {
    let (_fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    let (directory, _history) = keep_history(cx);
    // Not a directory, so removing it as one fails.
    std::fs::write(directory.path().join("history"), "a file").expect("written");

    cx.update_global(|store: &mut settings::SettingsStore, cx| {
        store.update_user_settings(cx, |content| {
            content.keep_file_history = Some(false);
        });
    });
    cx.run_until_parked();

    let workspace = cx
        .update(|window, _| window.root::<MultiWorkspace>().flatten())
        .expect("the window has a workspace");
    let shown = workspace.read_with(cx, |multi_workspace, cx| {
        multi_workspace
            .workspace()
            .read(cx)
            .notification_ids()
            .len()
    });
    assert_eq!(shown, 1);
}

/// Measurement programs set their data directory after this, which fails once it was read.
#[gpui::test]
async fn the_editor_alone_starts_no_history(cx: &mut gpui::TestAppContext) {
    init_test(cx, |_| {});

    assert!(cx.update(|cx| language::edit_history(cx).is_none()));
}
