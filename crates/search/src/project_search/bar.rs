use collections::HashMap;
use gpui::{AnyElement, App, Div};
use ui::{danger_color, prelude::*};

use super::InputPanel;
use crate::search_bar::input_error_line;

pub(super) fn path_error_outline(cx: &App) -> Div {
    div()
        .absolute()
        .top(px(-1.))
        .right(px(-1.))
        .bottom(px(-1.))
        .left(px(-1.))
        .rounded(ui::GLASS_RADIUS_MEDIUM)
        .border_1()
        .border_color(danger_color(cx).opacity(0.8))
}

pub(super) fn path_error_line(
    errors: &HashMap<InputPanel, String>,
    cx: &App,
) -> Option<AnyElement> {
    errors
        .get(&InputPanel::Include)
        .or_else(|| errors.get(&InputPanel::Exclude))
        .map(|error| {
            input_error_line(
                "project-search-filter-error",
                error,
                px(38.),
                "project-search-filter-error",
                cx,
            )
        })
}

pub(super) fn query_error_line(
    errors: &HashMap<InputPanel, String>,
    cx: &App,
) -> Option<AnyElement> {
    errors.get(&InputPanel::Query).map(|error| {
        input_error_line(
            "project-search-query-error",
            error,
            px(38.),
            "project-search-query-error",
            cx,
        )
    })
}
