//! The timeline viewport stays clipped below the session header, also with the panel open.

use super::*;

#[gpui::test]
async fn timeline_viewport_is_clipped_below_the_session_header(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1180.), px(760.)));
    cx.run_until_parked();
    let entries = (0..120)
        .map(|index| ThreadEntry::Notice {
            text: format!("step {index}").into(),
            kind: crate::thread::NoticeKind::Info,
        })
        .collect::<Vec<_>>();
    push_entries(&view, cx, entries);
    draw(cx);

    let viewport = cx.update(|window, _| window.viewport_size());
    let timeline = assert_bounds(cx, "thread-timeline");
    assert_eq!(timeline.top(), assert_bounds(cx, "thread-island").top());
    assert!(timeline.bottom() <= viewport.height);

    let before = scroll_top(&view, cx);
    scroll_wheel(
        cx,
        gpui::point(timeline.center().x, timeline.top() + px(80.)),
        0.,
        240.,
    );
    draw(cx);
    let after = scroll_top(&view, cx);
    assert!(after != before, "timeline still scrolls");
    let timeline_after = assert_bounds(cx, "thread-timeline");
    assert_eq!(timeline_after.top(), timeline.top());
    assert_eq!(timeline_after.bottom(), timeline.bottom());

    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    draw(cx);
    let inspector = assert_bounds(cx, "agents-inspector");
    let conversation = assert_bounds(cx, "thread-island");
    let gap = cx.update(|_, cx| ui::IslandMetrics::current(cx).gap);
    assert_eq!(inspector.top(), conversation.top());
    assert_eq!(inspector.bottom(), conversation.bottom());
    assert!((inspector.left() - conversation.right() - gap).abs() < px(1.));
    assert!(inspector.contains(&assert_bounds(cx, "inspector-changes-tab").center()));
}
