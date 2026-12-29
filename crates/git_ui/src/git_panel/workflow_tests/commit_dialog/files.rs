use super::*;

fn dialog_texts(harness: &mut Harness) -> Vec<String> {
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the commit dialog is painted");
    let scale = f64::from(harness.cx.update(|window, _| window.scale_factor()));
    let left = f64::from(dialog.left().as_f32()) * scale;
    let right = f64::from(dialog.right().as_f32()) * scale;
    let top = f64::from(dialog.top().as_f32()) * scale;
    let bottom = f64::from(dialog.bottom().as_f32()) * scale;
    harness.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| {
                let bounds = node.bounds()?;
                let center_x = (bounds.x0 + bounds.x1) / 2.;
                let center_y = (bounds.y0 + bounds.y1) / 2.;
                if center_x < left || center_x > right || center_y < top || center_y > bottom {
                    return None;
                }
                node.value().or(node.label()).map(str::to_string)
            })
            .collect()
    })
}

#[gpui::test]
async fn the_commit_dialog_lists_tracked_files_when_nothing_is_staged(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "first");
    commit_file(&root, "b.txt", "one\n", "first");
    write(&root, "a.txt", "two\n");
    write(&root, "b.txt", "two\n");
    write(&root, "c.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("2 files to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "a.txt"),
        "the dialog lists a.txt: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "b.txt"),
        "the dialog lists b.txt: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("All tracked changes will be committed")),
        "the dialog says that all tracked changes are committed: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("1 untracked file not included")),
        "the dialog says that the untracked file is left out: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("c.txt")),
        "the untracked file is not listed for commit: {texts:?}"
    );
}

#[gpui::test]
async fn the_commit_dialog_lists_only_staged_changes_when_something_is_staged(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "first");
    commit_file(&root, "b.txt", "one\n", "first");
    write(&root, "a.txt", "two\n");
    write(&root, "b.txt", "two\n");
    write(&root, "c.txt", "new\n");
    git(&root, &["add", "a.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("1 file to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "a.txt"),
        "the dialog lists the staged file: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Only staged changes will be committed")),
        "the dialog says that only staged changes are committed: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("1 untracked file not included")),
        "the dialog says that the untracked file is left out: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("b.txt")),
        "the unstaged file is not listed for commit: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("c.txt")),
        "the untracked file is not listed for commit: {texts:?}"
    );
}

#[gpui::test]
async fn the_commit_dialog_lists_a_staged_new_file_and_leaves_unstaged_changes_out(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "first");
    write(&root, "a.txt", "two\n");
    write(&root, "c.txt", "new\n");
    git(&root, &["add", "c.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("1 file to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "c.txt"),
        "the dialog lists the staged new file: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Only staged changes will be committed")),
        "the dialog says that only staged changes are committed: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("a.txt")),
        "the unstaged tracked change is not listed for commit: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("untracked")),
        "there is no untracked file to report: {texts:?}"
    );
}

#[gpui::test]
async fn the_commit_dialog_counts_several_untracked_files(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "first");
    write(&root, "a.txt", "two\n");
    write(&root, "c.txt", "new\n");
    write(&root, "d.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("1 file to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "a.txt"),
        "the dialog lists a.txt: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("2 untracked files not included")),
        "the dialog counts both untracked files: {texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|text| text.contains("c.txt") || text.contains("d.txt")),
        "the untracked files are not listed for commit: {texts:?}"
    );
}
