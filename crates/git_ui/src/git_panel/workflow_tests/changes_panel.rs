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
