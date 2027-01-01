use super::*;
use gpui::TestAppContext;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

fn commit_button_bounds(cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    assert_bounds(cx, "inspector-commit")
}

#[gpui::test]
async fn commit_button_is_disabled_without_a_repository(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    inspector.update(cx, |inspector, cx| {
        inspector.thread.update(cx, |thread, cx| {
            thread.set_folder_changes(
                FolderChangeSet {
                    diffs: Vec::new(),
                    versions: Vec::new(),
                    state: ChangesState::NoRepository,
                },
                cx,
            );
        });
    });
    cx.run_until_parked();
    draw(cx);

    let bounds = commit_button_bounds(cx);
    // Disabled button is present; clicking it must not open a commit window.
    let opens = Rc::new(RefCell::new(0usize));
    let opens_for_opener = opens.clone();
    cx.update(|_window, app| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |_request, _window, _cx| {
                *opens_for_opener.borrow_mut() += 1;
            },
            app,
        );
    });
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *opens.borrow(),
        0,
        "a disabled Commit button must not open the commit window"
    );
}

#[gpui::test]
async fn commit_button_is_disabled_with_nothing_to_commit(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    inspector.update(cx, |inspector, cx| {
        inspector.thread.update(cx, |thread, cx| {
            thread.set_folder_changes(
                FolderChangeSet {
                    diffs: Vec::new(),
                    versions: Vec::new(),
                    state: ChangesState::Read,
                },
                cx,
            );
        });
    });
    cx.run_until_parked();
    draw(cx);

    let opens = Rc::new(RefCell::new(0usize));
    let opens_for_opener = opens.clone();
    cx.update(|_window, app| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |_request, _window, _cx| {
                *opens_for_opener.borrow_mut() += 1;
            },
            app,
        );
    });
    let bounds = commit_button_bounds(cx);
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *opens.borrow(),
        0,
        "Commit must be disabled when there is nothing to commit"
    );
}

#[gpui::test]
async fn commit_button_opens_commit_window_for_working_folder(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    inspector.update(cx, |inspector, cx| {
        inspector.thread.update(cx, |thread, cx| {
            let diffs = vec![ComputedDiff::new(FileDiff {
                path: "src/main.rs".into(),
                old_text: Some("fn main() {}\n".to_string()),
                new_text: "fn main() { run(); }\n".to_string(),
            })];
            thread.set_folder_changes(
                FolderChangeSet {
                    versions: vec![1; diffs.len()],
                    diffs,
                    state: ChangesState::Read,
                },
                cx,
            );
        });
    });
    cx.run_until_parked();
    draw(cx);

    let opened_folder: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let opened_for = opened_folder.clone();
    cx.update(|_window, app| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |request, _window, _cx| {
                *opened_for.borrow_mut() = Some(request.folder);
            },
            app,
        );
    });

    let bounds = commit_button_bounds(cx);
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        opened_folder.borrow().as_deref(),
        Some(Path::new(ROOT)),
        "Commit must open for the session's working folder"
    );
}
