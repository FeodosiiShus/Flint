use gpui::{Pixels, px};
use ui::{GLASS_RADIUS_XLARGE, prelude::*};

pub(crate) const COLUMN_WIDTH: Pixels = px(768.);
pub(crate) const COLUMN_INSET: Pixels = px(16.);
pub(crate) const COLUMN_MARGIN: Pixels = px(8.);
pub(crate) const FIRST_BLOCK_GAP: Pixels = px(28.);
pub(crate) const BLOCK_GAP: Pixels = px(16.);
pub(crate) const BUBBLE_RADIUS: Pixels = px(14.);
pub(crate) const BUBBLE_MAX_FRACTION: f32 = 0.8;
pub(crate) const CARD_RADIUS: Pixels = GLASS_RADIUS_XLARGE;
pub(crate) const THUMBNAIL_HEIGHT: Pixels = px(80.);
pub(crate) const THUMBNAIL_MAX_WIDTH: Pixels = px(144.);
pub(crate) const ROUND_BUTTON_SIDE: Pixels = px(28.);

pub(crate) fn column() -> Div {
    div().mx_auto().w_full().min_w_0().max_w(COLUMN_WIDTH)
}
