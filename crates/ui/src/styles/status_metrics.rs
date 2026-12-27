use std::time::Duration;

use gpui::{App, Hsla, Pixels, px, rgb};
use theme::ActiveTheme as _;

use crate::{Color, IconSize};

pub const SPINNER_SIZE: IconSize = IconSize::Small;
pub const SPINNER_TURN_SECONDS: u64 = 1;
pub const SPINNER_TRACK_OPACITY: f32 = 0.28;

pub const PROGRESS_BAR_HEIGHT: Pixels = px(4.);
/// The part of the bar that moves while no end is in sight.
pub const INDETERMINATE_SEGMENT: f32 = 0.3;
pub const INDETERMINATE_CYCLE: Duration = Duration::from_millis(1200);
/// How strong the blue of the whole bar is where nothing may move.
pub const STILL_BAR_OPACITY: f32 = 0.4;

pub const PROGRESS_RING_STROKE: Pixels = px(2.);

/// The fill, the outline and the icon of a warning. In a dark theme they are those of the question
/// on the mock-up `crates/agents_window/design/steps.webp`: nearly black, with colour only in the
/// thin outline and the icon.
pub(crate) fn warning_colors(cx: &App) -> (Hsla, Hsla, Color) {
    if cx.theme().appearance().is_light() {
        let status = cx.theme().status();
        (
            status.warning_background.opacity(0.5),
            status.warning_border.opacity(0.4),
            Color::Warning,
        )
    } else {
        (
            rgb(0x231f1b).into(),
            rgb(0x625437).into(),
            Color::Custom(rgb(0xd99a3d).into()),
        )
    }
}
