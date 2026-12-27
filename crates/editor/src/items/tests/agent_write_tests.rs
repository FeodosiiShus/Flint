//! An agent writes a file that it read before the user's last edit, straight to the disk.

use super::*;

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
        shown.contains("mine") || cx.debug_bounds("BALLOON_ACTION_0").is_some(),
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
    let (fs, editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();
    agent_writes(&fs, "original\nagent\nmore\n").await;
    cx.run_until_parked();
    let restore = cx
        .debug_bounds("BALLOON_ACTION_0")
        .expect("the lost edit is offered back");
    cx.simulate_click(restore.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.text(cx), "mine original\nagent\nmore\n");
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
    assert_eq!(cx.debug_bounds("BALLOON_ACTION_0"), None);
}

#[gpui::test]
async fn a_write_long_after_the_edit_says_nothing(cx: &mut gpui::TestAppContext) {
    let (fs, _editor, cx) = open_file_saved_after_a_delay(cx).await;
    fs.unpause_events_and_flush();
    type_and_save(&fs, cx).await;
    cx.executor().advance_clock(Duration::from_secs(11 * 60));

    agent_writes(&fs, "original\n").await;
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("BALLOON_ACTION_0"), None);
}
