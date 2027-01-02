//! The Commit… button of the Changes panel: in a linked worktree it commits
//! one of two files on that worktree's branch over the Agents window, the
//! list then shows only the other file, and the focus returns; disabled
//! with its reason when there is nothing to commit or no repository; and
//! the note while the agent works.

use std::{path::Path, time::Duration};

use gpui::{Modifiers, TestAppContext, VisualContext as _};
use serde_json::json;

use super::super::{AgentsTest, Fixture, git};
use crate::{ToggleReview, sidebar::tests::end_turn};
use ui::SurfaceKind;

const COMMIT: &str = "inspector-commit";
const COMMIT_BUTTON: &str = "commit-modal-commit-button";

async fn session_in_folder(folder: &Path, cx: &mut TestAppContext) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx
        .update(|_, cx| workspace::AppState::set_global(app_state, cx));
    test.cx.cx.update(|cx| {
        git_ui::init(cx);
        for keymap in [
            include_str!("../../../../../assets/keymaps/default-macos.json"),
            include_str!("../../../../../assets/keymaps/macos/jetbrains.json"),
            include_str!("../../../../../assets/keymaps/specific-overrides-macos.json"),
        ] {
            let bindings = match settings::KeymapFile::load(keymap, cx) {
                settings::KeymapFileLoadResult::Success { key_bindings }
                | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
                    key_bindings
                }
                settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                    panic!("the keymap does not parse: {error}")
                }
            };
            cx.bind_keys(bindings);
        }
    });
    test.write_task("change two files");
    test.start().await;
    test.cx.dispatch_action(ToggleReview);
    test.cx.run_until_parked();
    for _ in 0..20 {
        test.cx.executor().advance_clock(Duration::from_millis(400));
        test.cx.run_until_parked();
        test.draw();
        if test.bounds(COMMIT).is_some() {
            break;
        }
    }
    test
}

fn change_files(test: &mut AgentsTest, folder: &Path) {
    std::fs::write(folder.join("one.txt"), "one\n").expect("one is written");
    std::fs::write(folder.join("two.txt"), "two\n").expect("two is written");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
        "kind": "edit", "status": "completed", "content": [
            {"type": "diff", "path": folder.join("one.txt").display().to_string(),
                "oldText": null, "newText": "one\n"},
            {"type": "diff", "path": folder.join("two.txt").display().to_string(),
                "oldText": null, "newText": "two\n"},
        ]}),
    );
    test.cx.run_until_parked();
}

async fn settle_changes(test: &mut AgentsTest) {
    for _ in 0..100 {
        test.cx.run_until_parked();
        test.cx.executor().advance_clock(Duration::from_millis(200));
        test.draw();
        let count = test.view.read_with(&test.cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .thread
                .read(cx)
                .uncommitted_file_count()
        });
        if count == 2 && test.bounds("file-head-file-name").is_some() {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(20)).await;
    }
}

fn hover_tooltip(test: &mut AgentsTest) -> String {
    test.hover(COMMIT);
    test.cx.executor().advance_clock(Duration::from_secs(2));
    test.cx.run_until_parked();
    test.draw();
    let selector = SurfaceKind::Tooltip.debug_selector();
    assert!(
        test.bounds(&selector).is_some(),
        "the disabled button shows its tooltip"
    );
    test.cx
        .update(|window, cx| {
            window
                .read_accessibility_tree(cx)
                .into_iter()
                .filter_map(|node| node.value().or(node.label()).map(str::to_string))
                .collect::<Vec<_>>()
        })
        .iter()
        .filter(|text| text.contains("Commit…"))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

async fn find_commit_window(test: &mut AgentsTest) -> gpui::VisualTestContext {
    for _ in 0..200 {
        test.cx.run_until_parked();
        let agents_id = test.cx.window_handle().window_id();
        if let Some(handle) = test.cx.cx.read(|cx| {
            cx.windows()
                .into_iter()
                .find(|h| h.window_id() != agents_id)
        }) {
            return gpui::VisualTestContext::from_window(handle, &mut test.cx.cx);
        }
        test.cx.executor().timer(Duration::from_millis(20)).await;
    }
    assert!(
        false,
        "the commit window opened, windows={:?}",
        test.cx.cx.read(|cx| cx.windows().len())
    );
    unreachable!()
}

fn click_in(window: &mut gpui::VisualTestContext, selector: &'static str) {
    window.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    window.run_until_parked();
    let bounds = window
        .debug_bounds(selector)
        .expect("the selector is painted");
    window.simulate_click(bounds.center(), Modifiers::none());
    window.run_until_parked();
}

async fn commit_one(window: &mut gpui::VisualTestContext, folder: &Path, message: &str) {
    for _ in 0..200 {
        window.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        window.run_until_parked();
        if window.debug_bounds("INPUT_FIELD").is_some() {
            break;
        }
        window.executor().timer(Duration::from_millis(20)).await;
    }
    let field = window
        .debug_bounds("INPUT_FIELD")
        .expect("the message field is painted");
    window.simulate_click(field.center(), Modifiers::none());
    window.run_until_parked();
    window.simulate_input(message);
    window.run_until_parked();
    window.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    window.run_until_parked();
    assert!(
        window.debug_bounds(COMMIT_BUTTON).is_some(),
        "the commit button is painted"
    );
    for _ in 0..300 {
        window.run_until_parked();
        if git(folder, &["log", "-1", "--format=%s"]) == message {
            return;
        }
        window.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        window.run_until_parked();
        if window.debug_bounds("commit-modal-error-banner").is_some() {
            let texts = window.update(|w, cx| {
                w.read_accessibility_tree(cx)
                    .into_iter()
                    .filter_map(|n| n.value().or(n.label()).map(str::to_string))
                    .collect::<Vec<_>>()
            });
            assert!(false, "commit failed: {texts:?}");
        }
        if window.debug_bounds(COMMIT_BUTTON).is_some() {
            click_in(window, COMMIT_BUTTON);
        }
        window.executor().timer(Duration::from_millis(20)).await;
    }
    let texts = window.update(|w, cx| {
        w.read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|n| n.value().or(n.label()).map(str::to_string))
            .collect::<Vec<_>>()
    });
    assert!(false, "commit never landed: {texts:?}");
}

#[gpui::test]
async fn the_commit_button_commits_one_file_in_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("topic");
    let mut test = session_in_folder(&linked, cx).await;
    change_files(&mut test, &linked);
    git(&linked, &["add", "one.txt"]);
    git(&linked, &["config", "user.name", "Test"]);
    git(&linked, &["config", "user.email", "test@example.com"]);
    end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    settle_changes(&mut test).await;
    test.expect_bounds(COMMIT);
    let before = test.view.read_with(&test.cx, |this, cx| {
        this.active_session()
            .expect("a session is active")
            .thread
            .read(cx)
            .uncommitted_file_count()
    });
    assert_eq!(before, 2, "both files are uncommitted");

    test.click(COMMIT);
    let mut commit_cx = find_commit_window(&mut test).await;
    commit_one(&mut commit_cx, &linked, "Commit one file").await;

    for _ in 0..200 {
        test.cx.run_until_parked();
        test.cx.executor().timer(Duration::from_millis(20)).await;
        let logged = git(&linked, &["log", "-1", "--format=%s"]);
        if logged == "Commit one file" {
            break;
        }
    }
    assert_eq!(
        git(&linked, &["log", "-1", "--format=%s"]),
        "Commit one file"
    );
    assert_eq!(
        git(&linked, &["branch", "--show-current"]),
        "topic",
        "the commit is on the worktree's branch"
    );
    assert_eq!(
        git(&linked, &["status", "--porcelain"]),
        "?? two.txt",
        "only the other file stays uncommitted"
    );
    for _ in 0..50 {
        test.cx.run_until_parked();
        test.cx.executor().advance_clock(Duration::from_millis(200));
        test.draw();
        let count = test.view.read_with(&test.cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .thread
                .read(cx)
                .uncommitted_file_count()
        });
        if count == 1 {
            break;
        }
    }
    assert_eq!(
        test.view.read_with(&test.cx, |this, cx| {
            this.active_session()
                .expect("a session is active")
                .thread
                .read(cx)
                .uncommitted_file_count()
        }),
        1,
        "the list shows only the other file afterwards"
    );
    let _ = &fixture;
}

#[gpui::test]
async fn the_commit_button_is_disabled_without_anything_to_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = session_in_folder(&fixture.app, cx).await;
    end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    test.hover(COMMIT);
    let tooltip = hover_tooltip(&mut test);
    assert!(
        tooltip.contains("there is nothing to commit"),
        "the disabled button says why: {tooltip:?}"
    );
    test.click(COMMIT);
    test.cx.run_until_parked();
    let agents_id = test.cx.window_handle().window_id();
    assert!(
        test.cx
            .cx
            .read(|cx| cx.windows().into_iter().all(|h| h.window_id() == agents_id)),
        "a disabled button opens no window"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_outside_a_repository(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("the folder is made");
    let folder = directory.path().canonicalize().expect("the folder exists");
    let mut test = session_in_folder(&folder, cx).await;
    let tooltip = hover_tooltip(&mut test);
    assert!(
        tooltip.contains("not in a Git repository"),
        "the disabled button says why: {tooltip:?}"
    );
    let _ = directory;
}

#[gpui::test]
async fn committing_while_the_agent_works_asks_first(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = session_in_folder(&fixture.app, cx).await;
    change_files(&mut test, &fixture.app);
    settle_changes(&mut test).await;
    // The turn is not ended: the agent is still working.
    test.click(COMMIT);
    let (message, detail) = test.wait_for_prompt().await;
    assert!(message.contains("still working"), "{message}");
    assert!(detail.contains("may change more"), "{detail}");
    test.cx.simulate_prompt_answer("Cancel");
    test.cx.run_until_parked();
    let agents_id = test.cx.window_handle().window_id();
    assert!(
        test.cx
            .cx
            .read(|cx| cx.windows().into_iter().all(|h| h.window_id() == agents_id)),
        "cancelling opens no commit window"
    );
}

#[gpui::test]
async fn the_commit_button_is_reached_with_the_keyboard_and_focus_returns(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = session_in_folder(&fixture.app, cx).await;
    change_files(&mut test, &fixture.app);
    git(&fixture.app, &["add", "one.txt"]);
    git(&fixture.app, &["config", "user.name", "Test"]);
    git(&fixture.app, &["config", "user.email", "test@example.com"]);
    end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    settle_changes(&mut test).await;
    test.cx
        .simulate_resize(gpui::size(gpui::px(1900.), gpui::px(900.)));
    test.draw();
    // Click into the diff, as the diff-note keyboard tests do, and put the
    // keyboard in its editor explicitly: a click on the document's centre
    // can land outside the editor's own area. Then Tab through the header
    // with real keystrokes. Tab in the message field is swallowed by
    // design, so it never reaches the panel.
    test.click("inspector-changes-document");
    let mut diff_handle = None;
    test.view.update_in(&mut test.cx, |this, window, cx| {
        let panel = this
            .active_session()
            .expect("a session is active")
            .view
            .read(cx)
            .review_panel()
            .expect("the panel is open")
            .clone();
        let handle = panel.read_with(cx, |inspector, cx| {
            crate::inspector::commit_button::diff_focus(inspector, cx)
        });
        diff_handle = Some(handle.clone());
        window.focus(&handle, cx);
    });
    test.draw();
    let button_focus = test.view.read_with(&test.cx, |this, cx| {
        let panel = this
            .active_session()
            .expect("a session is active")
            .view
            .read(cx)
            .review_panel()
            .expect("the panel is open")
            .clone();
        panel.read_with(cx, |inspector, _| {
            crate::inspector::commit_button::commit_button_focus(inspector)
        })
    });
    assert!(
        button_focus.tab_stop && button_focus.tab_index == 0,
        "the Commit… button is a tab stop"
    );
    let diff_now = format!("{:?}", test.cx.update(|window, cx| window.focused(cx)));
    assert_eq!(
        diff_now,
        diff_handle
            .map(|handle| format!("Some({handle:?})"))
            .unwrap_or_default(),
        "the keyboard is in the diff editor"
    );
    let mut reached = false;
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..200 {
        test.cx.update(|window, cx| window.focus_next(cx));
        test.draw();
        test.cx.run_until_parked();
        let focused = test.cx.update(|window, cx| {
            window
                .focused(cx)
                .map(|handle| format!("{handle:?}"))
                .unwrap_or_else(|| "none".into())
        });
        if focused == format!("{button_focus:?}") {
            reached = true;
            break;
        }
        if seen.is_empty() || seen.last() != Some(&focused) {
            seen.push(focused.clone());
        }
        if seen.len() > 40 {
            break;
        }
    }
    assert!(
        reached,
        "Tab reaches the Commit… button, want {button_focus:?}, saw {seen:?}"
    );
    // Enter on the focused button: key-down then key-up, as the app
    // delivers them, synthesizes the button's click.
    assert!(
        test.bounds(COMMIT).is_some(),
        "the Commit… button is painted while focused"
    );
    test.cx.simulate_keystrokes("enter");
    test.cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("enter"),
    });
    test.cx.run_until_parked();
    let mut commit_cx = find_commit_window(&mut test).await;
    commit_one(&mut commit_cx, &fixture.app, "Keyboard commit").await;
    for _ in 0..200 {
        test.cx.run_until_parked();
        if git(&fixture.app, &["log", "-1", "--format=%s"]) == "Keyboard commit" {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(20)).await;
    }
    assert_eq!(
        git(&fixture.app, &["log", "-1", "--format=%s"]),
        "Keyboard commit"
    );
    for _ in 0..50 {
        test.cx.run_until_parked();
        test.draw();
        let focused = test
            .cx
            .update(|window, cx| window.focused(cx) == Some(button_focus.clone()));
        if focused {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(20)).await;
    }
    let focused = test
        .cx
        .update(|window, cx| window.focused(cx) == Some(button_focus));
    assert!(focused, "the focus returns to the Commit… button");
}
