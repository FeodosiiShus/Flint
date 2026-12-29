use std::{cell::OnceCell, rc::Rc};

use gpui::{AnyElement, App, Entity, IntoElement, RenderOnce, ScrollHandle, SharedString, Window};
use ui::{ScrollAxes, Scrollbars, WithScrollbar as _, prelude::*};

use super::super::scroll_wheel;
use super::{OUTPUT_PANEL_PADDING_Y, OUTPUT_VISIBLE_LINES};
use crate::text_style::AgentText;

struct OutputScrollState {
    handle: ScrollHandle,
    version: usize,
}

fn scroll_state(id: &str, window: &mut Window, cx: &mut App) -> Entity<OutputScrollState> {
    window.use_keyed_state(
        SharedString::from(format!("output-scroll-state-{id}")),
        cx,
        |_, _| OutputScrollState {
            handle: ScrollHandle::new(),
            version: 0,
        },
    )
}

#[derive(IntoElement)]
pub(super) struct OutputScrollArea {
    pub(super) id: SharedString,
    pub(super) version: usize,
    pub(super) running: bool,
    pub(super) content: AnyElement,
    pub(super) handle_slot: Option<Rc<OnceCell<ScrollHandle>>>,
}

impl RenderOnce for OutputScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            version,
            running,
            content,
            handle_slot,
        } = self;
        let state = scroll_state(id.as_ref(), window, cx);
        state.update(cx, |state, _| {
            if state.version != version {
                let at_end = state.handle.offset().y <= -state.handle.max_offset().y + px(1.);
                state.version = version;
                if running && at_end {
                    state.handle.scroll_to_bottom();
                }
            }
        });
        let handle = state.read(cx).handle.clone();
        if let Some(slot) = handle_slot {
            slot.get_or_init(|| handle.clone());
        }
        let max_height = AgentText::Code.row_height(cx) * OUTPUT_VISIBLE_LINES as f32
            + OUTPUT_PANEL_PADDING_Y * 2.;
        let selector = format!("output-scroll-{id}");
        div()
            .debug_selector(move || selector)
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id(SharedString::from(format!("output-scroll-area-{id}")))
                    .w_full()
                    .min_w_0()
                    .max_h(max_height)
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .on_scroll_wheel(scroll_wheel::stop_at_end(handle.clone()))
                    .child(content),
            )
            .custom_scrollbars(
                Scrollbars::new(ScrollAxes::Vertical)
                    .id(SharedString::from(format!("output-scrollbars-{id}")))
                    .tracked_scroll_handle(&handle),
                window,
                cx,
            )
    }
}
