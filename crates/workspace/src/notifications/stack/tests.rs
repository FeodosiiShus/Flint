use fs::FakeFs;
use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use project::Project;

use super::*;
use crate::notifications::NotificationId;
use crate::notifications::simple_message_notification::MessageNotification;

async fn workspace_window(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, ["root".as_ref()], cx).await;
    cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx))
}

fn show_notifications(workspace: &Entity<Workspace>, count: usize, cx: &mut VisualTestContext) {
    workspace.update(cx, |workspace, cx| {
        for index in 0..count {
            workspace.show_notification(
                NotificationId::named(format!("stack-{index}").into()),
                cx,
                |cx| {
                    cx.new(|cx| {
                        MessageNotification::new("A notification that takes room in the stack", cx)
                    })
                },
            );
        }
    });
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.run_until_parked();
}

#[gpui::test]
async fn two_balloons_stand_at_the_corner_without_clear_all(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    show_notifications(&workspace, 2, cx);
    settle(cx);

    assert!(
        cx.debug_bounds("clear-all-notifications").is_none(),
        "Clear All is shown while the stack fits"
    );
    let viewport = cx.update(|window, _| window.viewport_size());
    let items = cx
        .debug_bounds("notification_stack_items")
        .expect("the notification stack is drawn");
    let oldest = cx
        .debug_bounds("notification_stack_oldest")
        .expect("the oldest balloon is drawn");
    let newest = cx
        .debug_bounds("notification_stack_newest")
        .expect("the newest balloon is drawn");
    assert_eq!(
        items.right(),
        viewport.width - BALLOON_METRICS.window_inset,
        "the stack keeps its right inset"
    );
    assert_eq!(
        items.bottom(),
        viewport.height - BALLOON_METRICS.window_inset,
        "the stack keeps its bottom inset"
    );
    assert_eq!(oldest.right(), newest.right());
    assert_eq!(
        newest.top() - oldest.bottom(),
        BALLOON_METRICS.stack_gap,
        "two balloons stand one stack gap apart"
    );
}

#[gpui::test]
async fn many_balloons_stay_below_the_title_row_and_scroll_to_the_newest(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    cx.simulate_resize(size(px(420.), px(300.)));
    show_notifications(&workspace, 20, cx);
    settle(cx);

    let title_height =
        cx.update(|_, cx| ui::chrome_height(ui::ChromeRegion::TitleBar, cx).unwrap_or(px(40.)));
    let stack = cx
        .debug_bounds("notification_stack")
        .expect("the stack is drawn");
    assert!(
        stack.top() >= title_height - px(1.),
        "the stack starts at {stack:?}, above the title row ending at {title_height:?}"
    );
    let clear_all = cx
        .debug_bounds("clear-all-notifications")
        .expect("Clear All is shown while the stack overflows");

    let (offset, max_offset) = workspace.read_with(cx, |workspace, _| {
        let handle = &workspace.notification_scroll_handle;
        (handle.offset(), handle.max_offset())
    });
    assert!(
        max_offset.y > px(0.),
        "the stack scrolls: max {max_offset:?}"
    );
    assert_eq!(
        offset.y, -max_offset.y,
        "the newest balloon is in sight at the bottom"
    );

    let area = cx
        .debug_bounds("notification_stack_area")
        .expect("the scroll area is drawn");
    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(5000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    settle(cx);
    let offset = workspace.read_with(cx, |workspace, _| {
        workspace.notification_scroll_handle.offset().y
    });
    assert!(
        offset >= -px(0.5),
        "the wheel reaches the oldest balloon at the top: offset {offset:?}"
    );

    cx.simulate_click(clear_all.center(), Modifiers::none());
    settle(cx);
    workspace.read_with(cx, |workspace, _| {
        assert!(
            workspace.notification_ids().is_empty(),
            "Clear All dismisses every notification"
        );
    });
}

#[gpui::test]
async fn closing_an_older_balloon_keeps_the_scroll_position(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    cx.simulate_resize(size(px(420.), px(300.)));
    show_notifications(&workspace, 20, cx);
    settle(cx);
    let max_offset = workspace.read_with(cx, |workspace, _| {
        workspace.notification_scroll_handle.max_offset().y
    });
    assert!(
        max_offset > px(0.),
        "the stack overflows before a balloon is closed: max {max_offset:?}"
    );

    let area = cx
        .debug_bounds("notification_stack_area")
        .expect("the scroll area is drawn");
    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(5000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    settle(cx);
    let scrolled_to_top = workspace.read_with(cx, |workspace, _| {
        workspace.notification_scroll_handle.offset().y
    });
    assert!(
        scrolled_to_top >= -px(0.5),
        "the wheel reaches the top before a balloon is closed: offset {scrolled_to_top:?}"
    );

    let oldest = cx
        .debug_bounds("notification_stack_oldest")
        .expect("the oldest balloon is drawn");
    let close = cx
        .debug_bounds_with_prefix("CLOSE_BUTTON-balloon-close")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .find(|bounds| oldest.contains(&bounds.center()))
        .expect("the oldest balloon has a close button");
    cx.simulate_click(close.center(), Modifiers::none());
    settle(cx);

    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.notification_ids().len(), 19);
        let offset = workspace.notification_scroll_handle.offset().y;
        assert!(
            offset >= -px(0.5),
            "closing an older balloon leaves the stack at the top: offset {offset:?}"
        );
    });
}
