//! The colors of the selection behind a row.

use super::*;

pub(super) fn selection_pill_colors(
    item_colors: &ItemColors,
    is_marked: bool,
    is_drag_target: bool,
    focused_border: Option<Hsla>,
) -> SelectionPillColors {
    if is_drag_target {
        return SelectionPillColors {
            background: item_colors.drag_over,
            hover_background: item_colors.drag_over,
            border: gpui::transparent_black(),
        };
    }

    let border = focused_border.unwrap_or(gpui::transparent_black());
    if !is_marked {
        return SelectionPillColors {
            background: gpui::transparent_black(),
            hover_background: item_colors.hover,
            border,
        };
    }

    SelectionPillColors {
        background: item_colors.marked,
        hover_background: item_colors.marked,
        border,
    }
}
