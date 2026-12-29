use serde_json::json;
use ui::ProgressBar;

use super::*;

impl ComposerArea {
    pub(super) fn render_kiro_context(
        &self,
        cx: &Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        let rows = self.render_kiro_context_rows(cx);
        let footer = self.render_kiro_context_foot(cx);
        (
            v_flex().w_full().children(rows).into_any_element(),
            Some(footer),
        )
    }

    fn render_kiro_context_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let Some(kiro) = thread.kiro() else {
            return Vec::new();
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        let percent = kiro
            .breakdown
            .as_ref()
            .map(|breakdown| breakdown.percent)
            .or(thread.context_percent);
        match percent {
            Some(percent) => {
                let threshold = kiro
                    .breakdown
                    .as_ref()
                    .and_then(|breakdown| breakdown.threshold);
                rows.push(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .h(px(28.))
                        .px(px(8.))
                        .gap(px(8.))
                        .justify_between()
                        .child(Label::new(format!(
                            "{percent:.1}% of the context window used"
                        )))
                        .children(threshold.map(|threshold| {
                            Label::new(format!("Compacts at {threshold:.0}%"))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                        }))
                        .into_any_element(),
                );
                rows.push(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .px(px(8.))
                        .pb(px(8.))
                        .child(ProgressBar::new(
                            "kiro-context-bar",
                            percent as f32,
                            100.,
                            cx,
                        ))
                        .into_any_element(),
                );
            }
            None => rows.push(muted(
                "Kiro reports the context once the session has a turn.",
            )),
        }
        if let Some(breakdown) = &kiro.breakdown {
            for part in &breakdown.parts {
                rows.push(value_row_end(
                    part.name.clone(),
                    format!("{} tokens · {:.1}%", part.tokens, part.percent).into(),
                ));
            }
            if !breakdown.files.is_empty() {
                rows.push(heading("Files in context"));
                for file in &breakdown.files {
                    rows.push(value_row_end(
                        file.name.clone(),
                        format!("{} tokens", file.tokens).into(),
                    ));
                }
            }
        }
        if !kiro.session_credits.is_empty() || !kiro.last_turn_credits.is_empty() {
            rows.push(heading("Credits"));
            for credits in &kiro.session_credits {
                rows.push(value_row_end("This session".into(), credits.label().into()));
            }
            for credits in &kiro.last_turn_credits {
                rows.push(value_row_end("Last turn".into(), credits.label().into()));
            }
        }
        if !kiro.context_rules.is_empty() {
            rows.push(heading("Added with /context add"));
            let fills = ui::window_fills(cx);
            for (index, rule) in kiro.context_rules.iter().enumerate() {
                let path = rule.path.clone();
                let action_path = path.to_string();
                let selected = self.panel_action(move |this, _, cx| {
                    let path = action_path.clone();
                    this.thread.update(cx, |thread, cx| {
                        thread
                            .change_kiro_context(json!({"subcommand": "remove", "path": path}), cx)
                    });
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
                        .child(Label::new(rule.path.clone()))
                        .child(div().flex_1())
                        .when(!rule.matched, |row| {
                            row.child(
                                Label::new("matches no file")
                                    .size(LabelSize::Small)
                                    .color(ui::waiting_color(cx)),
                            )
                        })
                        .child(named(
                            format!("kiro-context-remove-{index}"),
                            IconButton::new(("kiro-context-remove", index), IconName::Trash)
                                .icon_size(IconSize::Medium)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text("Remove from the context"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let path = path.to_string();
                                    this.thread.update(cx, |thread, cx| {
                                        thread.change_kiro_context(
                                            json!({"subcommand": "remove", "path": path}),
                                            cx,
                                        );
                                    });
                                })),
                        ))
                        .into_any_element(),
                );
            }
        }
        rows
    }

    fn render_kiro_context_foot(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(kiro) = thread.kiro() else {
            return div().into_any_element();
        };
        let running = thread.status.is_running();
        let compacting = kiro.compacting;
        let compact_enabled = !(running || compacting);
        let fills = ui::window_fills(cx);
        let add_selected = self
            .panel_action(|this, window, cx| this.prefill_composer("/context add ", window, cx));
        let clear_selected = self.panel_action(|this, _, cx| {
            this.thread.update(cx, |thread, cx| {
                thread.change_kiro_context(json!({"subcommand": "clear"}), cx)
            });
        });
        let compact_with_selected = if compact_enabled {
            self.panel_action(|this, window, cx| this.prefill_composer("/compact ", window, cx))
        } else {
            false
        };
        let compact_selected = if compact_enabled {
            self.panel_action(|this, _, cx| {
                this.thread
                    .update(cx, |thread, cx| thread.compact_kiro(None, cx));
            })
        } else {
            false
        };
        foot(vec![
            named(
                "kiro-context-add",
                Button::new("kiro-context-add", "Add path…")
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Default)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.prefill_composer("/context add ", window, cx)
                    })),
            )
            .when(add_selected, |row| row.bg(fills.open))
            .into_any_element(),
            named(
                "kiro-context-clear",
                Button::new("kiro-context-clear", "Clear added paths")
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Default)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.thread.update(cx, |thread, cx| {
                            thread.change_kiro_context(json!({"subcommand": "clear"}), cx)
                        });
                    })),
            )
            .when(clear_selected, |row| row.bg(fills.open))
            .into_any_element(),
            div().flex_1().min_w_0().into_any_element(),
            named(
                "kiro-context-compact-with",
                Button::new("kiro-context-compact-with", "Compact with instructions…")
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Default)
                    .disabled(!compact_enabled)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.prefill_composer("/compact ", window, cx)
                    })),
            )
            .when(compact_with_selected, |row| row.bg(fills.open))
            .into_any_element(),
            named(
                "kiro-context-compact",
                Button::new("kiro-context-compact", "Compact")
                    .style(ButtonStyle::Secondary)
                    .size(ButtonSize::Default)
                    .disabled(!compact_enabled)
                    .tooltip(Tooltip::text(
                        "Summarize the conversation to free context, as /compact does",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.thread
                            .update(cx, |thread, cx| thread.compact_kiro(None, cx))
                    })),
            )
            .when(compact_selected, |row| row.bg(fills.open))
            .into_any_element(),
        ])
    }
}
