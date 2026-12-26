//! The side panel's width: dragged, expanded and kept.

use std::time::Duration;

use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, TestAppContext, point, px, size,
};

use crate::{sidebar::tests::TestWindow, thread_store::ThreadId};

const HANDLE: &str = "agents-panel-resize-handle";
const WIDTH_KEY: &str = "agents_window_side_panel_width";
const WIDTH_SAVE_DELAY: Duration = Duration::from_millis(300);

fn open_panel(width: f32, cx: &mut TestAppContext) -> (TestWindow, ThreadId) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "first");
    resize(&mut window, width);
    window.click("toggle-review");
    (window, id)
}

fn resize(window: &mut TestWindow, width: f32) {
    window.cx.simulate_resize(size(px(width), px(760.)));
    window.draw();
}

fn width_of(window: &mut TestWindow, selector: &str) -> Pixels {
    window.draw();
    window.expect_bounds(selector).size.width
}

fn panel(window: &mut TestWindow) -> Pixels {
    width_of(window, "review-slot")
}

fn gap(window: &mut TestWindow) -> Pixels {
    window
        .cx
        .update(|_, cx| ui::IslandMetrics::current(cx).column_gap)
}

/// What the conversation and the panel share.
fn room(window: &mut TestWindow) -> Pixels {
    width_of(window, "thread-island") + gap(window) + panel(window)
}

/// Drags the panel's edge until the panel is as wide as `width`, without drawing afterwards.
fn drag_to(window: &mut TestWindow, width: Pixels) {
    window.draw();
    let start = window.expect_bounds(HANDLE).center();
    let right = window.expect_bounds("review-slot").right();
    let end = point(right - width - gap(window) / 2., start.y);
    window
        .cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    for position in [start + point(px(-8.), px(0.)), end] {
        window
            .cx
            .simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
    }
    window
        .cx
        .simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
}

fn double_click(window: &mut TestWindow, position: Point<Pixels>) {
    for click_count in [1, 2] {
        window.cx.simulate_event(MouseDownEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(MouseUpEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
    }
}

fn assert_close(left: Pixels, right: Pixels) {
    assert!((left - right).abs() < px(1.), "{left:?} is not {right:?}");
}

#[gpui::test]
fn the_edge_resizes_the_panel_between_its_limits(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1600., cx);
    let default = panel(&mut window);
    let room = room(&mut window);

    drag_to(&mut window, px(500.));
    assert_close(panel(&mut window), px(500.));
    drag_to(&mut window, px(100.));
    assert_close(panel(&mut window), px(360.));
    drag_to(&mut window, px(1500.));
    assert_close(panel(&mut window), room - gap(&mut window) - px(360.));
    assert_close(width_of(&mut window, "thread-island"), px(360.));

    let edge = window.expect_bounds(HANDLE).center();
    double_click(&mut window, edge);
    assert_close(panel(&mut window), default);
}

#[gpui::test]
fn the_panel_follows_the_pointer_in_the_same_frame(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1600., cx);
    window.draw();
    let start = window.expect_bounds(HANDLE).center();
    let right = window.expect_bounds("review-slot").right();
    window
        .cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    for distance in [8., 60., 120.] {
        let position = start - point(px(distance), px(0.));
        window
            .cx
            .simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
        if distance > 8. {
            let shown = window.expect_bounds("review-slot").size.width;
            assert_close(shown, right - position.x - gap(&mut window) / 2.);
        }
    }
}

#[gpui::test]
fn an_unchosen_width_is_a_share_of_the_room(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1180., cx);
    let with_list = panel(&mut window);
    assert!(
        with_list >= px(1180. * 0.44),
        "not narrower than it was: {with_list:?}"
    );
    window.click("hide-agents-sidebar");
    assert!(panel(&mut window) > with_list);
    window.click("show-agents-sidebar");
    assert_close(panel(&mut window), with_list);

    resize(&mut window, 2400.);
    assert!(panel(&mut window) > px(640.), "nothing caps the width");
}

#[gpui::test]
fn a_chosen_width_holds_for_the_list_and_every_session(cx: &mut TestAppContext) {
    let (mut window, first) = open_panel(1600., cx);
    drag_to(&mut window, px(480.));
    window.click("hide-agents-sidebar");
    assert_close(panel(&mut window), px(480.));
    window.click("show-agents-sidebar");

    window.add("/code/app", "second");
    window.click("toggle-review");
    assert_close(panel(&mut window), px(480.));
    drag_to(&mut window, px(520.));
    window.click(&format!("agent-session-row-{first}"));
    assert_close(panel(&mut window), px(520.));
}

#[gpui::test]
fn a_narrow_window_squeezes_the_width_without_forgetting_it(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1600., cx);
    drag_to(&mut window, px(700.));
    window.cx.executor().advance_clock(WIDTH_SAVE_DELAY);
    let stored = window.stored(WIDTH_KEY);
    assert!(stored.is_some());

    resize(&mut window, 1180.);
    assert_close(width_of(&mut window, "thread-island"), px(360.));
    resize(&mut window, 1600.);
    assert_close(panel(&mut window), px(700.));
    window.cx.executor().advance_clock(WIDTH_SAVE_DELAY);
    assert_eq!(window.stored(WIDTH_KEY), stored);
}

#[gpui::test]
fn the_width_outlives_the_window_until_it_is_reset(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1600., cx);
    let default = panel(&mut window);
    drag_to(&mut window, px(500.));
    assert_eq!(window.stored(WIDTH_KEY), None, "it waits");
    window.cx.executor().advance_clock(WIDTH_SAVE_DELAY);
    assert!(window.stored(WIDTH_KEY).is_some());

    let mut restarted = TestWindow::open(window.app_state.clone(), cx);
    restarted.add("/code/app", "again");
    resize(&mut restarted, 1600.);
    restarted.click("toggle-review");
    assert_close(panel(&mut restarted), px(500.));

    let edge = restarted.expect_bounds(HANDLE).center();
    double_click(&mut restarted, edge);
    assert_close(panel(&mut restarted), default);
    restarted.cx.executor().advance_clock(WIDTH_SAVE_DELAY);
    assert_eq!(restarted.stored(WIDTH_KEY), None);
}

fn composer_text(window: &mut TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        session.view.read(cx).composer.read(cx).text(cx)
    })
}

fn scroll_top(window: &mut TestWindow) -> (usize, Pixels) {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        let timeline = session.view.read(cx).timeline.read(cx);
        let offset = timeline.list.logical_scroll_top();
        (offset.item_ix, offset.offset_in_item)
    })
}

#[gpui::test]
fn the_panel_expands_over_the_conversation_and_back(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", &"a long message\n\n".repeat(80));
    resize(&mut window, 1600.);
    window.click("toggle-review");
    window.cx.simulate_input("half a thought");
    let position = window.expect_bounds("thread-island").center();
    window.cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(300.))),
        ..Default::default()
    });
    window.draw();
    let beside = panel(&mut window);
    let room = room(&mut window);
    let read = scroll_top(&mut window);

    for keys in [false, true] {
        if keys {
            window.press("cmd-alt-shift-r");
        } else {
            window.click("inspector-expand");
        }
        assert_close(panel(&mut window), room);
        assert!(window.bounds("thread-island").is_none());
        assert!(window.bounds(HANDLE).is_none());
        window.cx.simulate_input("lost");

        if keys {
            window.press("cmd-alt-shift-r");
        } else {
            window.click("inspector-restore");
        }
        assert_close(panel(&mut window), beside);
        assert_eq!(composer_text(&mut window), "half a thought");
        assert_eq!(scroll_top(&mut window), read);
    }
    window.cx.simulate_input("!");
    assert_eq!(composer_text(&mut window), "half a thought!");
}

#[gpui::test]
fn a_reopened_panel_is_not_expanded(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(1600., cx);
    let beside = panel(&mut window);
    window.click("inspector-expand");
    window.press("cmd-shift-r");
    window.press("cmd-shift-r");
    assert_close(panel(&mut window), beside);
    assert!(window.bounds("inspector-expand").is_some());
}

#[gpui::test]
fn a_panel_that_covers_the_conversation_has_no_expand_button(cx: &mut TestAppContext) {
    let (mut window, _) = open_panel(720., cx);
    assert!(window.bounds("agents-inspector").is_some());
    assert!(window.bounds("inspector-expand").is_none());
    assert!(window.bounds("inspector-restore").is_none());
    assert!(window.bounds(HANDLE).is_none());
}
