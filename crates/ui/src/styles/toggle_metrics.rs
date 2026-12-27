use gpui::{Pixels, px};

/// The box of a checkbox and the circle of a radio.
pub const TOGGLE_MARK_SIDE: Pixels = px(16.);
/// The room of a mark in a row, 2 px wider than the mark on each side.
pub const TOGGLE_MARK_SLOT: Pixels = px(20.);
/// From the slot of a mark to its label, so that the label starts 8 px after the mark.
pub const TOGGLE_LABEL_GAP: Pixels = px(6.);
pub const CHECKBOX_ICON_SIDE: Pixels = px(14.);
pub const CHECKBOX_PLACEHOLDER_DOT_SIDE: Pixels = px(4.);
pub const RADIO_DOT_SIDE: Pixels = px(6.);

pub const SWITCH_WIDTH: Pixels = px(26.);
pub const SWITCH_HEIGHT: Pixels = px(16.);
/// The room of a switch in a row, 3 px wider than the switch on each side.
pub const SWITCH_SLOT_WIDTH: Pixels = px(32.);
pub const SWITCH_SLOT_HEIGHT: Pixels = px(22.);
pub const SWITCH_ON_KNOB_SIDE: Pixels = px(10.);
pub const SWITCH_OFF_KNOB_SIDE: Pixels = px(8.);
/// From the edge of a switch to its knob, at both ends.
pub const SWITCH_ON_KNOB_INSET: Pixels = px(3.);
pub const SWITCH_OFF_KNOB_INSET: Pixels = px(4.);
