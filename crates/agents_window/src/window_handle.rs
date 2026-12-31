//! The handle of the open Agents window, kept globally so any window can find it.

use gpui::{App, Global, WindowHandle};

use crate::AgentsWindow;

pub(crate) struct GlobalAgentsWindow(pub WindowHandle<AgentsWindow>);

impl Global for GlobalAgentsWindow {}

pub(crate) fn agents_window_handle(cx: &App) -> Option<WindowHandle<AgentsWindow>> {
    cx.try_global::<GlobalAgentsWindow>()
        .map(|GlobalAgentsWindow(handle)| *handle)
}
