//! An agent writes a file that it read before the user's last edit, straight to the disk.

use super::*;
use workspace::{CloseActiveItem, OpenOptions};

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
    let workspace = editor
        .read_with(cx, |editor, _| editor.workspace())
        .expect("the editor is in a workspace");

    cx.simulate_input("mine ");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs.load(PATH.as_ref()).await.unwrap(), "mine original\n");

    agent_writes(&fs, "original\nagent\n").await;
    cx.run_until_parked();

    let disk = fs.load(PATH.as_ref()).await.unwrap();
    let (shown, conflict) =
        editor.read_with(cx, |editor, cx| (editor.text(cx), editor.has_conflict(cx)));
    let told = conflict || cx.has_pending_prompt();
    let kept = disk.contains("mine") || shown.contains("mine");

    cx.dispatch_action(crate::actions::Undo);
    cx.run_until_parked();
    let after_undo = editor.read_with(cx, |editor, cx| editor.text(cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let disk_after_undo = fs.load(PATH.as_ref()).await.unwrap();

    // Again from the start, but the tab is closed instead.
    agent_writes(&fs, "mine again\n").await;
    cx.run_until_parked();
    agent_writes(&fs, "older\n").await;
    cx.run_until_parked();
    drop(editor);
    cx.dispatch_action(CloseActiveItem::default());
    cx.run_until_parked();
    let reopened = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_abs_path(PathBuf::from(PATH), OpenOptions::default(), window, cx)
        })
        .await
        .expect("the file opens again")
        .downcast::<Editor>()
        .expect("in an editor");
    cx.run_until_parked();
    cx.dispatch_action(crate::actions::Undo);
    cx.run_until_parked();
    let after_reopen = reopened.read_with(cx, |editor, cx| editor.text(cx));

    assert!(
        told || kept,
        "disk={disk:?} shown={shown:?} conflict={conflict} undo={after_undo:?} \
         disk_after_undo={disk_after_undo:?} undo_after_closing_the_tab={after_reopen:?}"
    );
}
