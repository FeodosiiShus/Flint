//! Committing and pushing from the Changes panel of the Agents window: the push, a
//! rejected push, a running agent, the keyboard, and the reasons the button is disabled.

use std::time::Duration;

use gpui::{Focusable as _, Modifiers, TestAppContext};

use super::external_git_tests::{
    COMMIT_BUTTON as COMMIT_BUTTON_SEL, COMMIT_MODAL_BODY as COMMIT_BODY_SEL,
    COMMIT_MODAL_BRANCH as COMMIT_BRANCH_SEL, COMMIT_MODAL_COMMIT as COMMIT_COMMIT_SEL,
    agents_window_is_active, dialog_texts, open_commit_dialog_from_changes, open_editor_window,
    session_with_changes_shown, type_commit_message, wait_for_painted, wait_for_tooltip_text,
    wait_until_head_moves, write_file,
};
use super::{AgentsTest, Fixture, git, rev, text};
use crate::thread::ChangesRange;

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

async fn click_commit_button(test: &mut AgentsTest, selector: &'static str) {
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
    let worktree = fixture.root.join("wt-push");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic-branch", text(&worktree)],
    );
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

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

    // Idle: no line.
    open_commit_dialog_from_changes(&mut test).await;
    test.draw();
    assert!(
        test.cx.debug_bounds(AGENT_WORKING).is_none(),
        "an idle agent adds no line"
    );
    test.cx.simulate_keystrokes("escape");
    test.cx.run_until_parked();
    for _ in 0..200 {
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
async fn clicking_commit_twice_while_it_opens_keeps_one_dialog(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // Two clicks in a row, before the first open has landed: the second
    // defer must find the claim and do nothing. Draw between the clicks so
    // the first defer has run; without a draw both defers would run together
    // and only the claim, not the race, would be exercised.
    test.click(COMMIT_BUTTON_SEL);
    test.draw();
    test.click(COMMIT_BUTTON_SEL);
    test.draw();
    wait_for_painted(&mut test, COMMIT_BODY_SEL, "the commit dialog").await;
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_some(),
        "one dialog stays open after a double click"
    );
    assert!(
        test.cx.debug_bounds(COMMIT_COMMIT_SEL).is_some(),
        "the dialog's commit button is there"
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
}

#[gpui::test]
async fn a_failed_opening_does_not_block_the_next_one(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // The folder stops being a repository, so the first open fails in its scan.
    let git_path = worktree.join(".git");
    let git_file = std::fs::read_to_string(&git_path).expect("a linked worktree's .git file");
    std::fs::remove_file(&git_path).expect("the .git file is removed");
    test.click(COMMIT_BUTTON_SEL);
    for _ in 0..200 {
        test.cx.run_until_parked();
        if test.cx.has_pending_prompt() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        test.cx.has_pending_prompt(),
        "the failed opening is reported, not swallowed"
    );
    test.cx.simulate_prompt_answer("OK");
    test.cx.run_until_parked();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "no dialog opens without a repository"
    );

    // It is a repository again, and the next click opens: the failed attempt
    // must not have left the opening claim held.
    std::fs::write(&git_path, git_file).expect("the .git file is restored");
    open_commit_dialog_from_changes(&mut test).await;
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_some(),
        "the dialog opens after a failed attempt"
    );
}

#[gpui::test]
async fn switching_session_while_opening_shows_no_dialog_over_the_new_session(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);
    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    // A second session in the same folder, started before the opening.
    // `start()` does nothing while a session is active, so go through the
    // new-session page first, as a user would.
    let first_id = test.active_id();
    test.write_task("second task");
    test.cx.dispatch_action(crate::NewSession);
    test.cx.run_until_parked();
    test.start().await;
    assert!(
        test.error().is_none(),
        "staging: starting the second session was not refused"
    );
    let second_id = test.active_id();
    assert_ne!(first_id, second_id, "two sessions exist");
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.activate_session(Some(first_id), window, cx);
    });
    test.cx.run_until_parked();

    // Click Commit… and wait until the opener has made its panel and the
    // Agents window is mirroring it: that is inside the opener's barrier and
    // buffer waits, past the Agents-side check. Switching now can only be
    // stopped by the opener asking again before it shows the modal.
    test.click(COMMIT_BUTTON_SEL);
    let mut mirroring = false;
    for _ in 0..500 {
        test.cx.run_until_parked();
        mirroring = test
            .view
            .read_with(&test.cx, |this, _| this.commit_layers.is_mirroring());
        if mirroring {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(mirroring, "the opening reached the detached panel");
    // Neither a modal bounds check nor a timer advance here: the barrier
    // resolves within a cycle, so switching in this same turn is what lands
    // inside the opener's wait; a later switch would find the dialog open.
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "staging: the dialog has not opened yet, the opener is still waiting"
    );
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.activate_session(Some(second_id), window, cx);
    });
    test.cx.run_until_parked();
    for _ in 0..200 {
        test.cx.run_until_parked();
        let stopped = test
            .view
            .read_with(&test.cx, |this, _| !this.commit_layers.is_mirroring());
        if stopped {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_BODY_SEL).is_none(),
        "no dialog appears over the session switched to"
    );
    assert!(
        !test
            .view
            .read_with(&test.cx, |this, _| { this.commit_layers.is_mirroring() }),
        "mirroring stops once the aborted panel is forgotten"
    );
}

async fn disabled_reason_text(test: &mut AgentsTest) -> Vec<String> {
    let bounds = test.expect_bounds(COMMIT_BUTTON_SEL);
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
