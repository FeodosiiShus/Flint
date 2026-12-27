use gpui::{Modifiers, MouseButton, MouseUpEvent, TestAppContext, point, px};

use super::super::scenario_tests::open_branched;

#[gpui::test]
async fn dragging_a_splitter_moves_it_and_double_clicking_centres_it(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_branched(cx).await;
    let _centre = scenario.center_of("git-log-tab").await;
    let root = scenario
        .cx
        .debug_bounds("git-log-tab")
        .expect("the log tab is rendered");
    let zone = scenario.center_of("git-log-branches-splitter-zone").await;
    let initial_offset = zone.x - root.left();
    assert!(
        (initial_offset - px(248.)).abs() < px(2.),
        "the branches pane starts 248 px wide, its splitter is at {initial_offset:?}"
    );

    let drag_distance = px(80.);
    let target = point(zone.x + drag_distance, zone.y);
    scenario
        .cx
        .simulate_mouse_down(zone, MouseButton::Left, Modifiers::none());
    scenario
        .cx
        .simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    scenario
        .cx
        .simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    scenario.cx.run_until_parked();
    let dragged = scenario.center_of("git-log-branches-splitter-zone").await;
    let dragged_offset = dragged.x - root.left();
    assert!(
        (dragged_offset - (initial_offset + drag_distance)).abs() < px(3.),
        "dragging 80 px moves the splitter to {dragged_offset:?}"
    );

    scenario
        .cx
        .simulate_mouse_move(dragged, None, Modifiers::none());
    scenario
        .cx
        .simulate_mouse_down(dragged, MouseButton::Left, Modifiers::none());
    scenario.cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: dragged,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    scenario.cx.run_until_parked();
    let centred = scenario.center_of("git-log-branches-splitter-zone").await;
    let expected = root.left() + root.size.width * 0.5;
    assert!(
        (centred.x - expected).abs() < px(2.),
        "double clicking centres the splitter at {expected:?}, it is at {:?}",
        centred.x
    );
}
