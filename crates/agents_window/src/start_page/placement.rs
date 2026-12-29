use std::{cell::Cell, rc::Rc};

use git_ui_core::worktree_dialog::NewWorktreeForm;
use gpui::{App, Div, Entity, Pixels, Window};
use ui::Button;

use super::*;
use crate::BaseFetch;

const BASE_CHILDREN: usize = 4;

#[derive(Clone, Copy, Default)]
pub(crate) struct StartPageAnchor {
    base_height: Option<Pixels>,
    top: Option<Pixels>,
}

pub(super) fn visible_start_error(
    error: Option<SharedString>,
    worktree_form: Option<&Entity<NewWorktreeForm>>,
    cx: &App,
) -> Option<SharedString> {
    error.filter(|error| {
        worktree_form.is_none_or(|form| {
            let form = form.read(cx);
            let error: &str = error.as_ref();
            form.shown_branch_problem(cx).as_deref() != Some(error)
                && form.shown_location_problem(cx).as_deref() != Some(error)
        })
    })
}

pub(super) fn start_page_body(anchor: Rc<Cell<StartPageAnchor>>, column: Div) -> Div {
    let base_anchor = anchor.clone();
    let column = column.on_children_prepainted(move |bounds, _, _| {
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
        let mut state = base_anchor.get();
        if state.base_height != Some(height) {
            state.base_height = Some(height);
            base_anchor.set(state);
        }
    });
    let top = anchor.get().top;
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
    let scroll = if anchored {
        scroll
    } else {
        scroll.justify_center()
    };
    let scroll_anchor = anchor;
    v_flex()
        .size_full()
        .on_children_prepainted(move |bounds, window, cx| {
            let Some(scroll_bounds) = bounds.first() else {
                return;
            };
            let mut state = scroll_anchor.get();
            let top = state.base_height.map(|height| {
                ((scroll_bounds.size.height - height - START_PAGE_BOTTOM_SPACE) * 0.5).max(px(0.))
            });
            if state.top != top {
                state.top = top;
                scroll_anchor.set(state);
                window.defer(cx, |window, _| window.refresh());
            }
        })
        .child(scroll)
}

pub(super) fn start_page_error(
    error: SharedString,
    local_base: Option<String>,
    window: &Window,
    cx: &mut Context<AgentsWindow>,
) -> Div {
    let color = Color::Custom(ui::danger_color(cx));
    let action = local_base.map(|branch| {
        div()
            .flex_none()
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
