//! Committing and pushing from the Changes panel of the Agents window: the push, a
//! rejected push, a running agent, the keyboard, and the reasons the button is disabled.

use std::time::Duration;

use gpui::{Focusable as _, Modifiers, TestAppContext};

use super::external_git_tests::{
    COMMIT_BUTTON as COMMIT_BUTTON_SEL, COMMIT_MODAL_BODY as COMMIT_BODY_SEL,
    COMMIT_MODAL_BRANCH as COMMIT_BRANCH_SEL, COMMIT_MODAL_COMMIT as COMMIT_COMMIT_SEL,
    agents_window_is_active, dialog_texts, open_commit_dialog_from_changes, open_editor_window,
    session_with_changes_shown, type_commit_message, wait_for_dialog_commit_buffer,
    wait_for_tooltip_text, wait_until_head_moves, write_file,
};
use super::{AgentsTest, Fixture, git, rev, text};
use crate::thread::{ChangesRange, ChangesState};

const COMMIT_AND_PUSH: &str = "commit-modal-commit-and-push-button";
const AGENT_WORKING: &str = "commit-modal-agent-working";
const BRANCH_RANGE: &str = "changes-range-branch";

fn bind_default_keymap(cx: &mut TestAppContext) {
    use settings::KeymapFileLoadResult;
    cx.update(|cx| {
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            KeymapFileLoadResult::Success { key_bindings }
            | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
    });
}

/// Clicks a commit dialog button once it is enabled: the panel reads the
/// changes a moment after the dialog opens, and a user clicks only then.
async fn click_commit_button(test: &mut AgentsTest, selector: &'static str) {
    wait_for_dialog_commit_buffer(test).await;
    let bounds = test
        .cx
        .debug_bounds(selector)
        .expect("the commit button is painted");
    test.cx.simulate_click(bounds.center(), Modifiers::none());
    test.cx.run_until_parked();
}

#[gpui::test]
async fn commit_and_push_from_changes_pushes_the_linked_worktree_branch(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    bind_default_keymap(cx);
    let fixture = Fixture::new();
    fixture.publish("topic-branch");
    // The worktree starts from the published tip, as a branch another clone
    // published would: pushing its commit then fast-forwards the remote.
    let worktree = fixture.root.join("wt-push");
    git(&fixture.app, &["fetch", "origin"]);
    git(
        &fixture.app,
        &[
            "worktree",
            "add",
            "-b",
            "topic-branch",
            text(&worktree),
            "origin/topic-branch",
        ],
    );
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;
    // The editor was opened last; the user is in the Agents window here.
    test.cx.deactivate_window();
    test.cx.update(|window, _| window.activate_window());
    assert!(agents_window_is_active(&mut test));

    open_commit_dialog_from_changes(&mut test).await;
    assert!(
        test.cx.debug_bounds(COMMIT_BRANCH_SEL).is_some(),
        "the dialog names the branch"
    );
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|t| t.contains("topic-branch")),
        "the dialog names the worktree's branch: {texts:?}"
    );

    type_commit_message(&mut test, "Push me");
    let head_before = rev(&worktree, "HEAD");
    click_commit_button(&mut test, COMMIT_AND_PUSH).await;

    // The dialog is gone at once; the commit and push run behind it.
    wait_until_head_moves(&mut test, &worktree, &head_before).await;
    let mut landed = String::new();
    for _ in 0..500 {
        landed = git(
            &fixture.root.join("origin.git"),
            &["rev-parse", "topic-branch"],
        );
        if !landed.is_empty() && landed == rev(&worktree, "HEAD") {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
        test.cx.run_until_parked();
    }
    assert_eq!(
        landed,
        rev(&worktree, "HEAD"),
        "the commit is on the remote's topic-branch"
    );
    assert_eq!(git(&worktree, &["log", "-1", "--format=%s"]), "Push me");
    assert!(
        agents_window_is_active(&mut test),
        "the Agents window stays in front"
    );
}

#[gpui::test]
async fn a_rejected_push_shows_the_editors_choices_over_the_agents_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    bind_default_keymap(cx);
    let fixture = Fixture::new();
    fixture.publish("topic-branch");
    let worktree = fixture.root.join("wt-rejected");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic-branch", text(&worktree)],
    );
    // The remote's topic-branch moves on without this worktree's knowledge.
    let remote_tip = fixture.publish("topic-branch");
    assert!(!remote_tip.is_empty());
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);
    git(
        &worktree,
        &["config", "branch.topic-branch.remote", "origin"],
    );
    git(
        &worktree,
        &[
            "config",
            "branch.topic-branch.merge",
            "refs/heads/topic-branch",
        ],
    );

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    open_commit_dialog_from_changes(&mut test).await;
    type_commit_message(&mut test, "Will be rejected");
    click_commit_button(&mut test, COMMIT_AND_PUSH).await;

    // The dialog closed at once; the rejection prompt must arrive over this window.
    for _ in 0..500 {
        test.cx.run_until_parked();
        if test.cx.has_pending_prompt() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        test.cx.has_pending_prompt(),
        "a rejected push offers its choices over the Agents window"
    );
    let (message, detail) = test.cx.pending_prompt().expect("the prompt is pending");
    assert_eq!(message, "Push Rejected", "the same title as in the editor");
    assert!(
        detail.contains("was rejected") && detail.contains("topic-branch"),
        "the same words as in the editor: {detail}"
    );
    assert!(
        agents_window_is_active(&mut test),
        "no editor window comes to the front for the rejection"
    );
    test.cx.simulate_prompt_answer("Cancel");
    test.cx.run_until_parked();
}

#[gpui::test]
async fn the_dialog_says_when_the_agents_session_is_still_working(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // Idle: the agent's turn has ended, so no line.
    crate::sidebar::tests::end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    bind_default_keymap(cx);
    open_commit_dialog_from_changes(&mut test).await;
    test.draw();
    assert!(
        test.cx.debug_bounds(AGENT_WORKING).is_none(),
        "an idle agent adds no line"
    );
    test.cx.simulate_keystrokes("escape");
    test.cx.run_until_parked();
    for _ in 0..200 {
        test.draw();
        if test.cx.debug_bounds(COMMIT_BODY_SEL).is_none() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }

    // Running: the line is there before anything is committed.
    let thread = test.view.read_with(&test.cx, |this, _| {
        this.active_session()
            .expect("a session is active")
            .thread
            .clone()
    });
    test.cx.update(|_window, cx| {
        thread.update(cx, |thread, _cx| {
            thread.status = crate::thread::ThreadStatus::Working {
                since: std::time::Instant::now(),
            };
        });
    });
    test.cx.run_until_parked();
    open_commit_dialog_from_changes(&mut test).await;
    test.draw();
    assert!(
        test.cx.debug_bounds(AGENT_WORKING).is_some(),
        "a working agent is named before committing"
    );
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|t| t.contains("still working")),
        "the line says the agent may still change files: {texts:?}"
    );
}

#[gpui::test]
async fn the_commit_dialog_opens_commits_and_closes_with_the_keyboard_only(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    bind_default_keymap(cx);
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // Focus the Changes panel, then tab to the Commit… button and press Enter on it.
    let panel_focus = test.view.read_with(&test.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        let view = session.view.read(cx);
        let inspector = view.review_panel().expect("the Changes panel is open");
        inspector.focus_handle(cx)
    });
    test.cx.update(|window, cx| window.focus(&panel_focus, cx));
    test.cx.run_until_parked();
    let mut opened = false;
    for _ in 0..100 {
        test.cx.simulate_keystrokes("tab");
        test.draw();
        if test.cx.debug_bounds(COMMIT_BUTTON_SEL).is_some() {
            // pressed every tab; success requires the dialog to appear
            // Enter on the focused button; a button answers on key-up.
            test.cx.simulate_keystrokes("enter");
            test.cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("enter").expect("the key is known"),
            });
            test.cx.run_until_parked();
            if test.cx.debug_bounds(COMMIT_BODY_SEL).is_some() {
                opened = true;
                break;
            }
        }
    }
    assert!(opened, "tabbing reaches Commit… and Enter opens the dialog");
    wait_for_dialog_commit_buffer(&mut test).await;

    // Type the message and commit with cmd-enter, the dialog's own binding.
    test.cx.simulate_input("By keyboard");
    test.cx.run_until_parked();
    let head_before = rev(&worktree, "HEAD");
    test.cx.simulate_keystrokes("cmd-enter");
    test.cx.run_until_parked();
    wait_until_head_moves(&mut test, &worktree, &head_before).await;
    assert_eq!(git(&worktree, &["log", "-1", "--format=%s"]), "By keyboard");

    // The dialog closed and focus is back on the Changes panel.
    for _ in 0..200 {
        test.draw();
        if test.cx.debug_bounds(COMMIT_BODY_SEL).is_none() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "the dialog closed after committing"
    );
    let back_on_panel = test.cx.update(|window, cx| {
        window
            .focused(cx)
            .is_some_and(|handle| handle == panel_focus || panel_focus.contains_focused(window, cx))
    });
    assert!(back_on_panel, "focus returns to the Changes panel");
    test.expect_changes(&[]).await;
}

#[gpui::test]
async fn clicking_commit_twice_keeps_one_dialog(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // Two clicks: the first opens the dialog, the second lands beside it on
    // the scrim, like beside every dialog, and closes it. That must not leave
    // a second dialog behind, and Commit… opens it again afterwards.
    test.click(COMMIT_BUTTON_SEL);
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_some(),
        "staging: one click opens the dialog"
    );
    test.click(COMMIT_BUTTON_SEL);
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "the second click beside the dialog closes it, like beside every dialog"
    );
    open_commit_dialog_from_changes(&mut test).await;
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_some(),
        "one dialog opens again after the double click"
    );
    assert!(
        test.cx.debug_bounds(COMMIT_COMMIT_SEL).is_some(),
        "the dialog's commit button is there"
    );
}

#[gpui::test]
async fn typing_right_after_the_click_reaches_the_loaded_message(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    test.click(COMMIT_BUTTON_SEL);
    test.cx.simulate_input("Typed at once");
    // Wait for the loaded buffer (the enabled Commit button), so the text
    // asserted below is the merge into the real buffer, not the stand-in's.
    wait_for_dialog_commit_buffer(&mut test).await;
    for _ in 0..500 {
        test.cx.run_until_parked();
        test.draw();
        if dialog_texts(&mut test)
            .iter()
            .any(|t| t.contains("Typed at once"))
        {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|t| t.contains("Typed at once")),
        "text typed before the buffer loaded is in the message: {texts:?}"
    );
}

#[gpui::test]
async fn a_dialog_cancelled_before_load_keeps_its_typed_message(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    bind_default_keymap(cx);
    // Click, type at once (buffer still loading), cancel before it loads.
    test.click(COMMIT_BUTTON_SEL);
    test.cx.simulate_input("Before load");
    test.cx.simulate_keystrokes("escape");
    test.cx.run_until_parked();
    for _ in 0..200 {
        test.draw();
        if test.cx.debug_bounds(COMMIT_BODY_SEL).is_none() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "escape closes the dialog"
    );

    open_commit_dialog_from_changes(&mut test).await;
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|t| t.contains("Before load")),
        "reopening shows text typed before load: {texts:?}"
    );
}

#[gpui::test]
async fn a_cancelled_dialog_keeps_its_typed_message(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    bind_default_keymap(cx);
    open_commit_dialog_from_changes(&mut test).await;
    type_commit_message(&mut test, "Kept draft");
    test.cx.simulate_keystrokes("escape");
    test.cx.run_until_parked();
    for _ in 0..200 {
        test.draw();
        if test.cx.debug_bounds(COMMIT_BODY_SEL).is_none() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "escape closes the dialog"
    );

    open_commit_dialog_from_changes(&mut test).await;
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|t| t.contains("Kept draft")),
        "reopening shows the message that was typed: {texts:?}"
    );

    // Committing clears the draft: reopening starts empty.
    click_commit_button(&mut test, COMMIT_COMMIT_SEL).await;
    for _ in 0..500 {
        test.cx.run_until_parked();
        if git(&worktree, &["log", "-1", "--format=%s"]) == "Kept draft" {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert_eq!(git(&worktree, &["log", "-1", "--format=%s"]), "Kept draft");
    // A second change, so there is something to commit when reopening.
    let second = worktree.join("packages/web/second.ts");
    write_file(&second, "export const two = 2\n");
    git(&worktree, &["add", "packages/web/second.ts"]);
    test.expect_changes(&[second.as_path()]).await;
    open_commit_dialog_from_changes(&mut test).await;
    let texts = dialog_texts(&mut test);
    assert!(
        !texts.iter().any(|t| t.contains("Kept draft")),
        "a commit clears the draft: {texts:?}"
    );
}

async fn commit_button_reason(test: &mut AgentsTest) -> String {
    let texts = disabled_reason_text(test).await;
    texts
        .iter()
        .find(|text| {
            text.contains("No changes to commit")
                || text.contains("not in a Git repository")
                || text.contains("Commit the changes")
        })
        .cloned()
        .unwrap_or_else(|| texts.join(" "))
}

async fn wait_working_changes(test: &mut AgentsTest, uncommitted: usize) {
    for _ in 0..500 {
        let shown = test.view.read_with(&test.cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            session.thread.read(cx).working_changes()
        });
        if shown == (ChangesState::Read, uncommitted) {
            return;
        }
        test.cx.executor().advance_clock(Duration::from_millis(500));
        test.cx.run_until_parked();
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the working folder's changes never become {uncommitted}");
}

/// Moving the session between two folders that are both followed already must
/// rework the commit button for the folder it works in now, in both directions.
#[gpui::test]
async fn the_commit_button_follows_the_working_folder_between_followed_folders(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let changed = worktree.join("packages/web/index.ts");
    write_file(&changed, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    // The session starts in the linked worktree, which has the change; the
    // main folder has none of its own. Enter each once, so both are followed.
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[changed.as_path()]).await;
    wait_working_changes(&mut test, 1).await;
    // Enter the main folder once, so both are followed; no need to return yet.
    test.report_working_in(&fixture.app).await;
    wait_working_changes(&mut test, 0).await;
    test.report_working_in(&worktree).await;
    wait_working_changes(&mut test, 1).await;

    // With changes in the folder worked in: the button is enabled.
    settle_commit_button(&mut test).await;
    test.draw();
    let reason = commit_button_reason(&mut test).await;
    assert!(
        reason.contains("Commit the changes"),
        "enabled with changes in the folder worked in: {reason:?}"
    );

    // In the main folder, which has no changes of its own: disabled.
    test.report_working_in(&fixture.app).await;
    wait_working_changes(&mut test, 0).await;
    // Drive the inspector's cached commit state off the thread, as a render
    // after this move would.
    let inspector = test.view.read_with(&test.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        session
            .view
            .read(cx)
            .review_panel()
            .cloned()
            .expect("the Changes panel is open")
    });
    test.cx.update(|window, cx| {
        inspector.update(cx, |inspector, cx| {
            inspector.refresh_commit_state(window, cx);
        });
    });
    settle_commit_button(&mut test).await;
    test.draw();
    let reason = commit_button_reason(&mut test).await;
    assert!(
        reason.contains("No changes to commit"),
        "disabled after moving to the folder without changes: {reason:?}"
    );
    let bounds = test.expect_bounds(COMMIT_BUTTON_SEL);
    test.cx.simulate_click(bounds.center(), Modifiers::none());
    test.cx.run_until_parked();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "no dialog opens for the folder without changes"
    );

    // Back in the worktree: enabled again, and the dialog opens.
    test.report_working_in(&worktree).await;
    wait_working_changes(&mut test, 1).await;
    test.cx.update(|window, cx| {
        inspector.update(cx, |inspector, cx| {
            inspector.refresh_commit_state(window, cx);
        });
    });
    settle_commit_button(&mut test).await;
    test.draw();
    let reason = commit_button_reason(&mut test).await;
    assert!(
        reason.contains("Commit the changes"),
        "enabled again back in the folder with changes: {reason:?}"
    );
    open_commit_dialog_from_changes(&mut test).await;
    assert!(
        test.cx.debug_bounds(COMMIT_BRANCH_SEL).is_some(),
        "the dialog opens for the worktree again"
    );
}

/// Lets the inspector observe the thread's latest changes and redraw, so its
/// cached commit state is the one the button is painted with. The inspector
/// already refreshes itself when the thread changes and when the folder
/// moves, so a few parked passes are enough; polling a fixed count only
/// makes this test run long.
async fn settle_commit_button(test: &mut AgentsTest) {
    for _ in 0..3 {
        test.cx.run_until_parked();
        test.draw();
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.cx.run_until_parked();
}

async fn disabled_reason_text(test: &mut AgentsTest) -> Vec<String> {
    let bounds = test.expect_bounds(COMMIT_BUTTON_SEL);
    // Leave the button first, so a tooltip already showing its previous text
    // is replaced by the one painted now.
    test.cx.simulate_mouse_move(
        gpui::point(gpui::px(1.), gpui::px(1.)),
        None,
        Modifiers::none(),
    );
    test.cx.executor().advance_clock(Duration::from_secs(1));
    test.cx.run_until_parked();
    test.draw();
    test.cx
        .simulate_mouse_move(bounds.center(), None, Modifiers::none());
    test.cx.executor().advance_clock(Duration::from_secs(2));
    wait_for_tooltip_text(test).await
}

#[gpui::test]
async fn the_commit_button_is_disabled_outside_a_repository(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let plain = fixture.root.join("plain");
    std::fs::create_dir_all(&plain).expect("the plain folder is made");
    std::fs::write(plain.join("notes.txt"), "notes\n").expect("the file is written");

    let mut test = session_with_changes_shown(&plain, cx).await;
    let texts = disabled_reason_text(&mut test).await;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("This folder is not in a Git repository")),
        "the button says why it is disabled: {texts:?}"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_without_an_editor_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let file = fixture.app.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");

    // No editor window is opened: the session alone.
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    test.expect_changes(&[file.as_path()]).await;
    let texts = disabled_reason_text(&mut test).await;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Open the editor first to commit from here")),
        "the button says why it is disabled: {texts:?}"
    );
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "no dialog opens without an editor window"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_on_the_branch_range_without_uncommitted_changes(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    // One commit on a topic branch, nothing uncommitted.
    let worktree = fixture.root.join("wt-branch");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic-branch", text(&worktree)],
    );
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);
    git(&worktree, &["commit", "-q", "-m", "topic work"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[]).await;

    test.click(BRANCH_RANGE);
    // The branch range lists the commit's file; there is still nothing to commit.
    test.view.read_with(&test.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        let thread = session.thread.read(cx);
        assert_eq!(thread.changes_range(), ChangesRange::Branch);
        assert!(thread.branch_commit_count() > 0, "the branch has commits");
        assert_eq!(
            thread.uncommitted_file_count(),
            0,
            "but nothing is uncommitted"
        );
    });
    test.cx.executor().advance_clock(Duration::from_millis(400));
    test.cx.run_until_parked();

    let texts = disabled_reason_text(&mut test).await;
    assert!(
        texts.iter().any(|t| t.contains("No changes to commit")),
        "the button is disabled on the Branch range: {texts:?}"
    );
    let bounds = test.expect_bounds(COMMIT_BUTTON_SEL);
    test.cx.simulate_click(bounds.center(), Modifiers::none());
    test.cx.run_until_parked();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "no dialog opens with nothing to commit"
    );
}
