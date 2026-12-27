use ui::SidebarButton;

use super::*;

impl AgentsSidebar {
    pub(super) fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_history = self.history.is_some();
        h_flex().flex_none().px(SIDE_INSET).py(px(8.)).child(
            div()
                .debug_selector(|| "toggle-agents-history".into())
                .w_full()
                .child(
                    SidebarButton::new("toggle-agents-history", IconName::Clock, "History")
                        .toggle_state(shows_history)
                        .tooltip(Tooltip::for_action_title(
                            if shows_history {
                                "Hide History"
                            } else {
                                "Show History"
                            },
                            &ToggleHistory,
                        ))
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(AgentsSidebarEvent::ToggleHistory)),
                        ),
                ),
        )
    }
}
