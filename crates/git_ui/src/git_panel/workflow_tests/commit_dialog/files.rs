use super::*;

fn has_status(nodes: &[DialogNode], file: &str, letter: &str) -> bool {
    // The letter stands in the same text as the path, or in its own node on the same row
    // (the way the Changes panel draws it).
    nodes.iter().any(|node| {
        node.text.contains(file) && node.text.split_whitespace().any(|word| word == letter)
    }) || nodes
        .iter()
        .find(|node| node.text.contains(file))
        .is_some_and(|row| {
            nodes.iter().any(|node| {
                node.text.trim() == letter && (node.center_y - row.center_y).abs() < 10.
            })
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

#[gpui::test]
async fn the_commit_dialog_lists_every_file_with_its_status(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    for name in [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt",
    ] {
        commit_file(&root, name, "one\n", "first");
    }
    write(&root, "a.txt", "two\n");
    write(&root, "b.txt", "two\n");
    write(&root, "c.txt", "two\n");
    remove(&root, "d.txt");
    remove(&root, "e.txt");
    write(&root, "f.txt", "two\n");
    remove(&root, "g.txt");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(7).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("7 files to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    for name in [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt",
    ] {
        assert!(
            texts.iter().any(|text| text.contains(name)),
            "the dialog lists {name}: {texts:?}"
        );
    }
    assert!(
        !texts
            .iter()
            .any(|text| text.split_whitespace().next().is_some_and(|first| {
                first.len() > 1
                    && first.starts_with('+')
                    && first[1..]
                        .chars()
                        .all(|character| character.is_ascii_digit())
                    && text.contains("more")
            })),
        "no file is hidden behind a count of unseen files: {texts:?}"
    );
    let nodes = dialog_nodes(&mut harness);
    for file in ["a.txt", "b.txt", "c.txt", "f.txt"] {
        assert!(
            has_status(&nodes, file, "M"),
            "{file} is marked as modified: {nodes:?}"
        );
    }
    for file in ["d.txt", "e.txt", "g.txt"] {
        assert!(
            has_status(&nodes, file, "D"),
            "{file} is marked as deleted: {nodes:?}"
        );
    }
}

#[gpui::test]
async fn the_commit_dialog_offers_to_create_a_repository_without_one(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempTree::new(json!({ "project": { "file.txt": "content\n" } }));
    let root = directory.path().join("project");
    let mut harness = Harness::open_without_repository(cx, directory).await;

    harness.run(git::Commit);
    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("No Git repository")),
        "the dialog says that there is no repository: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Initialize Repository")),
        "the dialog offers to initialize a repository: {texts:?}"
    );

    // Click the button the dialog shows, where it shows it: its accessibility node inside
    // the dialog, not a debug selector the button never had.
    let scale = f64::from(harness.cx.update(|window, _| window.scale_factor()));
    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the commit dialog is painted");
    let center = harness.cx.update(|window, cx| {
        let left = f64::from(dialog.left().as_f32()) * f64::from(window.scale_factor());
        let right = f64::from(dialog.right().as_f32()) * f64::from(window.scale_factor());
        let top = f64::from(dialog.top().as_f32()) * f64::from(window.scale_factor());
        let bottom = f64::from(dialog.bottom().as_f32()) * f64::from(window.scale_factor());
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .find_map(|node| {
                if node.role() != gpui::Role::Button {
                    return None;
                }
                let text = node.value().or(node.label())?;
                if !text.contains("Initialize Repository") {
                    return None;
                }
                let bounds = node.bounds()?;
                let center_x = (bounds.x0 + bounds.x1) / 2.;
                let center_y = (bounds.y0 + bounds.y1) / 2.;
                (center_x >= left && center_x <= right && center_y >= top && center_y <= bottom)
                    .then_some((center_x, center_y))
            })
            .expect("the initialize repository button is painted in the dialog")
    });
    harness.cx.simulate_click(
        gpui::point(px((center.0 / scale) as f32), px((center.1 / scale) as f32)),
        gpui::Modifiers::none(),
    );
    harness
        .wait_for("a .git folder after initializing", |_| {
            root.join(".git").exists()
        })
        .await;
}
