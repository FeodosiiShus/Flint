use gpui::{AnyElement, Context};
use ui::{GLASS_RADIUS_SMALL, IconButton, Spinner, Tooltip, prelude::*};

use super::super::composer::ComposerArea;
use super::super::kiro_panel::muted;
use super::super::named;
use crate::thread::ThreadEntry;

const REWIND_PREVIEW_CHARS: usize = 120;

impl ComposerArea {
    pub(crate) fn render_kiro_knowledge(&self, cx: &Context<Self>) -> AnyElement {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        match &kiro.knowledge {
            None if self.harness_panel_loading.placeholder_visible() => rows.push(
                h_flex()
                    .w_full()
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(8.))
                    .child(
                        Spinner::new("kiro-knowledge-spinner")
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Loading the knowledge bases…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .into_any_element(),
            ),
            None => {}
            Some(Err(error)) => rows.push(
                div()
                    .debug_selector(|| "kiro-knowledge-error".into())
                    .h(px(24.))
                    .px(px(8.))
                    .child(
                        Label::new(error.clone())
                            .size(LabelSize::Small)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                    .into_any_element(),
            ),
            Some(Ok(entries)) if entries.is_empty() => rows.push(muted(
                "No knowledge bases. Add a folder to let Kiro search it.",
            )),
            Some(Ok(entries)) => {
                for (index, entry) in entries.iter().enumerate() {
                    let name = entry.name.clone();
                    rows.push(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .h(px(24.))
                            .px(px(8.))
                            .gap(px(8.))
                            .rounded(GLASS_RADIUS_SMALL)
                            .child(Label::new(entry.name.clone()))
                            .children(entry.detail.clone().map(|detail| {
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate()
                            }))
                            .child(div().flex_1())
                            .child(named(
                                format!("kiro-knowledge-remove-{index}"),
                                IconButton::new(("kiro-knowledge-remove", index), IconName::Trash)
                                    .icon_size(IconSize::Medium)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Remove the knowledge base"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let command = format!("remove {name}");
                                        this.thread.update(cx, |thread, cx| {
                                            thread.run_kiro_knowledge_command(&command, cx)
                                        });
                                    })),
                            ))
                            .into_any_element(),
                    );
                }
            }
        }
        rows.push(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap(px(8.))
                .pt(px(8.))
                .child(named(
                    "kiro-knowledge-add",
                    Button::new("kiro-knowledge-add", "Add…")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .tooltip(Tooltip::text("/knowledge add <name> <path>"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prefill_composer("/knowledge add ", window, cx)
                        })),
                ))
                .child(named(
                    "kiro-knowledge-clear",
                    Button::new("kiro-knowledge-clear", "Clear all")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread.update(cx, |thread, cx| {
                                thread.run_kiro_knowledge_command("clear", cx)
                            })
                        })),
                ))
                .child(named(
                    "kiro-knowledge-refresh",
                    Button::new("kiro-knowledge-refresh", "Refresh")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.refresh_kiro_knowledge(cx))
                        })),
                ))
                .into_any_element(),
        );
        v_flex()
            .w_full()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }

    pub(crate) fn render_kiro_rewind(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        let turns: Vec<(usize, SharedString, bool)> = thread
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                ThreadEntry::User { text } => {
                    let preview: String = text.chars().take(REWIND_PREVIEW_CHARS).collect();
                    Some((index, preview.into(), thread.can_rewind_kiro(index)))
                }
                _ => None,
            })
            .collect();
        if turns.is_empty() {
            rows.push(muted("No turns to rewind to yet."));
        }
        for (index, preview, can_rewind) in turns {
            rows.push(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .min_h(px(24.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(GLASS_RADIUS_SMALL)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(preview).size(LabelSize::Small).truncate()),
                    )
                    .child(named(
                        format!("kiro-rewind-{index}"),
                        Button::new(("kiro-rewind", index), "Rewind here")
                            .style(ButtonStyle::Ghost)
                            .size(ButtonSize::Default)
                            .disabled(!can_rewind)
                            .tooltip(Tooltip::text(
                                "Continue in a copy of the session that ends with this turn",
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.thread
                                    .update(cx, |thread, cx| thread.rewind_kiro(index, cx));
                            })),
                    ))
                    .into_any_element(),
            );
        }
        let running = thread.status.is_running();
        rows.push(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap(px(8.))
                .pt(px(8.))
                .child(named(
                    "kiro-new-session",
                    Button::new("kiro-new-session", "New session")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .disabled(running)
                        .tooltip(Tooltip::text("Clear the conversation, as /clear does"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.new_conversation(cx))
                        })),
                ))
                .when(thread.can_resume(), |row| {
                    row.child(named(
                        "kiro-past-sessions",
                        Button::new("kiro-past-sessions", "Past sessions…")
                            .style(ButtonStyle::Ghost)
                            .size(ButtonSize::Default)
                            .disabled(running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.history_menu.show(window, cx)
                            })),
                    ))
                })
                .into_any_element(),
        );
        v_flex()
            .w_full()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }
}
