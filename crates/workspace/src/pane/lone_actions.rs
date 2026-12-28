use gpui::{AnyElement, Context, IntoElement, Window};
use ui::prelude::*;

use super::Pane;

impl Pane {
    /// The buttons an item puts into the tab row, in a row of their own while that row is hidden.
    pub(super) fn render_actions_without_tab_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if (self.should_display_tab_bar.clone())(window, cx)
            || self.shows_tab_bar_in_tool_window_header()
        {
            return None;
        }
        let actions = self.active_item()?.tab_bar_actions(window, cx)?;
        Some(
            h_flex()
                .debug_selector(|| "tab_bar_actions_row".into())
                .flex_none()
                .w_full()
                .justify_end()
                .px(px(8.))
                .py(px(4.))
                .child(actions)
                .into_any_element(),
        )
    }
}
