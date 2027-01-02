use super::*;
use gpui::{ScrollDelta, ScrollWheelEvent, TouchPhase, point};

fn has_status(nodes: &[DialogNode], file: &str, letter: &str) -> bool {
    // The letter stands in the same text as the path, or in its own node on the same row
    // (the way the Changes panel draws it); rows are about 23 px apart in the scaled tree, so
    // the letter has to be on the file's own row, not a neighbouring row's. The path can also
    // stand in the message field's suggestion ("Create c.txt"), which is not the file's row.
    nodes.iter().any(|node| {
        node.text.contains(file) && node.text.split_whitespace().any(|word| word == letter)
    }) || nodes
        .iter()
        .filter(|node| node.text.contains(file))
        .any(|row| {
            nodes.iter().any(|node| {
                node.text.trim() == letter && (node.center_y - row.center_y).abs() < 10.
            })
        })
}

/// The centre, in scaled coordinates, of the button with this label inside the commit dialog.
/// The Changes panel behind the dialog has a button with the same label, so the dialog bounds
/// decide which button is the dialog's.
fn button_center_in_dialog(harness: &mut Harness, label: &str) -> (f64, f64) {
    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the commit dialog is painted");
    harness.cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        let left = f64::from(dialog.left().as_f32()) * scale;
        let right = f64::from(dialog.right().as_f32()) * scale;
        let top = f64::from(dialog.top().as_f32()) * scale;
        let bottom = f64::from(dialog.bottom().as_f32()) * scale;
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .find_map(|node| {
                if node.role() != gpui::Role::Button {
                    return None;
                }
                let text = node.value().or(node.label())?;
                if !text.contains(label) {
                    return None;
                }
                let bounds = node.bounds()?;
                let center_x = (bounds.x0 + bounds.x1) / 2.;
                let center_y = (bounds.y0 + bounds.y1) / 2.;
                (center_x >= left && center_x <= right && center_y >= top && center_y <= bottom)
                    .then_some((center_x, center_y))
            })
            .unwrap_or_else(|| panic!("{label} is painted inside the dialog"))
    })
}

#[gpui::test]
async fn scrolling_the_commit_dialog_in_the_smallest_window_reveals_the_file_list(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"] {
        commit_file(&root, name, "one\n", "first");
    }
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"] {
        write(&root, name, "two\n");
    }
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(6).await;
    harness.set_message("Scrolled commit");
    harness.open_commit_modal().await;
    harness.cx.simulate_resize(gpui::size(px(685.), px(277.)));
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();

    let body = harness
        .cx
        .debug_bounds("commit-modal-body")
        .expect("the dialog body is painted");
    let commit = harness
        .cx
        .debug_bounds(COMMIT_BUTTON)
        .expect("the commit button is painted");
    assert!(
        commit.bottom() <= body.bottom() + px(51.),
        "the commit button stays below the body in the smallest window: {commit:?} vs {body:?}"
    );
    let visible = |harness: &mut Harness| {
        dialog_nodes(harness)
            .iter()
            .any(|node| node.text.contains("f.txt"))
    };
    assert!(
        !visible(&mut harness),
        "the last file starts below the fold in the smallest window"
    );
    harness.cx.simulate_event(ScrollWheelEvent {
        position: body.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    assert!(
        visible(&mut harness),
        "scrolling brings the last file into view: {:?}",
        dialog_texts(&mut harness)
    );
    let body = harness
        .cx
        .debug_bounds("commit-modal-body")
        .expect("the dialog body is painted");
    let commit = harness
        .cx
        .debug_bounds(COMMIT_BUTTON)
        .expect("the commit button is painted");
    assert!(
        commit.bottom() <= body.bottom() + px(51.),
        "the commit button is still reachable after scrolling: {commit:?} vs {body:?}"
    );
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Scrolled commit");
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
    let nodes = dialog_nodes(&mut harness);
    assert!(
        has_status(&nodes, "c.txt", "A"),
        "the staged new file is marked as added: {nodes:?}"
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
    let unicode_name = "текст-📝.txt";
    for name in [
        "a.txt",
        "b.txt",
        "c.txt",
        "d.txt",
        "e.txt",
        "f.txt",
        "g.txt",
        unicode_name,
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
    write(&root, unicode_name, "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(8).await;
    harness.open_commit_modal().await;

    let texts = dialog_texts(&mut harness);
    assert!(
        texts.iter().any(|text| text.contains("8 files to commit")),
        "the dialog says how many files it will commit: {texts:?}"
    );
    for name in [
        "a.txt",
        "b.txt",
        "c.txt",
        "d.txt",
        "e.txt",
        "f.txt",
        "g.txt",
        unicode_name,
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
    for file in ["a.txt", "b.txt", "c.txt", "f.txt", unicode_name] {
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
    harness
        .wait_for("the commit dialog to show the repository", |harness| {
            !dialog_texts(harness)
                .iter()
                .any(|text| text.contains("No Git repository"))
        })
        .await;
    let texts = dialog_texts(&mut harness);
    assert!(
        !texts.iter().any(|text| text.contains("No Git repository")),
        "the dialog stops saying there is no repository once one exists: {texts:?}"
    );
    assert!(
        harness.cx.debug_bounds(COMMIT_BUTTON).is_some(),
        "the commit button returns once a repository exists"
    );
    harness.cx.simulate_input("Первый 💬");
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    assert_eq!(harness.message(), "Первый 💬");
}

#[gpui::test]
async fn the_commit_dialog_offers_to_create_a_repository_in_the_smallest_window(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let directory = TempTree::new(json!({ "project": { "file.txt": "content\n" } }));
    let root = directory.path().join("project");
    let mut harness = Harness::open_without_repository(cx, directory).await;

    harness.run(git::Commit);
    assert!(
        dialog_texts(&mut harness)
            .iter()
            .any(|text| text.contains("No Git repository")),
        "the dialog says that there is no repository"
    );

    // The smallest window a user can shrink Flint to.
    harness.cx.simulate_resize(gpui::size(px(405.), px(277.)));
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();

    let body = harness
        .cx
        .debug_bounds("commit-modal-body")
        .expect("the dialog body is painted");
    let viewport = harness
        .cx
        .update(|window, _| gpui::Bounds::new(gpui::Point::default(), window.viewport_size()));
    let scale = f64::from(harness.cx.update(|window, _| window.scale_factor()));

    // The offer's content is taller than the body, so it scrolls like the repository body:
    // scrolling brings the button to where a click reaches it.
    harness.cx.simulate_event(ScrollWheelEvent {
        position: body.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();

    let body = harness
        .cx
        .debug_bounds("commit-modal-body")
        .expect("the dialog body is painted");
    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the commit dialog is painted");
    let (center_x, center_y) = button_center_in_dialog(&mut harness, "Initialize Repository");
    let center = gpui::point(px((center_x / scale) as f32), px((center_y / scale) as f32));
    assert!(
        center.x >= body.left()
            && center.x <= body.right()
            && center.y >= body.top()
            && center.y <= body.bottom(),
        "the initialize repository button is inside the body in the smallest window: {center:?} in {body:?}"
    );
    assert!(
        center.x >= dialog.left()
            && center.x <= dialog.right()
            && center.y >= dialog.top()
            && center.y <= dialog.bottom(),
        "the initialize repository button is inside the dialog in the smallest window: {center:?} in {dialog:?}"
    );
    assert!(
        center.x >= viewport.left()
            && center.x <= viewport.right()
            && center.y >= viewport.top()
            && center.y <= viewport.bottom(),
        "the initialize repository button is inside the window in the smallest window: {center:?} in {viewport:?}"
    );

    harness.cx.simulate_click(center, Modifiers::none());
    harness
        .wait_for("a .git folder after initializing", |_| {
            root.join(".git").exists()
        })
        .await;
}
