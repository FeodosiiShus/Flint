use gpui::{Context, MouseButton, StatefulInteractiveElement, Window};
use ui::prelude::*;

use crate::TitleBar;

pub(crate) fn drag_area<E: StatefulInteractiveElement>(
    row: E,
    window: &Window,
    cx: &mut Context<TitleBar>,
) -> E {
    let platform_style = PlatformStyle::platform();
    let supported_controls = window.window_controls();
    let resizable = window.is_resizable();
    let row = row
        .on_mouse_down_out(cx.listener(|this, _, _, _| this.should_move = false))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| this.should_move = false),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, _| {
                this.should_move = !window.default_prevented();
            }),
        )
        .on_mouse_move(cx.listener(|this, _, window, _| {
            if this.should_move {
                this.should_move = false;
                window.start_window_move();
            }
        }));
    if platform_style == PlatformStyle::Windows {
        return row;
    }
    row.on_click(move |event, window, _| {
        if event.click_count() != 2 {
            return;
        }
        if platform_style == PlatformStyle::Mac {
            window.titlebar_double_click();
        } else if supported_controls.maximize && resizable {
            window.zoom_window();
        }
    })
}
