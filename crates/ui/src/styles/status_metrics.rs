use std::time::Duration;

use gpui::{Pixels, px};

use crate::IconSize;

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

pub const BANNER_FILL_OPACITY: f32 = 0.1;
pub const BANNER_PADDING_X: Pixels = px(12.);
pub const BANNER_PADDING_Y: Pixels = px(8.);
pub const BANNER_ACTION_GAP: Pixels = px(12.);

pub const CHIP_HEIGHT: Pixels = px(18.);

pub const INDICATOR_DOT_SIZE: Pixels = px(6.);
