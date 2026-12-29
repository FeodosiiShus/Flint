use gpui::{AnyElement, Context};
use ui::{GLASS_RADIUS_SMALL, IconButton, Spinner, Tooltip, prelude::*};

use super::super::composer::ComposerArea;
use super::super::kiro_panel::{foot, muted};
use super::super::named;
use crate::thread::ThreadEntry;

const REWIND_PREVIEW_CHARS: usize = 120;

impl ComposerArea {
    pub(crate) fn render_kiro_knowledge(
        &self,
        cx: &Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return (div().into_any_element(), None);
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        match &kiro.knowledge {
            None if self.harness_panel_loading.placeholder_visible() => rows.push(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(8.))
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Spinner::new("kiro-knowledge-spinner")
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Label::new("Loading the knowledge bases…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                    .into_any_element(),
            ),
            None => {}
            Some(Err(error)) => rows.push(
                h_flex()
                    .debug_selector(|| "kiro-knowledge-error".into())
                    .w_full()
                    .min_w_0()
                    .min_h(px(28.))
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
                let fills = ui::window_fills(cx);
                for (index, entry) in entries.iter().enumerate() {
                    let name = entry.name.clone();
                    let action_thread = self.thread.downgrade();
                    let action_name = name.to_string();
                    let selected = self.panel_action(move |_, _, cx| {
                        let command = format!("remove {action_name}");
                        action_thread
                            .update(cx, |thread, cx| {
                                thread.run_kiro_knowledge_command(&command, cx)
                            })
                            .ok();
                    });
                    rows.push(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .h(px(24.))
                            .px(px(8.))
                            .gap(px(8.))
                            .rounded(GLASS_RADIUS_SMALL)
                            .when(selected, |row| row.bg(fills.open))
                            .child(Label::new(entry.name.clone()))
                            .children(entry.detail.clone().map(|detail| {
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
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
        let fills = ui::window_fills(cx);
        let add_selected = self
            .panel_action(|this, window, cx| this.prefill_composer("/knowledge add ", window, cx));
        let clear_selected = self.panel_action(|this, _, cx| {
            this.thread.update(cx, |thread, cx| {
                thread.run_kiro_knowledge_command("clear", cx)
            });
        });
        (
            v_flex().w_full().children(rows).into_any_element(),
            Some(foot(vec![
                named(
                    "kiro-knowledge-add",
                    Button::new("kiro-knowledge-add", "Add…")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .tooltip(Tooltip::text("/knowledge add <name> <path>"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prefill_composer("/knowledge add ", window, cx)
                        })),
                )
                .when(add_selected, |row| row.bg(fills.open))
                .into_any_element(),
                named(
                    "kiro-knowledge-clear",
                    Button::new("kiro-knowledge-clear", "Clear all")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread.update(cx, |thread, cx| {
                                thread.run_kiro_knowledge_command("clear", cx)
                            })
                        })),
                )
                .when(clear_selected, |row| row.bg(fills.open))
                .into_any_element(),
            ])),
        )
    }

    pub(crate) fn render_kiro_rewind(
        &self,
        cx: &Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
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
        let fills = ui::window_fills(cx);
        for (index, preview, can_rewind) in turns {
            let selected = can_rewind
                && self.panel_action(move |this, _, cx| {
                    this.thread
                        .update(cx, |thread, cx| thread.rewind_kiro(index, cx));
                });
            rows.push(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(GLASS_RADIUS_SMALL)
                    .when(selected, |row| row.bg(fills.open))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(preview).truncate()),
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
        let new_selected = !running
            && self.panel_action(|this, _, cx| {
                this.thread
                    .update(cx, |thread, cx| thread.new_conversation(cx));
            });
        let mut foot_items = vec![
            named(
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
            )
            .when(new_selected, |row| row.bg(fills.open))
            .into_any_element(),
        ];
        if thread.can_resume() {
            let past_selected = !running
                && self.panel_action(|this, window, cx| this.history_menu.show(window, cx));
            foot_items.push(
                named(
                    "kiro-past-sessions",
                    Button::new("kiro-past-sessions", "Past sessions…")
                        .style(ButtonStyle::Ghost)
                        .size(ButtonSize::Default)
                        .disabled(running)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.history_menu.show(window, cx)),
                        ),
                )
                .when(past_selected, |row| row.bg(fills.open))
                .into_any_element(),
            );
        }
        (
            v_flex().w_full().children(rows).into_any_element(),
            Some(foot(foot_items)),
        )
    }
}
