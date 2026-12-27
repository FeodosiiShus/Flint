//! The strip above a file that another program changed while it had unsaved edits.

use super::*;

/// "mine " is typed and not saved yet when an agent writes `content`.
async fn write_over_unsaved_text<'a>(
    content: &str,
    cx: &'a mut gpui::TestAppContext,
) -> (Arc<FakeFs>, Entity<Editor>, &'a mut VisualTestContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    cx.simulate_input("mine ");
    agent_writes(&fs, content).await;
    wait_for_the_autosave(cx);
    (fs, editor, cx)
}

async fn write_over_unsaved_text_with_room<'a>(
    content: &str,
    cx: &'a mut gpui::TestAppContext,
) -> (Arc<FakeFs>, Entity<Editor>, &'a mut VisualTestContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    cx.dispatch_action(crate::actions::MoveToBeginning);
    cx.simulate_input("mine ");
    agent_writes(&fs, content).await;
    wait_for_the_autosave(cx);
    (fs, editor, cx)
}

fn wait_for_the_autosave(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let button = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    wait_for_the_autosave(cx);
}

fn text(editor: &Entity<Editor>, cx: &VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| editor.text(cx))
}

async fn text_on_disk(fs: &FakeFs) -> String {
    fs.load(PATH.as_ref()).await.expect("the file is there")
}

#[gpui::test]
async fn a_write_over_unsaved_text_is_announced_and_overwrites_nothing(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = write_over_unsaved_text("agent\n", cx).await;

    assert!(cx.debug_bounds("disk-banner").is_some());
    assert_eq!(text(&editor, cx), "mine original\n");
    assert_eq!(text_on_disk(&fs).await, "agent\n");
}

#[gpui::test]
async fn keeping_mine_saves_it_and_autosave_goes_on(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = write_over_unsaved_text("agent\n", cx).await;

    click("disk-keep-mine", cx);
    assert_eq!(cx.debug_bounds("disk-banner"), None);
    assert_eq!(text_on_disk(&fs).await, "mine original\n");

    editor.update_in(cx, |editor, window, cx| editor.insert("more ", window, cx));
    wait_for_the_autosave(cx);
    assert_eq!(text_on_disk(&fs).await, "mine more original\n");
}

#[gpui::test]
async fn loading_from_disk_can_be_taken_back(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = write_over_unsaved_text_with_room("original\n\nend\nagent\n", cx).await;

    click("disk-load", cx);
    assert_eq!(text(&editor, cx), "original\n\nend\nagent\n");
    assert_eq!(cx.debug_bounds("disk-keep-mine"), None);

    click("disk-restore", cx);
    assert_eq!(text(&editor, cx), "mine original\n\nend\nagent\n");
    assert_eq!(cx.debug_bounds("disk-banner"), None);
    assert_eq!(text_on_disk(&fs).await, "mine original\n\nend\nagent\n");
}

#[gpui::test]
async fn undo_brings_the_text_back_after_loading_from_disk(cx: &mut gpui::TestAppContext) {
    let (_, editor, cx) = write_over_unsaved_text("agent\n", cx).await;

    click("disk-load", cx);
    assert_eq!(text(&editor, cx), "agent\n");
    editor.update_in(cx, |editor, window, cx| {
        editor.undo(&crate::actions::Undo, window, cx)
    });
    assert_eq!(text(&editor, cx), "mine original\n");
}

async fn expect_no_conflict_with(content: &str, cx: &mut gpui::TestAppContext) {
    let (_, editor, cx) = write_over_unsaved_text(content, cx).await;
    assert_eq!(cx.debug_bounds("disk-banner"), None);
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\n");
        assert!(!editor.has_conflict(cx));
    });
}

#[gpui::test]
async fn a_write_of_the_users_own_text_is_no_conflict(cx: &mut gpui::TestAppContext) {
    expect_no_conflict_with("mine original\n", cx).await;
}

#[gpui::test]
async fn a_write_of_the_text_saved_last_is_no_conflict(cx: &mut gpui::TestAppContext) {
    expect_no_conflict_with("original\n", cx).await;
}

#[gpui::test]
async fn saving_in_flint_shows_no_strip(cx: &mut gpui::TestAppContext) {
    let (fs, _, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    for _ in 0..3 {
        cx.simulate_input("mine ");
        wait_for_the_autosave(cx);
        assert_eq!(cx.debug_bounds("disk-banner"), None);
    }
    assert_eq!(text_on_disk(&fs).await, "mine mine mine original\n");
}

/// The file lost a saved edit, and then has a conflict: the strip speaks about one at a time.
#[gpui::test]
async fn a_conflict_and_a_lost_edit_share_one_strip(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;
    agent_writes(&fs, "original\n\nend\n").await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("disk-restore").is_some());

    cx.simulate_input("new ");
    agent_writes(&fs, "agent\n\nend\n").await;
    wait_for_the_autosave(cx);
    assert!(cx.debug_bounds("disk-keep-mine").is_some());
    assert_eq!(cx.debug_bounds("disk-restore"), None);
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");
    assert!(workspace.read_with(cx, |workspace, _| workspace.notification_ids().is_empty()));

    click("disk-keep-mine", cx);
    assert!(
        cx.debug_bounds("disk-restore").is_some(),
        "it is still on offer"
    );
}

#[gpui::test]
async fn the_strip_has_at_most_two_lines(cx: &mut gpui::TestAppContext) {
    let (_, _, cx) = write_over_unsaved_text("agent\n", cx).await;
    let mut message_width = None;
    for (width, lines) in [(1200., 1), (420., 2)] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
        cx.run_until_parked();
        let strip = cx.debug_bounds("disk-banner").expect("the strip is shown");
        let message = cx.debug_bounds("disk-message").expect("the text is shown");
        let first_width = *message_width.get_or_insert(message.size.width.min(gpui::px(300.)));
        assert!(message.size.width >= first_width, "the text is not cut off");
        let mut rows = vec![(message.top(), message.bottom())];
        for button in ["disk-keep-mine", "disk-load", "disk-show-difference"] {
            let button = cx.debug_bounds(button).expect("the button is shown");
            assert!(
                strip.contains(&button.origin)
                    && button.right() <= strip.right()
                    && button.bottom() <= strip.bottom()
            );
            if let Some(row) = rows
                .iter_mut()
                .find(|(top, bottom)| button.top() < *bottom && button.bottom() > *top)
            {
                row.0 = row.0.min(button.top());
                row.1 = row.1.max(button.bottom());
            } else {
                rows.push((button.top(), button.bottom()));
            }
        }
        assert!(rows.len() <= lines, "{width}: {:?}", rows);
    }
}

fn workspace_of(editor: &Entity<Editor>, cx: &VisualTestContext) -> Entity<Workspace> {
    editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace")
}

fn notifications(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> usize {
    workspace.read_with(cx, |workspace, _| workspace.notification_ids().len())
}

/// Leaves the tab of the file for a new one.
fn open_another_tab(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |workspace, window, cx| {
        Editor::new_file(workspace, &Default::default(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("disk-banner"), None);
}

fn active_text(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> String {
    workspace.read_with(cx, |workspace, cx| {
        let editor = workspace.active_item_as::<Editor>(cx).expect("an editor");
        editor.read(cx).text(cx)
    })
}

#[gpui::test]
async fn a_conflict_in_another_tab_is_notified_and_leads_to_the_strip(
    cx: &mut gpui::TestAppContext,
) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = workspace_of(&editor, cx);
    cx.simulate_input("mine ");
    agent_writes(&fs, "agent\n").await;
    open_another_tab(&workspace, cx);
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 1);

    click("BALLOON_ACTION_0", cx);
    assert!(cx.debug_bounds("disk-keep-mine").is_some());
    assert_eq!(active_text(&workspace, cx), "mine original\n");
    assert_eq!(notifications(&workspace, cx), 0);

    click("disk-keep-mine", cx);
    assert_eq!(text_on_disk(&fs).await, "mine original\n");
    open_another_tab(&workspace, cx);
    assert_eq!(notifications(&workspace, cx), 0);
}

#[gpui::test]
async fn a_lost_edit_in_another_tab_is_notified_until_it_is_settled(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;
    let workspace = workspace_of(&editor, cx);
    open_another_tab(&workspace, cx);
    agent_writes(&fs, "original\n\nend\nagent\n").await;
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 1);

    // The user finds the tab without the notification.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_item(&editor, true, true, window, cx);
    });
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 0);
    click("disk-restore", cx);
    assert_eq!(text(&editor, cx), "mine original\n\nend\nagent\n");
}

#[gpui::test]
async fn a_conflict_that_ends_takes_its_notification_away(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = workspace_of(&editor, cx);
    cx.simulate_input("mine ");
    agent_writes(&fs, "agent\n").await;
    open_another_tab(&workspace, cx);
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 1);

    agent_writes(&fs, "mine original\n").await;
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 0);
}

#[gpui::test]
async fn a_choice_in_one_pane_counts_in_the_other(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    let workspace = workspace_of(&editor, cx);
    cx.dispatch_action(workspace::SplitRight::default());
    cx.run_until_parked();
    let strips = |cx: &VisualTestContext| {
        workspace.read_with(cx, |workspace, cx| {
            workspace
                .panes()
                .iter()
                .filter(|pane| crate::disk_banner::is_shown_in(pane, cx))
                .count()
        })
    };
    cx.dispatch_action(crate::actions::MoveToBeginning);
    cx.simulate_input("mine ");
    agent_writes(&fs, "original\n\nend\nagent\n").await;
    wait_for_the_autosave(cx);
    assert_eq!(strips(cx), 2);

    click("disk-load", cx);
    assert_eq!(strips(cx), 2, "both offer the edits back");
    assert_eq!(cx.debug_bounds("disk-keep-mine"), None);

    click("disk-restore", cx);
    assert_eq!(strips(cx), 0);
    assert!(text(&editor, cx).contains("mine"));
}

#[gpui::test]
async fn a_closed_file_can_be_opened_again_with_its_strip(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_with_room(cx).await;
    type_and_save_at_the_top(&fs, cx).await;
    let workspace = workspace_of(&editor, cx);
    agent_writes(&fs, "original\n\nend\nagent\n").await;
    cx.run_until_parked();
    drop(editor);
    cx.dispatch_action(workspace::CloseActiveItem::default());
    cx.run_until_parked();
    assert_eq!(notifications(&workspace, cx), 1);

    click("BALLOON_ACTION_1", cx);
    assert_eq!(notifications(&workspace, cx), 0);
    click("disk-restore", cx);
    assert_eq!(active_text(&workspace, cx), "mine original\n\nend\nagent\n");
}

#[gpui::test]
async fn a_seen_conflict_is_notified_again_only_after_another_write(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = write_over_unsaved_text("agent\n", cx).await;
    let workspace = workspace_of(&editor, cx);
    assert!(cx.debug_bounds("disk-keep-mine").is_some());
    open_another_tab(&workspace, cx);
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 0, "the user saw the strip");

    agent_writes(&fs, "agent again\n").await;
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 1);

    click("BALLOON_ACTION_0", cx);
    assert!(
        cx.debug_bounds("disk-keep-mine").is_some(),
        "it stays until it is settled"
    );
}

#[gpui::test]
async fn a_strip_in_a_window_behind_others_was_not_seen(cx: &mut gpui::TestAppContext) {
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    let workspace = workspace_of(&editor, cx);
    cx.simulate_input("mine ");
    agent_writes(&fs, "agent\n").await;
    cx.deactivate_window();
    wait_for_the_autosave(cx);
    assert!(cx.debug_bounds("disk-keep-mine").is_some());
    assert_eq!(
        notifications(&workspace, cx),
        0,
        "the strip is in the active tab"
    );

    open_another_tab(&workspace, cx);
    wait_for_the_autosave(cx);
    assert_eq!(notifications(&workspace, cx), 1);
}
