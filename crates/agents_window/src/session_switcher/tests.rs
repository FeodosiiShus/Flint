use gpui::{Modifiers, MouseButton, TestAppContext};
use ui::{ActivityIndicatorKind, AgentThreadStatus};

use super::*;
use crate::sidebar::tests::TestWindow;

/// Control is down while the switcher is used, and its release confirms.
fn hold_control(window: &mut TestWindow) {
    window.cx.simulate_modifiers_change(Modifiers::control());
}

fn release(window: &mut TestWindow) {
    window.cx.simulate_modifiers_change(Modifiers::none());
    window.draw();
}

fn is_open(window: &mut TestWindow) -> bool {
    window.draw();
    window.bounds("session-switcher").is_some()
}

/// The sessions the switcher lists, and the one it marks.
fn listed(window: &TestWindow) -> (Vec<ThreadId>, Option<ThreadId>) {
    window.view.read_with(&window.cx, |this, cx| {
        let switcher = this
            .session_switcher
            .as_ref()
            .expect("the switcher is open")
            .switcher
            .read(cx);
        (
            switcher
                .entries
                .iter()
                .map(|entry| entry.session.id)
                .collect(),
            switcher.selected_session(),
        )
    })
}

fn session_is_focused(window: &mut TestWindow, id: ThreadId) -> bool {
    let view = window.view.read_with(&window.cx, |this, _| {
        this.sessions
            .iter()
            .find(|session| session.id == id)
            .expect("the session exists")
            .view
            .clone()
    });
    window
        .cx
        .update(|window, cx| view.focus_handle(cx).contains_focused(window, cx))
}

fn start_page_is_focused(window: &mut TestWindow) -> bool {
    let view = window.view.clone();
    window.cx.update(|window, cx| {
        view.read(cx)
            .prompt_editor
            .focus_handle(cx)
            .is_focused(window)
    })
}

fn activity(window: &TestWindow, id: ThreadId) -> Option<ActivityIndicatorKind> {
    window
        .sidebar()
        .read_with(&window.cx, |sidebar, _| sidebar.summary(id)?.activity)
}

#[gpui::test]
async fn tapping_ctrl_tab_flips_between_the_last_two_sessions(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    let third = window.add("/code/app", "three");

    for expected in [second, third, second] {
        hold_control(&mut window);
        window.press("ctrl-tab");
        assert!(is_open(&mut window));
        release(&mut window);
        assert!(!is_open(&mut window));
        assert_eq!(window.active(), Some(expected));
        assert!(session_is_focused(&mut window, expected));
    }

    window.finish_turn(1);
    window.click(&format!("agent-session-row-{second}"));
    window.press("cmd-shift-h");
    window.hover(&format!("agents-history-row-{second}"));
    window.click(&format!("agents-history-archive-{second}"));
    assert_eq!(window.active(), Some(first));
    window.click("toggle-agents-history");
    hold_control(&mut window);
    window.press("ctrl-tab");
    assert!(is_open(&mut window));
    release(&mut window);
    assert_eq!(window.active(), Some(third));
    assert!(session_is_focused(&mut window, third));
}

#[gpui::test]
async fn stepping_previews_and_only_the_release_counts_as_a_visit(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/web", "two");
    let third = window.add("/code/app", "three");

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_eq!(
        listed(&window),
        (vec![third, second, first], Some(second)),
        "the sessions are listed by when they were last open, not by project"
    );
    assert_eq!(window.active(), Some(second), "the choice is shown at once");
    assert!(
        !session_is_focused(&mut window, second),
        "the switcher keeps the keyboard"
    );
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(first));
    release(&mut window);
    assert_eq!(window.active(), Some(first));

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_eq!(
        listed(&window),
        (vec![first, third, second], Some(third)),
        "passing the second session did not count as opening it"
    );
    release(&mut window);
}

#[gpui::test]
async fn ctrl_shift_tab_starts_from_the_oldest_and_turns_around(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    window.add("/code/app", "three");

    window
        .cx
        .simulate_modifiers_change(Modifiers::control_shift());
    window.press("ctrl-shift-tab");
    assert_eq!(window.active(), Some(first));
    window.press("ctrl-shift-tab");
    assert_eq!(window.active(), Some(second));

    // Only control holds the switcher open, so its direction can change.
    hold_control(&mut window);
    assert!(is_open(&mut window));
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(first));
    release(&mut window);
    assert_eq!(window.active(), Some(first));
    assert!(!is_open(&mut window));
}

#[gpui::test]
async fn escape_brings_back_what_was_shown(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    let second = window.add("/code/app", "two");

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_ne!(window.active(), Some(second));
    window.press("ctrl-escape");
    assert!(!is_open(&mut window));
    assert_eq!(window.active(), Some(second));
    assert!(session_is_focused(&mut window, second));
    release(&mut window);
    assert_eq!(window.active(), Some(second), "the release has no say left");

    // From the sidebar's search the keyboard goes back there.
    window.press("cmd-alt-;");
    hold_control(&mut window);
    window.press("ctrl-tab ctrl-escape");
    assert_eq!(window.active(), Some(second));
    assert!(window.filter_is_focused());
}

#[gpui::test]
async fn a_click_beside_the_switcher_dismisses_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    window.draw();
    let row = window
        .expect_bounds(&format!("agent-session-row-{first}"))
        .center();

    hold_control(&mut window);
    window.press("ctrl-tab");
    window.cx.simulate_click(row, Modifiers::control());
    assert!(!is_open(&mut window));
    assert_eq!(
        window.active(),
        Some(second),
        "the click goes to nothing under the switcher"
    );
}

#[gpui::test]
async fn the_start_page_switches_to_the_last_session_and_back(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let only = window.add("/code/app", "one");
    window.click("new-agent-session");
    assert_eq!(window.active(), None);

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(only));
    window.press("ctrl-escape");
    assert_eq!(window.active(), None);
    assert!(start_page_is_focused(&mut window));

    window.press("ctrl-tab");
    release(&mut window);
    assert_eq!(window.active(), Some(only));
    assert!(session_is_focused(&mut window, only));
}

#[gpui::test]
async fn one_session_has_nothing_to_switch_to(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.press("ctrl-tab");
    assert!(!is_open(&mut window));
    let only = window.add("/code/app", "one");
    window.press("ctrl-tab");
    assert!(!is_open(&mut window));
    assert!(session_is_focused(&mut window, only));
}

#[gpui::test]
async fn a_click_on_a_row_opens_its_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    window.add("/code/app", "two");
    let third = window.add("/code/app", "three");

    hold_control(&mut window);
    window.press("ctrl-tab");
    window.click(&format!("session-switcher-entry-{first}"));
    assert!(!is_open(&mut window));
    assert_eq!(window.active(), Some(first));
    assert!(session_is_focused(&mut window, first));

    // On macOS a click with control held arrives as a right click.
    window.press("ctrl-tab");
    window.draw();
    let row = window
        .expect_bounds(&format!("session-switcher-entry-{third}"))
        .center();
    window
        .cx
        .simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    window
        .cx
        .simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    assert!(!is_open(&mut window));
    assert_eq!(window.active(), Some(third));
}

#[gpui::test]
async fn pointing_at_a_row_and_the_arrow_keys_preview_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    let third = window.add("/code/app", "three");

    hold_control(&mut window);
    window.press("ctrl-tab");
    window.hover(&format!("session-switcher-entry-{first}"));
    assert_eq!(window.active(), Some(first));
    window.press("ctrl-up");
    assert_eq!(window.active(), Some(second));
    window.press("ctrl-down ctrl-down");
    assert_eq!(window.active(), Some(third), "the list wraps around");
    window.press("end");
    assert_eq!(window.active(), Some(first));
    window.press("home");
    assert_eq!(window.active(), Some(third));
    assert!(is_open(&mut window));
}

#[gpui::test]
async fn opened_without_a_held_key_it_waits_for_enter(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    window.add("/code/app", "two");
    window.cx.dispatch_action(ToggleSessionSwitcher::default());
    assert!(is_open(&mut window));
    release(&mut window);
    assert!(is_open(&mut window));
    window.press("enter");
    assert!(!is_open(&mut window));
    assert_eq!(window.active(), Some(first));
}

#[gpui::test]
async fn passing_a_finished_session_keeps_its_badge(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    window.finish_turn(0);
    assert_eq!(
        activity(&window, first),
        Some(ActivityIndicatorKind::Completed)
    );

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_eq!(window.active(), Some(first));
    assert_eq!(
        activity(&window, first),
        Some(ActivityIndicatorKind::Completed)
    );
    window.press("ctrl-tab");
    release(&mut window);
    assert_eq!(window.active(), Some(second));
    assert_eq!(
        activity(&window, first),
        Some(ActivityIndicatorKind::Completed),
        "it was only passed"
    );

    hold_control(&mut window);
    window.press("ctrl-tab");
    release(&mut window);
    assert_eq!(activity(&window, first), None, "opening it is a visit");
}

#[gpui::test]
async fn the_open_switcher_follows_its_sessions(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    let third = window.add("/code/app", "three");
    let status = |window: &TestWindow, id: ThreadId| {
        window.view.read_with(&window.cx, |this, cx| {
            let open = this.session_switcher.as_ref()?;
            let entries = &open.switcher.read(cx).entries;
            entries
                .iter()
                .find(|entry| entry.session.id == id)
                .map(|entry| entry.session.status)
        })
    };

    hold_control(&mut window);
    window.press("ctrl-tab");
    assert_eq!(status(&window, first), Some(AgentThreadStatus::Running));
    window.finish_turn(0);
    assert_eq!(status(&window, first), Some(AgentThreadStatus::Completed));

    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.remove_session(third, window, cx);
        this.store
            .update(cx, |store, cx| store.set_archived(third, true, cx));
    });
    assert_eq!(listed(&window), (vec![second, first], Some(second)));
    release(&mut window);
    assert_eq!(window.active(), Some(second));
}

#[gpui::test]
async fn stepping_past_the_edge_scrolls_the_list(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let sessions = (0..16)
        .map(|index| window.add("/code/app", &format!("task {index}")))
        .collect::<Vec<_>>();
    let oldest = format!("session-switcher-entry-{}", sessions[0]);
    hold_control(&mut window);
    window.press("ctrl-tab");
    let popup = window.expect_bounds("session-switcher");
    assert!(
        popup.bottom() < px(800.),
        "a long list does not leave the window"
    );
    assert!(
        window
            .bounds(&oldest)
            .is_none_or(|row| row.top() >= popup.bottom()),
        "the oldest session starts out of view"
    );
    window.press("ctrl-shift-tab ctrl-shift-tab");
    assert_eq!(window.active(), Some(sessions[0]));
    let row = window.expect_bounds(&oldest);
    assert!(row.top() >= popup.top() && row.bottom() <= popup.bottom());
}

#[gpui::test]
async fn a_new_session_takes_the_place_of_the_open_switcher(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    window.add("/code/app", "two");
    hold_control(&mut window);
    window.press("ctrl-tab");
    let spawned = window.add("/code/app", "three");
    assert!(!is_open(&mut window));
    assert_eq!(window.active(), Some(spawned));
    assert!(session_is_focused(&mut window, spawned));
}

#[gpui::test]
async fn the_switcher_fades_in_and_steps_from_its_first_frame(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    window.add("/code/app", "two");
    window.add("/code/app", "three");
    window
        .cx
        .update(|_, cx| ui::enable_surface_motion(true, cx));

    hold_control(&mut window);
    window.press("ctrl-tab");
    // The sessions behind it keep their indicators turning, so the window never stands still.
    ui::assert_fades_in(&mut window.cx, |cx| cx.simulate_keystrokes("ctrl-tab"));
    assert_eq!(window.active(), Some(first));
}
