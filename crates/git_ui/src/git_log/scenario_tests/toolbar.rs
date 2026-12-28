use gpui::{ScrollDelta, ScrollWheelEvent, point, px, size};

use super::*;

impl Scenario {
    pub(in crate::git_log) fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx.update(|window, _| window.refresh());
        }
        self.cx.run_until_parked();
    }
}

#[gpui::test]
async fn every_filter_of_a_narrow_log_is_reached_by_scrolling(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_authored(cx).await;
    scenario.cx.simulate_resize(size(px(900.), px(600.)));
    scenario.cx.run_until_parked();

    let row = |scenario: &mut super::Scenario| {
        scenario
            .cx
            .debug_bounds("git-log-filter-chips")
            .expect("the row of filters is painted")
    };
    let last = |scenario: &mut super::Scenario| {
        scenario
            .cx
            .debug_bounds("git-log-filter-paths")
            .expect("the last filter is painted")
    };
    let filters = row(&mut scenario);
    assert!(
        last(&mut scenario).right() > filters.right(),
        "the window is narrow enough to cut the filters"
    );

    scenario.cx.simulate_event(ScrollWheelEvent {
        position: filters.center(),
        delta: ScrollDelta::Pixels(point(px(-3000.), px(0.))),
        ..Default::default()
    });
    scenario.cx.run_until_parked();

    let filters = row(&mut scenario);
    let paths = last(&mut scenario);
    assert!(
        paths.right() <= filters.right() + px(0.5),
        "the last filter is inside the row: {paths:?} in {filters:?}"
    );
}

#[gpui::test]
async fn the_last_button_of_a_narrow_log_is_reached_with_a_vertical_wheel(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_authored(cx).await;
    scenario.cx.simulate_resize(size(px(560.), px(600.)));
    scenario.settle();
    let row = scenario
        .cx
        .debug_bounds("git-log-filter-chips")
        .expect("the row of filters is painted");
    let root = scenario
        .cx
        .debug_bounds("git-log-tab")
        .expect("the log tab is rendered");
    let visible = point(row.left() + px(8.), row.center().y);
    assert!(root.contains(&visible));

    scenario.cx.simulate_event(ScrollWheelEvent {
        position: visible,
        delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
        ..Default::default()
    });
    scenario.settle();

    let row = scenario
        .cx
        .debug_bounds("git-log-filter-chips")
        .expect("the row of filters is painted");
    let buttons = scenario
        .cx
        .debug_bounds("git-log-filter-buttons")
        .expect("the buttons are painted");
    assert!(
        buttons.right() <= row.right() + px(0.5) && row.right() <= root.right(),
        "the last button is visible: {buttons:?} in {row:?} in {root:?}"
    );
    // Go to Hash or Ref sits just before Refresh, the last button.
    scenario.cx.simulate_click(
        point(buttons.right() - px(34.), buttons.center().y),
        gpui::Modifiers::none(),
    );
    scenario.settle();
    let workspace = scenario.workspace.clone();
    assert!(
        workspace.update_in(&mut scenario.cx, |workspace, window, cx| {
            workspace.has_active_modal(window, cx)
        })
    );
}

#[gpui::test]
async fn plain_text_search_takes_pattern_characters_literally(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.search_text("a+b").await;

    scenario.expect_log(&[&history.by_ann]).await;
}
