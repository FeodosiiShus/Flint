use gpui::{
    AnyElement, App, Div, Entity, EntityId, IntoElement, Pixels, WeakEntity, canvas, div,
    prelude::*,
};
use ui::prelude::*;
use ui_input::InputField;

use super::BufferSearchBar;
use crate::search_bar::{NARROW_LAYOUT_MAX_WIDTH, alignment_element, input_error_line};

pub(super) fn layout_probe(
    rendered_narrow_layout: bool,
    search_bar: WeakEntity<BufferSearchBar>,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let bounds_narrow = bounds.size.width < NARROW_LAYOUT_MAX_WIDTH;
            if bounds.size.width > px(0.) && bounds_narrow != rendered_narrow_layout {
                window.on_next_frame(move |_, cx| {
                    search_bar.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

pub(super) fn query_field_size(narrow_layout: bool, field: Div) -> Div {
    if narrow_layout {
        field.flex_1().min_w_0()
    } else {
        field.w(px(420.)).flex_shrink_1().min_w_0()
    }
}

pub(super) fn split_buttons(
    narrow_layout: bool,
    replace_button: Option<AnyElement>,
    action_buttons: Vec<AnyElement>,
) -> (Option<AnyElement>, Vec<AnyElement>) {
    if narrow_layout {
        (replace_button, action_buttons)
    } else {
        let mut buttons = Vec::with_capacity(action_buttons.len() + 1);
        if let Some(button) = replace_button {
            buttons.push(button);
        }
        buttons.extend(action_buttons);
        (None, buttons)
    }
}

pub(super) fn replace_field(narrow_layout: bool, input: Entity<InputField>) -> Div {
    if narrow_layout {
        div().flex_1().min_w_0().child(input)
    } else {
        div().w(px(420.)).flex_shrink_1().min_w_0().child(input)
    }
}

pub(super) fn query_error_line(
    error: Option<&String>,
    inset_x: Pixels,
    entity_id: EntityId,
    cx: &App,
) -> Option<AnyElement> {
    error.map(|error| {
        input_error_line(
            ("buffer-search-error", entity_id),
            error,
            inset_x,
            "buffer-search-error",
            cx,
        )
    })
}

pub(super) fn search_rows(
    narrow_layout: bool,
    find_in_results: bool,
    has_matches_content: bool,
    collapse_expand_button: Option<AnyElement>,
    query_field: Div,
    matches_column: Div,
    row_replace_button: Option<AnyElement>,
    close_button: impl IntoElement,
) -> (AnyElement, Option<AnyElement>) {
    let has_collapse_button = collapse_expand_button.is_some();
    let has_leading_space = has_collapse_button || find_in_results;
    let close_button = close_button.into_any_element();
    if narrow_layout {
        let search_line = h_flex()
            .w_full()
            .gap(px(8.))
            .when(find_in_results, |this| this.child(alignment_element()))
            .when_some(collapse_expand_button, |this, button| this.child(button))
            .child(query_field)
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(2.))
                    .children(row_replace_button)
                    .child(close_button),
            )
            .into_any_element();
        let matches_row = (has_collapse_button || has_matches_content).then(|| {
            h_flex()
                .w_full()
                .gap(px(8.))
                .when(has_leading_space, |this| this.child(alignment_element()))
                .child(matches_column)
                .into_any_element()
        });
        (search_line, matches_row)
    } else {
        let search_line = h_flex()
            .w_full()
            .gap(px(8.))
            .when(find_in_results, |this| this.child(alignment_element()))
            .when_some(collapse_expand_button, |this, button| this.child(button))
            .child(query_field)
            .child(matches_column)
            .child(div().flex_1().min_w_0())
            .child(close_button)
            .into_any_element();
        (search_line, None)
    }
}
