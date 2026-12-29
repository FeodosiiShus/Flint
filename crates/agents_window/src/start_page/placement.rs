use std::{cell::Cell, rc::Rc};

use gpui::{Div, Pixels, Stateful, Window};
use ui::Button;

use super::*;
use crate::BaseFetch;

const BASE_CHILDREN: usize = 4;

pub(super) fn start_page_body(
    window: &Window,
    base_height: Rc<Cell<Option<Pixels>>>,
    column: Div,
) -> Stateful<Div> {
    let measured = base_height.clone();
    let column = column.on_children_prepainted(move |bounds, window, cx| {
        let Some(top) = bounds.first().map(|bounds| bounds.top()) else {
            return;
        };
        let Some(bottom) = bounds
            .iter()
            .take(BASE_CHILDREN)
            .map(|bounds| bounds.bottom())
            .max()
        else {
            return;
        };
        let height = bottom - top;
        if measured.get() != Some(height) {
            measured.set(Some(height));
            window.defer(cx, |window, _| window.refresh());
        }
    });
    let top = base_height.get().map(|height| {
        ((window.viewport_size().height - height - START_PAGE_BOTTOM_SPACE) * 0.5).max(px(0.))
    });
    let anchored = top.is_some();
    let column = match top {
        Some(top) => column.pt(top),
        None => column,
    };
    let scroll = v_flex()
        .id("agent-composer")
        .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
        .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
        .size_full()
        .overflow_y_scroll()
        .items_center()
        .px(design::COLUMN_MARGIN)
        .child(column);
    if anchored {
        scroll
    } else {
        scroll.justify_center()
    }
}

pub(super) fn start_page_error(
    error: SharedString,
    local_base: Option<String>,
    window: &Window,
    cx: &mut Context<AgentsWindow>,
) -> Div {
    let color = Color::Custom(ui::danger_color(cx));
    let action = local_base.map(|branch| {
        v_flex()
            .flex_none()
            .h(window.line_height())
            .justify_center()
            .debug_selector(|| "use-local-base".into())
            .child(
                Button::new("use-local-base", format!("Use local {branch}"))
                    .style(ButtonStyle::Secondary)
                    .color(Color::Custom(ui::strong_text(cx)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.start_session_with(BaseFetch::UseLocal, window, cx)
                    })),
            )
    });
    h_flex()
        .debug_selector(|| "start-session-error".into())
        .w_full()
        .items_start()
        .pt(MESSAGE_TOP_GAP)
        .px(design::COLUMN_INSET)
        .gap(MESSAGE_ICON_GAP)
        .child(
            h_flex()
                .flex_none()
                .h(window.line_height())
                .items_center()
                .child(
                    Icon::new(IconName::XCircle)
                        .size(IconSize::Medium)
                        .color(color),
                ),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(Label::new(error).size(LabelSize::Small).color(color)),
        )
        .children(action)
}
