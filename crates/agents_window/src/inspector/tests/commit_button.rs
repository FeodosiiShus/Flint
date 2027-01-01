//! The Commit… button: disabled with its reason, the working-agent note,
//! focus return, and opening the commit window for the working folder.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use settings::SettingsStore;

use super::toolbar::{click_document, init_with_keymap};
use super::*;
use crate::thread::ThreadStatus;

type OpenedFolder = Rc<RefCell<Option<PathBuf>>>;

fn install_fake_opener(cx: &mut TestAppContext) -> OpenedFolder {
    let opened: OpenedFolder = Rc::new(RefCell::new(None));
    let recorded = opened.clone();
    cx.update(|cx| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |request, _window, _cx| {
                *recorded.borrow_mut() = Some(request.folder.clone());
                git_ui_core::commit_window::close_commit_window(
                    &request.folder,
                    git_ui_core::commit_window::CommitWindowOutcome {
                        closed: true,
                        may_have_changed: true,
                    },
                    _cx,
                );
            },
            cx,
        );
    });
    opened
}

fn init_commit_tests(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    cx.update(|cx| {
        if cx.try_global::<SettingsStore>().is_none() {
            let store = SettingsStore::test(cx);
            cx.set_global(store);
        }
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn tooltip_text(cx: &mut VisualTestContext, selector: &'static str) -> Option<String> {
    draw(cx);
    let bounds = cx.debug_bounds(selector)?;
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
    draw(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    if cx.debug_bounds("SURFACE-Tooltip").is_none() {
        return None;
    }
    let texts: Vec<String> = cx
        .update(|window, cx| window.read_accessibility_tree(cx))
        .into_iter()
        .filter_map(|node| {
            node.value()
                .map(|v| v.to_string())
                .or_else(|| node.label().map(|l| l.to_string()))
        })
        .collect();
    for phrase in ["Nothing to commit", "No Git repository", "still working"] {
        if let Some(text) = texts.iter().find(|text| text.contains(phrase)) {
            return Some(text.clone());
        }
    }
    texts.into_iter().find(|text| text.contains("Commit"))
}

fn commit_button_enabled(inspector: &Entity<Inspector>, cx: &mut TestAppContext) -> bool {
    inspector.read_with(cx, |inspector, cx| {
        let thread = inspector.thread.read(cx);
        thread.uncommitted_change_count() > 0
            && matches!(thread.changes_state(), crate::thread::ChangesState::Read)
    })
}

#[gpui::test]
async fn inspector_commit_disabled_without_changes_says_why(cx: &mut TestAppContext) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: Vec::new(),
                versions: Vec::new(),
                state: ChangesState::Read,
            },
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-commit");
    assert!(
        !commit_button_enabled(&inspector, cx),
        "with nothing uncommitted the button is disabled"
    );
    let text = tooltip_text(cx, "inspector-commit").unwrap_or_default();
    assert!(
        text.contains("Nothing to commit"),
        "tooltip says why: {text:?}"
    );
    // Clicking a disabled button opens nothing.
    let opened = install_fake_opener(cx);
    click_at(cx, "inspector-commit");
    assert_eq!(
        opened.borrow().as_deref(),
        None,
        "a disabled Commit… opens no commit window"
    );
}

#[gpui::test]
async fn inspector_commit_disabled_outside_a_repository_says_why(cx: &mut TestAppContext) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: Vec::new(),
                versions: Vec::new(),
                state: ChangesState::NoRepository,
            },
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-commit");
    assert!(!commit_button_enabled(&inspector, cx));
    let text = tooltip_text(cx, "inspector-commit").unwrap_or_default();
    assert!(
        text.contains("No Git repository"),
        "tooltip says why: {text:?}"
    );
}

#[gpui::test]
async fn inspector_commit_warns_while_the_agent_works(cx: &mut TestAppContext) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            folder_changes(vec![computed_file("b.txt", Some("old\n"), "new\n")]),
            cx,
        );
        thread.status = ThreadStatus::Working {
            since: std::time::Instant::now(),
        };
    });
    cx.run_until_parked();
    draw(cx);
    let opened = install_fake_opener(cx);

    click_at(cx, "inspector-commit");
    assert!(
        cx.has_pending_prompt(),
        "while the agent works the commit is announced first"
    );
    let (message, detail) = cx.pending_prompt().expect("a prompt is shown");
    assert!(
        message.contains("still working") || detail.contains("may still change"),
        "the prompt says files may still change: {message} / {detail}"
    );
    assert_eq!(
        opened.borrow().as_deref(),
        None,
        "no commit window before the user agrees"
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        opened.borrow().as_deref(),
        None,
        "cancelling the note opens no commit window"
    );
    let _ = inspector;
}

#[gpui::test]
async fn inspector_commit_opens_for_the_working_folder_and_focus_returns(cx: &mut TestAppContext) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (_inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    let working = path("trees/topic");
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            folder_changes(vec![computed_file("b.txt", Some("old\n"), "new\n")]),
            cx,
        );
        thread.set_working_folder(Some(working.clone()), cx);
    });
    cx.run_until_parked();
    draw(cx);
    let opened = install_fake_opener(cx);

    // Focus the button itself, then press it with the keyboard path.
    let button = _inspector.read_with(cx, |inspector, cx| {
        inspector.toolbar.commit_button.read(cx).focus_handle(cx)
    });
    cx.update(|window, cx| window.focus(&button, cx));
    cx.run_until_parked();
    draw(cx);
    click_document(cx);
    cx.update(|window, cx| window.focus(&button, cx));
    cx.run_until_parked();
    draw(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        opened.borrow().as_deref(),
        Some(working.as_path()),
        "the commit window opens for the folder the session works in now"
    );
    assert!(
        cx.update(|window, _| button.is_focused(window)),
        "focus returns to the Commit… button after the window closed"
    );
}
