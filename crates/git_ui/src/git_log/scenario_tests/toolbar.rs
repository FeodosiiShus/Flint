use gpui::{ScrollDelta, ScrollWheelEvent, point, px, size};

use super::*;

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
        delta: ScrollDelta::Pixels(point(px(-1000.), px(0.))),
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
async fn plain_text_search_takes_pattern_characters_literally(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.search_text("a+b").await;

    scenario.expect_log(&[&history.by_ann]).await;
}
