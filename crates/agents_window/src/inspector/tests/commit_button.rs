//! The Commit… button: disabled with its reason, the working-agent note,
//! focus return, and opening the commit window for the working folder.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use settings::SettingsStore;

use super::toolbar::init_with_keymap;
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

/// Whether the drawn Commit button is enabled, observed on the rendered
/// button: a disabled button is not a tab stop, so walking the tab order
/// with `focus_next` from the panel handle never lands on it, while an
/// enabled one is reached. Asserts focus actually advances (the panel
/// handle is not itself a tab stop in these tests, so the first
/// `focus_next` moves to the first stop).
fn commit_button_shown_enabled(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) -> bool {
    draw(cx);
    let (panel, button) = inspector.read_with(cx, |inspector, cx| {
        (
            inspector.focus_handle(cx),
            inspector.toolbar.commit_button.read(cx).focus_handle(cx),
        )
    });
    cx.update(|window, cx| window.focus(&panel, cx));
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.update(|window, _| panel.is_focused(window)),
        "tab walk starts on the panel"
    );
    let mut advanced = false;
    for _ in 0..24 {
        cx.update(|window, cx| window.focus_next(cx));
        draw(cx);
        if !cx.update(|window, _| button.is_focused(window)) {
            advanced = true;
        }
        if cx.update(|window, _| button.is_focused(window)) {
            return true;
        }
    }
    assert!(advanced, "tab walk moved focus at all");
    false
}

fn push_commit_state(
    inspector: &Entity<Inspector>,
    cx: &mut TestAppContext,
    state: Option<(bool, bool)>,
    has_uncommitted: bool,
) {
    inspector.update(cx, |inspector, cx| {
        inspector.set_commit_state(
            crate::folder_changes::following::SessionCommitState {
                state,
                has_uncommitted,
            },
            cx,
        );
    });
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
    push_commit_state(&inspector, cx, Some((true, false)), false);
    draw(cx);
    assert_bounds(cx, "inspector-commit");
    assert!(
        !commit_button_shown_enabled(&inspector, cx),
        "with nothing uncommitted the rendered button is not a tab stop"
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
    push_commit_state(&inspector, cx, Some((false, false)), false);
    draw(cx);
    assert_bounds(cx, "inspector-commit");
    assert!(
        !commit_button_shown_enabled(&inspector, cx),
        "outside a repository the rendered button is not a tab stop"
    );
    let text = tooltip_text(cx, "inspector-commit").unwrap_or_default();
    assert!(
        text.contains("No Git repository"),
        "tooltip says why: {text:?}"
    );
}

#[gpui::test]
async fn inspector_commit_enabled_button_is_a_tab_stop(cx: &mut TestAppContext) {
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
    });
    cx.run_until_parked();
    push_commit_state(&inspector, cx, Some((true, false)), true);
    draw(cx);
    assert_bounds(cx, "inspector-commit");
    assert!(
        commit_button_shown_enabled(&inspector, cx),
        "with uncommitted changes the rendered button is reached by tabbing"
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
    push_commit_state(&inspector, cx, Some((true, false)), true);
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
    push_commit_state(&_inspector, cx, Some((true, false)), true);
    draw(cx);
    let opened = install_fake_opener(cx);

    // The user's keyboard is in the panel's search field, not on the
    // button: press the button with the mouse, and focus must come back
    // to the search field, not merely to the button.
    let search = _inspector.read_with(cx, |inspector, cx| {
        inspector.toolbar.search_bar.read(cx).focus_handle(cx)
    });
    cx.update(|window, cx| window.focus(&search, cx));
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.update(|window, _| search.is_focused(window)),
        "the search field holds the keyboard before the commit"
    );
    click_at(cx, "inspector-commit");
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        opened.borrow().as_deref(),
        Some(working.as_path()),
        "the commit window opens for the folder the session works in now"
    );
    assert!(
        cx.update(|window, _| search.is_focused(window)),
        "focus returns to the search field that held it before the commit window"
    );
}

#[gpui::test]
async fn inspector_commit_rereads_the_folder_after_the_working_prompt(cx: &mut TestAppContext) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (_inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    let first = path("trees/first");
    let second = path("trees/second");
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            folder_changes(vec![computed_file("b.txt", Some("old\n"), "new\n")]),
            cx,
        );
        thread.set_working_folder(Some(first.clone()), cx);
        thread.status = ThreadStatus::Working {
            since: std::time::Instant::now(),
        };
    });
    cx.run_until_parked();
    push_commit_state(&_inspector, cx, Some((true, false)), true);
    draw(cx);
    let opened = install_fake_opener(cx);

    click_at(cx, "inspector-commit");
    assert!(
        cx.has_pending_prompt(),
        "while the agent works the commit is announced first"
    );
    // While the prompt waits, the agent moves to another worktree.
    thread.update(cx, |thread, cx| {
        thread.set_working_folder(Some(second.clone()), cx);
    });
    cx.simulate_prompt_answer("Commit anyway");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        opened.borrow().as_deref(),
        Some(second.as_path()),
        "after the prompt the commit window opens for the folder the session works in now"
    );
}

#[gpui::test]
async fn inspector_commit_after_the_prompt_opens_nothing_when_nothing_is_left(
    cx: &mut TestAppContext,
) {
    init_commit_tests(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (_inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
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
    push_commit_state(&_inspector, cx, Some((true, false)), true);
    draw(cx);
    let opened = install_fake_opener(cx);

    click_at(cx, "inspector-commit");
    assert!(
        cx.has_pending_prompt(),
        "while the agent works the commit is announced first"
    );
    // While the prompt waits, the remaining change is committed elsewhere.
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
    push_commit_state(&_inspector, cx, Some((true, false)), false);
    cx.simulate_prompt_answer("Commit anyway");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        opened.borrow().as_deref(),
        None,
        "with nothing left to commit after the prompt, no commit window opens"
    );
}
