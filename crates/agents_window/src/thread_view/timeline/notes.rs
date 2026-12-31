//! The failure note at the end of the timeline, and the styles of its asides.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum FailureKind {
    Failed,
    Closed,
}

/// Why the agent failed, with a way to start it again and to copy the message for a bug report.
pub(super) fn render_failure(reason: SharedString, kind: FailureKind, cx: &App) -> AnyElement {
    let danger = ui::danger_color(cx);
    let (fill, icon, icon_color) = match kind {
        FailureKind::Failed => (
            danger.opacity(0.10),
            IconName::XCircle,
            Color::Custom(danger),
        ),
        FailureKind::Closed => (ui::raised_fill(cx), IconName::Info, Color::Muted),
    };
    ui::flat_card(GLASS_RADIUS_LARGE, cx)
        .border_0()
        .v_flex()
        .debug_selector(|| "thread-failure".into())
        .w_full()
        .px(px(12.))
        .py(px(12.))
        .gap(px(12.))
        .bg(fill)
        .child(
            h_flex()
                .items_start()
                .gap(px(8.))
                .child(
                    h_flex()
                        .flex_none()
                        .pt(px(2.))
                        .child(Icon::new(icon).size(IconSize::Medium).color(icon_color)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .whitespace_normal()
                        .when(matches!(kind, FailureKind::Closed), |this| {
                            this.child(
                                Label::new("The session was closed")
                                    .color(Color::Custom(ui::strong_text(cx))),
                            )
                        })
                        .child(Label::new(reason.clone()).color(Color::Muted)),
                ),
        )
        .child(
            h_flex()
                .flex_none()
                .pl(px(24.))
                .gap(px(8.))
                .child(retry_button())
                .child(named(
                    "copy-failure",
                    Button::new("copy-failure", "Copy")
                        .size(ButtonSize::Medium)
                        .style(ButtonStyle::Ghost)
                        .start_icon(Icon::new(IconName::Copy).size(IconSize::Medium))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(reason.to_string()))
                        }),
                )),
        )
        .into_any_element()
}

fn retry_button() -> impl IntoElement {
    named(
        "retry-session",
        Button::new("retry-session", "Retry")
            .size(ButtonSize::Medium)
            .style(ButtonStyle::Secondary)
            .start_icon(Icon::new(IconName::RotateCw).size(IconSize::Medium))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(RetrySession), cx)),
    )
}

/// Thoughts read as an aside: smaller and paler than an answer.
pub(super) fn thought_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Message, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    style
}

pub(super) fn task_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Message, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    style.heading_level_metrics = None;
    if let Some(levels) = &mut style.heading_level_styles {
        for level in [
            &mut levels.h1,
            &mut levels.h2,
            &mut levels.h3,
            &mut levels.h4,
            &mut levels.h5,
            &mut levels.h6,
        ]
        .into_iter()
        .flatten()
        {
            level.font_size = Some(AgentText::Message.size(cx).into());
            level.line_height = Some(AgentText::Message.line_height(cx));
        }
    }
    style
}
