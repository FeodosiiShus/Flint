use gpui::{AnyElement, App, Pixels};
use ui::prelude::*;

const HUNK_PLATE_HEIGHT: Pixels = px(26.);
const HUNK_PLATE_INSET: Pixels = px(2.);
const HUNK_PLATE_GAP: Pixels = px(2.);
const HUNK_PLATE_EDGE_MARGIN: Pixels = px(2.);

pub(crate) fn hunk_controls(
    line_height: Pixels,
    cx: &App,
    children: Vec<AnyElement>,
) -> AnyElement {
    h_flex()
        .h(line_height)
        .mr(HUNK_PLATE_EDGE_MARGIN)
        .items_start()
        .justify_end()
        .block_mouse_except_scroll()
        .child(
            h_flex()
                .h(HUNK_PLATE_HEIGHT)
                .p(HUNK_PLATE_INSET)
                .gap(HUNK_PLATE_GAP)
                .tooltip_surface(cx)
                .children(children),
        )
        .into_any_element()
}
