//! What the panel shows while files change on disk or in the editor.

use super::*;
use crate::sidebar::tests::TestWindow;
use fs::{Fs as _, RemoveOptions, RenameOptions};

async fn window_with_a_reviewed_file(
    cx: &mut TestAppContext,
) -> (
    TestWindow,
    crate::thread_store::ThreadId,
    crate::thread_store::ThreadId,
    Entity<Inspector>,
) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake()
        .insert_tree(ROOT, json!({"a.rs": "old\n", "docs": {}}))
        .await;
    window.cx.simulate_resize(gpui::size(px(1900.), px(900.)));
    let first = window.add(ROOT, "one");
    let second = window.add(ROOT, "two");
    window.click(&format!("agent-session-row-{first}"));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.click("toggle-review");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.expect_bounds("inspector-tree-a.rs");
    window.click("inspector-tree-a.rs");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    let inspector = window.view.read_with(&window.cx, |this, cx| {
        this.session(first)
            .expect("the first session is there")
            .view
            .read(cx)
            .review_panel()
            .expect("the review is open")
            .clone()
    });
    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("old\n".to_string())
    );
    (window, first, second, inspector)
}

#[gpui::test]
async fn stepping_between_sessions_shows_the_open_file_and_tree_as_they_are_now(
    cx: &mut TestAppContext,
) {
    let (mut window, first, second, inspector) = window_with_a_reviewed_file(cx).await;
    window.press("cmd-}");
    assert_eq!(window.active(), Some(second));
    let fs = window.app_state.fs.clone();
    fs.as_fake()
        .insert_file(path("a.rs"), b"new\n".to_vec())
        .await;
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;
    window.press("cmd-}");
    assert_eq!(window.active(), Some(first));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();

    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("new\n".to_string())
    );
    window.expect_bounds("inspector-tree-b.rs");
}

#[gpui::test]
async fn returning_from_the_session_switcher_shows_the_open_file_and_tree_as_they_are_now(
    cx: &mut TestAppContext,
) {
    let (mut window, first, _second, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.clone();
    fs.as_fake()
        .insert_file(path("a.rs"), b"new\n".to_vec())
        .await;
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;

    window
        .cx
        .simulate_modifiers_change(gpui::Modifiers::control());
    window.press("ctrl-tab");
    window.press("ctrl-escape");
    window.cx.simulate_modifiers_change(gpui::Modifiers::none());
    window.draw();
    assert_eq!(window.active(), Some(first));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();

    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("new\n".to_string())
    );
    window.expect_bounds("inspector-tree-b.rs");
}

/// Longer than the panel waits before it shows a change, and shorter than a poll would take.
fn wait(window: &mut TestWindow) {
    for _ in 0..4 {
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(250));
        window.cx.run_until_parked();
    }
    window.draw();
}

fn text(window: &TestWindow, inspector: &Entity<Inspector>, file: &str) -> Option<String> {
    inspector.read_with(&window.cx, |inspector, cx| {
        tab_text(inspector, &path(file), cx)
    })
}

fn active(window: &TestWindow, inspector: &Entity<Inspector>) -> Option<PathBuf> {
    inspector.read_with(&window.cx, |inspector, _| {
        inspector.active_file().map(Path::to_path_buf)
    })
}

async fn rename(fs: &FakeFs, from: &str, to: &str) {
    fs.rename(&path(from), &path(to), RenameOptions::default())
        .await
        .expect("the file can be renamed");
}

async fn remove(fs: &FakeFs, file: &str) {
    fs.remove_file(&path(file), RemoveOptions::default())
        .await
        .expect("the file is there");
}

#[gpui::test]
async fn an_open_file_follows_what_other_programs_write(cx: &mut TestAppContext) {
    let (mut window, _, _, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.as_fake();

    fs.insert_file(path("a.rs"), b"new\n".to_vec()).await;
    wait(&mut window);
    assert_eq!(text(&window, &inspector, "a.rs").as_deref(), Some("new\n"));

    // As programs do that write a file whole or not at all.
    fs.insert_file(path("a.rs.tmp"), b"replaced\n".to_vec())
        .await;
    fs.rename(
        &path("a.rs.tmp"),
        &path("a.rs"),
        RenameOptions {
            overwrite: true,
            ..RenameOptions::default()
        },
    )
    .await
    .expect("the file can be replaced");
    wait(&mut window);
    assert_eq!(
        text(&window, &inspector, "a.rs").as_deref(),
        Some("replaced\n")
    );
    assert_eq!(active(&window, &inspector), Some(path("a.rs")));
}

#[gpui::test]
async fn the_tree_follows_files_that_come_and_go(cx: &mut TestAppContext) {
    let (mut window, _, _, _) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.as_fake();
    window.click("inspector-tree-docs");

    fs.insert_file(path("b.rs"), Vec::new()).await;
    fs.insert_file(path("docs/guide.md"), Vec::new()).await;
    wait(&mut window);
    window.expect_bounds("inspector-tree-b.rs");
    window.expect_bounds("inspector-tree-guide.md");

    remove(&fs, "b.rs").await;
    remove(&fs, "docs/guide.md").await;
    wait(&mut window);
    assert!(window.bounds("inspector-tree-b.rs").is_none());
    assert!(window.bounds("inspector-tree-guide.md").is_none());
}

#[gpui::test]
async fn a_renamed_file_stays_open_under_its_new_name(cx: &mut TestAppContext) {
    let (mut window, _, _, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.as_fake();

    rename(&fs, "a.rs", "renamed.rs").await;
    wait(&mut window);
    assert_eq!(
        inspector.read_with(&window.cx, |inspector, _| tab_paths(inspector)),
        [path("renamed.rs")]
    );
    assert_eq!(active(&window, &inspector), Some(path("renamed.rs")));

    // Into a folder that is closed in the tree.
    rename(&fs, "renamed.rs", "docs/moved.rs").await;
    wait(&mut window);
    assert_eq!(active(&window, &inspector), Some(path("docs/moved.rs")));
    assert_eq!(
        text(&window, &inspector, "docs/moved.rs").as_deref(),
        Some("old\n")
    );

    fs.insert_file(path("docs/moved.rs"), b"later\n".to_vec())
        .await;
    wait(&mut window);
    assert_eq!(
        text(&window, &inspector, "docs/moved.rs").as_deref(),
        Some("later\n"),
        "the file is followed at its new place"
    );
}

#[gpui::test]
async fn a_file_in_a_renamed_folder_stays_open(cx: &mut TestAppContext) {
    let (mut window, _, _, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.as_fake();
    fs.insert_file(path("docs/guide.md"), b"guide\n".to_vec())
        .await;
    window.click("inspector-tree-docs");
    window.click("inspector-tree-guide.md");

    rename(&fs, "docs", "manual").await;
    wait(&mut window);
    assert_eq!(active(&window, &inspector), Some(path("manual/guide.md")));
    window.expect_bounds("inspector-tree-manual");
    assert!(window.bounds("inspector-tree-docs").is_none());
}

#[gpui::test]
async fn a_deleted_file_says_so_until_it_is_back(cx: &mut TestAppContext) {
    let (mut window, _, _, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.as_fake();

    remove(&fs, "a.rs").await;
    // Another file is no reason to think that this one was renamed.
    fs.insert_file(path("b.rs"), b"old\n".to_vec()).await;
    wait(&mut window);
    assert_eq!(
        text(&window, &inspector, "a.rs").as_deref(),
        Some("<failed: The file no longer exists.>")
    );
    assert!(window.bounds("inspector-tree-a.rs").is_none());

    fs.insert_file(path("a.rs"), b"back\n".to_vec()).await;
    wait(&mut window);
    assert_eq!(text(&window, &inspector, "a.rs").as_deref(), Some("back\n"));
}
