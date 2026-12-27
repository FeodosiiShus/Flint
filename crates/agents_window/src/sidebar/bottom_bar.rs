use super::*;

/// Between the clock and "History".
const HISTORY_ICON_GAP: Pixels = px(6.);

impl AgentsSidebar {
    pub(super) fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_history = self.history.is_some();
        h_flex().flex_none().ml(px(-1.)).pr_2().pb_2().pt_1().child(
            div()
                .debug_selector(|| "toggle-agents-history".into())
                .child(
                    Button::new("toggle-agents-history", "History")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Medium)
                        .label_size(LabelSize::Default)
                        .color(Color::Muted)
                        .icon_gap(HISTORY_ICON_GAP)
                        .start_icon(
                            Icon::new(IconName::Clock)
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        )
                        .toggle_state(shows_history)
                        .aria_label("History")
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
