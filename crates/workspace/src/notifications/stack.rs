use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Context, Div, Pixels, Stateful, Window, canvas, div, px};
use ui::{
    BALLOON_METRICS, Button, ButtonSize, ButtonStyle, Color, GLASS_RADIUS_MEDIUM,
    StyledSurface as _, prelude::*, strong_text,
};

use crate::{Workspace, notifications::NotificationId};

const STACK_SHADOW_ROOM: Pixels = px(8.);
const STACK_SHADOW_ROOM_LEFT: Pixels = px(24.);
const CLEAR_ALL_HEIGHT: Pixels = px(28.);

#[derive(Default)]
pub(crate) struct StackState {
    overflowing: Rc<Cell<bool>>,
    last_id: Option<NotificationId>,
    last_count: usize,
    scrolled_for_overflow: bool,
}

fn wrap_item(item: AnyElement) -> Div {
    div().flex_none().child(item)
}

fn clear_all_button(cx: &mut Context<Workspace>) -> Div {
    div()
        .flex_none()
        .debug_selector(|| "clear-all-notifications".into())
        .mt(STACK_SHADOW_ROOM)
        .mr(STACK_SHADOW_ROOM)
        .popup_surface(cx)
        .rounded(GLASS_RADIUS_MEDIUM)
        .child(
            Button::new("clear-all-notifications", "Clear All")
                .size(ButtonSize::Medium)
                .style(ButtonStyle::Ghost)
                .color(Color::Custom(strong_text(cx)))
                .on_click(cx.listener(|workspace: &mut Workspace, _, _, cx| {
                    workspace.clear_all_notifications(cx);
                })),
        )
}

pub(crate) fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Stateful<Div>> {
    let background_tasks = workspace.render_background_tasks(cx);
    let toast = workspace
        .toast_layer
        .read(cx)
        .is_toast_mounted()
        .then(|| workspace.toast_layer.clone());
    if !workspace.notifications.is_any_mounted() && background_tasks.is_none() && toast.is_none() {
        workspace.notification_stack.overflowing.set(false);
        workspace.notification_stack.last_id = None;
        workspace.notification_stack.last_count = 0;
        workspace.notification_stack.scrolled_for_overflow = false;
        return None;
    }

    let workspace_id = cx.entity_id();
    let notification_views = workspace.notifications.render(cx);
    let notification_count = notification_views.len();
    let newest_id = workspace.notifications.last_id();
    let last_count = notification_count + usize::from(toast.is_some());
    let previous_count = workspace.notification_stack.last_count;
    let newest_changed = newest_id != workspace.notification_stack.last_id;
    let new_content = newest_changed || last_count != previous_count;
    let scroll_to_newest =
        last_count > previous_count || (newest_changed && last_count >= previous_count);
    if new_content {
        workspace.notification_stack.last_id = newest_id;
        workspace.notification_stack.last_count = last_count;
    }

    let title_height = ui::chrome_height(ui::ChromeRegion::TitleBar, cx).unwrap_or(px(40.));
    let viewport = window.viewport_size();
    let available =
        (viewport.height - title_height - BALLOON_METRICS.window_inset * 2.).max(px(0.));
    let shadow_padding = STACK_SHADOW_ROOM * 2.;
    let max_stack_height = available + shadow_padding;
    let overflowing = workspace.notification_stack.overflowing.get();
    let scroll_handle = workspace.notification_scroll_handle.clone();

    if scroll_to_newest {
        scroll_handle.scroll_to_bottom();
    }
    if !overflowing {
        workspace.notification_stack.scrolled_for_overflow = false;
    }
    if overflowing && !workspace.notification_stack.scrolled_for_overflow {
        scroll_handle.scroll_to_bottom();
        workspace.notification_stack.scrolled_for_overflow = true;
    }

    let notification_items = notification_views
        .into_iter()
        .enumerate()
        .map(|(index, view)| {
            let mut item = wrap_item(view);
            if index == 0 {
                item = item.debug_selector(|| "notification_stack_oldest".into());
            }
            if index + 1 == notification_count {
                item = item.debug_selector(|| "notification_stack_newest".into());
            }
            item
        })
        .collect::<Vec<_>>();
    let background_items = background_tasks
        .into_iter()
        .map(|task| div().flex_none().child(task))
        .collect::<Vec<_>>();
    let toast_items = toast
        .into_iter()
        .map(|toast| div().flex_none().child(toast))
        .collect::<Vec<_>>();

    let items = v_flex()
        .id("notification_stack_items")
        .debug_selector(|| "notification_stack_items".into())
        .w_full()
        .flex_none()
        .gap(BALLOON_METRICS.stack_gap)
        .items_end()
        .children(background_items)
        .children(notification_items)
        .children(toast_items);

    let overflow_state = workspace.notification_stack.overflowing.clone();
    let measure = canvas(
        move |bounds, _window, cx| {
            let overflowing_now = bounds.size.height > max_stack_height;
            if overflow_state.get() != overflowing_now {
                overflow_state.set(overflowing_now);
                cx.defer(move |cx| cx.notify(workspace_id));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let content = div()
        .relative()
        .w_full()
        .flex_none()
        .py(STACK_SHADOW_ROOM)
        .pl(STACK_SHADOW_ROOM_LEFT)
        .pr(STACK_SHADOW_ROOM)
        .child(measure)
        .child(items);

    let scroll_max_height =
        (max_stack_height - STACK_SHADOW_ROOM - CLEAR_ALL_HEIGHT - BALLOON_METRICS.stack_gap)
            .max(px(0.));
    let scroll = div()
        .id("notification_scroll")
        .debug_selector(|| "notification_stack_area".into())
        .w_full()
        .flex_none()
        .when(overflowing, |this| {
            this.max_h(scroll_max_height)
                .overflow_y_scroll()
                .track_scroll(&scroll_handle)
        })
        .child(content);

    let clear_all = overflowing.then(|| clear_all_button(cx));

    Some(
        div()
            .id("notification_stack")
            .debug_selector(|| "notification_stack".into())
            .absolute()
            .right(BALLOON_METRICS.window_inset - STACK_SHADOW_ROOM)
            .bottom(BALLOON_METRICS.window_inset - STACK_SHADOW_ROOM)
            .w(BALLOON_METRICS.width + STACK_SHADOW_ROOM_LEFT + STACK_SHADOW_ROOM)
            .max_h(max_stack_height)
            .flex()
            .flex_col()
            .items_end()
            .gap(BALLOON_METRICS.stack_gap)
            .children(clear_all)
            .child(scroll),
    )
}

#[cfg(test)]
mod tests;
