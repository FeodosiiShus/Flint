use std::time::Duration;

use gpui::{Entity, VisualTestContext};

use crate::thread_view::ThreadView;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Renders {
    pub(super) timeline: usize,
    pub(super) composer: usize,
    pub(super) inspector: usize,
}

pub(super) fn renders(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Renders {
    view.read_with(cx, |view, cx| Renders {
        timeline: view.timeline.read(cx).renders,
        composer: view.composer_area.read(cx).renders,
        inspector: view
            .inspector
            .as_ref()
            .map_or(0, |inspector| inspector.read(cx).renders),
    })
}

pub(super) fn settle(cx: &mut VisualTestContext) {
    steps_of_time(cx, Duration::from_secs(1), 2);
    for _ in 0..3 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }
}

pub(super) fn steps_of_time(cx: &mut VisualTestContext, step: Duration, count: usize) {
    for _ in 0..count {
        cx.executor().advance_clock(step);
        cx.run_until_parked();
    }
}
