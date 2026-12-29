use std::cell::Cell;
use std::rc::Rc;

use ui::Indicator;

use super::*;
use crate::thread::kiro::{ExternalUrl, McpState};

impl ComposerArea {
    pub(super) fn render_kiro_mcp(
        &self,
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Option<AnyElement>) {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return (Vec::new(), None);
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if kiro.mcp_servers.is_empty() {
            rows.push(muted(
                "No MCP servers. Kiro reads them from ~/.kiro/settings/mcp.json and .kiro/settings/mcp.json.",
            ));
        }
        for server in &kiro.mcp_servers {
            let (color, state) = match server.state {
                McpState::Connected => (Color::Success, "connected"),
                McpState::Connecting => (Color::Muted, "connecting"),
                McpState::Failed => (Color::Custom(ui::danger_color(cx)), "failed"),
                McpState::NeedsSignIn => (ui::waiting_color(cx), "needs sign-in"),
                McpState::Disabled => (Color::Disabled, "disabled"),
            };
            let mut detail = vec![state.to_string()];
            if server.tool_count > 0 {
                detail.push(format!("{} tools", server.tool_count));
            }
            if let Some(origin) = &server.origin {
                detail.push(origin.to_string());
            }
            rows.push(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .h(px(24.))
                            .px(px(8.))
                            .gap(px(8.))
                            .rounded(GLASS_RADIUS_SMALL)
                            .child(
                                div()
                                    .size(px(16.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Indicator::dot().color(color)),
                            )
                            .child(Label::new(server.name.clone()))
                            .child(
                                Label::new(detail.join(" · "))
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
                                    .truncate(),
                            ),
                    )
                    .children(server.error.clone().map(|error| {
                        div().w_full().min_w_0().pl(px(32.)).pb(px(4.)).child(
                            Label::new(error)
                                .size(LabelSize::Small)
                                .color(Color::Custom(ui::danger_color(cx))),
                        )
                    }))
                    .into_any_element(),
            );
        }
        for (index, request) in kiro.external_urls.iter().enumerate() {
            rows.push(self.kiro_sign_in_row(index, rows.len(), request, cx));
        }
        (rows, None)
    }

    fn kiro_sign_in_row(
        &self,
        index: usize,
        row_index: usize,
        request: &ExternalUrl,
        cx: &Context<Self>,
    ) -> AnyElement {
        let url = request.url.clone();
        let dismissed = request.url.clone();
        let active = Rc::new(Cell::new(true));
        let open_active = active.clone();
        let dismiss_active = active.clone();
        let open_click_active = active.clone();
        let dismiss_click_active = active.clone();
        let open_thread = self.thread.downgrade();
        let action_url = url.clone();
        let open_selected =
            self.panel_action_shared_at(row_index, active.clone(), move |_, _, cx| {
                open_active.set(false);
                cx.open_url(&action_url);
                open_thread
                    .update(cx, |thread, cx| thread.dismiss_kiro_url(&action_url, cx))
                    .ok();
            });
        let dismiss_thread = self.thread.downgrade();
        let dismiss_url = dismissed.clone();
        let dismiss_selected = self.panel_action_shared_at(row_index, active, move |_, _, cx| {
            dismiss_active.set(false);
            dismiss_thread
                .update(cx, |thread, cx| thread.dismiss_kiro_url(&dismiss_url, cx))
                .ok();
        });
        h_flex()
            .w_full()
            .min_w_0()
            .min_h(px(28.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(GLASS_RADIUS_SMALL)
            .when(open_selected || dismiss_selected, |row| {
                self.panel_selected_row(row, cx)
            })
            .child(
                Icon::new(IconName::Link)
                    .size(IconSize::Medium)
                    .color(Color::Accent),
            )
            .child(
                Label::new(match &request.server {
                    Some(server) => format!("{server} asks you to sign in"),
                    None => "Kiro asks you to open a page".to_string(),
                })
                .size(LabelSize::Small),
            )
            .child(div().flex_1())
            .child(
                self.panel_control(
                    named(
                        format!("kiro-open-url-{index}"),
                        Button::new(("kiro-open-url", index), "Open")
                            .style(ButtonStyle::Secondary)
                            .size(ButtonSize::Default)
                            .tooltip(Tooltip::text(url.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                open_click_active.set(false);
                                cx.open_url(&url);
                                let url = url.clone();
                                this.thread
                                    .update(cx, |thread, cx| thread.dismiss_kiro_url(&url, cx));
                            })),
                    ),
                    open_selected,
                    cx,
                ),
            )
            .child(
                self.panel_control(
                    named(
                        format!("kiro-dismiss-url-{index}"),
                        Button::new(("kiro-dismiss-url", index), "Dismiss")
                            .style(ButtonStyle::Ghost)
                            .size(ButtonSize::Default)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                dismiss_click_active.set(false);
                                let url = dismissed.clone();
                                this.thread
                                    .update(cx, |thread, cx| thread.dismiss_kiro_url(&url, cx));
                            })),
                    ),
                    dismiss_selected,
                    cx,
                ),
            )
            .into_any_element()
    }
}
