use std::time::Duration;

use gpui::{Modifiers, TestAppContext, px};

use super::tests::TestWindow;

mod search_keys_tests;
mod session_icon_tests;
mod show_more_tests;
mod tooltip_tests;
mod worktree_repository_tests;

#[gpui::test]
async fn session_rows_are_one_line_with_state_time_and_action_at_the_right(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.cx.update(|window, _| window.activate_window());
    window.draw();
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window.draw();

    let first_row = window.expect_bounds(&format!("agent-session-row-{first}"));
    let second_row = window.expect_bounds(&format!("agent-session-row-{second}"));
    assert_eq!(first_row.size.height, px(32.));
    assert_eq!(second_row.size.height, px(32.));
    assert_eq!((first_row.top() - second_row.top()).abs(), px(34.));

    let state = window.expect_bounds(&format!("agent-session-snake-{first}"));
    assert_eq!(
        state.size.width,
        px(16.),
        "the ring stands in a 16 px place"
    );
    assert!(
        first_row.contains(&state.center()) && state.center().x > first_row.center().x,
        "the state sits at the right of the row: {state:?} in {first_row:?}"
    );
    let ring = window.cx.update(|window, _| {
        let scale = window.scale_factor();
        let centre = state.center().scale(scale);
        window.painted_quads().into_iter().any(|quad| {
            quad.bounds.contains(&centre)
                && quad.background.is_transparent()
                && !quad.border_color.is_transparent()
                && quad.bounds.size.width == px(14.).scale(scale)
        })
    });
    assert!(ring, "a working session turns a ring, as in the design");

    window.hover(&format!("agent-session-row-{first}"));
    let stop = window.expect_bounds(&format!("agent-session-stop-{first}"));
    assert!(
        first_row.contains(&stop.center()) && stop.center().x > first_row.center().x,
        "the action takes the state's place on the right: {stop:?} in {first_row:?}"
    );
    assert!(
        window
            .bounds(&format!("agent-session-snake-{first}"))
            .is_none(),
        "the state gives way to the action"
    );

    window.finish_turn(1);
    window.draw();
    let second_row = window.expect_bounds(&format!("agent-session-row-{second}"));
    let time = window.expect_bounds("thread-item-time");
    assert!(
        second_row.contains(&time.center()) && time.center().x > second_row.center().x,
        "the time sits at the right when the row has no state: {time:?} in {second_row:?}"
    );
}

#[gpui::test]
async fn changes_and_worktree_are_in_the_tooltip_and_not_in_the_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    let id = window.add_in(
        "/code/app",
        "/trees/quiet-otter",
        Some("agent/login"),
        "Review repo updates",
    );
    window.view.update(&mut window.cx, |this, cx| {
        let thread = this
            .active_session()
            .expect("the session is shown")
            .thread
            .clone();
        thread.update(cx, |thread, cx| {
            thread.set_changed_texts(&[("/trees/quiet-otter/a.rs", Some("a\n"), "b\nc\n")], cx);
        });
    });
    window.cx.run_until_parked();
    window.draw();

    let row = window.expect_bounds(&format!("agent-session-row-{id}"));
    assert_eq!(row.size.height, px(32.));
    assert_eq!(window.bounds("thread-item-tooltip-diff"), None);

    window.hover(&format!("agent-session-row-{id}"));
    window.cx.executor().advance_clock(Duration::from_secs(2));
    window.cx.run_until_parked();
    window.draw();

    let tooltip = window.expect_bounds("thread-item-tooltip");
    let meta = window.expect_bounds("thread-item-tooltip-meta");
    let worktree = window.expect_bounds("thread-item-tooltip-detail-0");
    let diff = window.expect_bounds("thread-item-tooltip-diff");
    assert!(tooltip.contains(&meta.center()));
    assert!(meta.contains(&worktree.center()));
    assert!(meta.contains(&diff.center()));
    assert!(
        !row.contains(&diff.center()),
        "the changed lines are not painted in the row: {diff:?} in {row:?}"
    );
}

#[gpui::test]
async fn the_title_stands_at_the_left_of_the_conversation_without_location(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add_in(
        "/code/app",
        "/trees/quiet-otter",
        Some("agent/login"),
        "Review repo updates",
    );
    window.draw();

    let title_row = window.expect_bounds("agents-title-row");
    let title = window.expect_bounds("agents-session-header");
    let conversation = window.expect_bounds("thread-island");
    assert_eq!(window.bounds("agents-session-folder"), None);
    assert_eq!(window.bounds("agents-session-branch"), None);
    assert_eq!(window.bounds("agents-session-subtitle"), None);
    assert!(
        title.left() >= conversation.left() - px(1.)
            && title.left() <= conversation.left() + px(12.),
        "the title starts at the conversation's left edge: {title:?} vs {conversation:?}"
    );
    assert!(
        title.left() < title_row.center().x,
        "the title stands at the left, not in the middle"
    );
}

#[gpui::test]
async fn the_start_page_column_is_the_card_width_with_the_pills_above_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.draw();

    let card = window.expect_bounds("start-session-card");
    assert_eq!(card.size.width, px(768.));
    let mut left = px(0.);
    for selector in [
        "harness-pill-kiro-cli",
        "harness-pill-omp",
        "harness-pill-claude",
        "harness-pill-codex",
    ] {
        let pill = window.expect_bounds(selector);
        assert_eq!(pill.size.height, px(30.));
        assert!(
            pill.bottom() <= card.top(),
            "{selector} stands above the card: {pill:?} vs {card:?}"
        );
        assert!(pill.left() > left, "{selector} follows the pill before it");
        left = pill.left();
    }
}

#[gpui::test]
async fn the_sidebar_is_as_wide_as_in_the_design(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "first");
    window.draw();

    let conversation = window.expect_bounds("thread-island");
    assert_eq!(conversation.left(), px(260.));
    let title = window.expect_bounds("agents-session-header");
    assert_eq!(title.left(), px(272.));
    let search = window.expect_bounds("agents-sidebar-filter");
    assert_eq!((search.left(), search.right()), (px(8.), px(252.)));
    let row = window.expect_bounds(&format!("agent-session-row-{id}"));
    assert_eq!((row.left(), row.right()), (px(8.), px(252.)));
}

#[gpui::test]
async fn a_row_with_its_menu_open_shows_no_tooltip_over_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "work");
    let row = format!("agent-session-row-{id}");
    let position = window.expect_bounds(&row).center();
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, Modifiers::none());
    window.cx.run_until_parked();
    window.draw();
    window.hover(&row);
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(2));
    window.cx.run_until_parked();
    window.draw();
    assert!(
        window.bounds("MENU_ITEM-Rename").is_some(),
        "the menu is open"
    );
    assert_eq!(window.bounds("thread-item-tooltip"), None);
}
