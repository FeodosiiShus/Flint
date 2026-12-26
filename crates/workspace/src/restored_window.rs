use gpui::{App, Window};

use crate::AgentsWindowHandle;

/// Shows a window of the last session, unless the user has opened the Agents window while its
/// project was loading. That one stays in front, and this window waits behind it.
pub(crate) fn show_restored_window(window: &mut Window, cx: &App) {
    let front_window = cx
        .window_stack()
        .and_then(|window_stack| window_stack.first().copied())
        .or_else(|| cx.active_window());
    let agents_window = cx
        .try_global::<AgentsWindowHandle>()
        .map(|AgentsWindowHandle(agents_window)| *agents_window)
        .filter(|agents_window| front_window == Some(*agents_window));
    match agents_window {
        // Where windows can't take places, waiting behind would never show this one.
        Some(agents_window) if window.can_take_places() => window.wait_behind(agents_window),
        _ => window.activate_window(),
    }
}
