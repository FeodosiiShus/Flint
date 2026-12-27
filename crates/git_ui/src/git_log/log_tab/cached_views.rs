use gpui::{AnyView, StyleRefinement};
use ui::prelude::*;

use super::super::branches_pane;

pub(super) fn cached_pane(view: AnyView) -> impl IntoElement {
    view.cached(StyleRefinement::default().size_full())
}

pub(super) fn cached_stripe(view: AnyView) -> impl IntoElement {
    view.cached(
        StyleRefinement::default()
            .flex_none()
            .w(branches_pane::CLOSED_PANE_WIDTH)
            .h_full(),
    )
}
