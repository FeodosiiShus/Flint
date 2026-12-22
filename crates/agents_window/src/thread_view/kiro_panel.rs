//! What Kiro's terminal shows with `/context`, `/mcp`, `/tools`, `/hooks`,
//! `/prompts`, `/knowledge` and `/rewind`, as one panel over the composer,
//! and the consent scope of its permission prompts.

use gpui::{AnyElement, App, Context, Focusable as _, SharedString, Window};
use serde_json::json;
use ui::{
    CloseButton, CloseButtonSize, Indicator, ProgressBar, Switch, ToggleState, Tooltip, prelude::*,
};
use util::ResultExt as _;

use super::composer::ComposerArea;
use crate::{
    harness::Harness,
    open_in_editor,
    thread::{
        PendingPermission, ThreadEntry,
        kiro::{self, ConsentScope, KiroTab, McpState},
    },
};

/// How much of a user message a rewind row shows.
const REWIND_PREVIEW_CHARS: usize = 120;

impl ComposerArea {
    fn is_kiro(&self, cx: &App) -> bool {
        self.thread.read(cx).harness == Harness::KiroCli
    }

    /// Commands that open something the view owns: `/chat` lists the past
    /// sessions like the history button.
    pub(super) fn run_kiro_view_command(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_kiro(cx) || text.trim() != "/chat" {
            return false;
        }
        if self.thread.read(cx).can_resume() {
            self.history_menu.show(window, cx);
        } else {
            self.open_kiro_tab(KiroTab::Rewind, cx);
        }
        true
    }

    /// Shows the tab a command asked for, once, and opens the files a
    /// command asked to edit, where Kiro's terminal opens `$EDITOR`.
    pub(super) fn take_requested_kiro_tab(&mut self, cx: &mut Context<Self>) {
        let (tab, files) = self.thread.update(cx, |thread, _| {
            (
                thread.take_requested_kiro_tab(),
                thread.take_requested_kiro_files(),
            )
        });
        if let Some(tab) = tab {
            self.kiro_tab = Some(tab);
        }
        if files.is_empty() {
            return;
        }
        let open = open_in_editor::open_behind(files, cx);
        self.thread.update(cx, |_, cx| {
            cx.spawn(async move |thread, cx| {
                if let Err(error) = open.await {
                    thread
                        .update(cx, |thread, cx| {
                            thread.push_notice(format!("Could not open the file: {error:#}"), true);
                            cx.notify();
                        })
                        .log_err();
                }
            })
            .detach();
        });
    }

    pub(super) fn open_kiro_tab(&mut self, tab: KiroTab, cx: &mut Context<Self>) {
        self.kiro_tab = Some(tab);
        self.thread.update(cx, |thread, cx| match tab {
            KiroTab::Context => thread.refresh_kiro_context(cx),
            KiroTab::Hooks => thread.refresh_kiro_hooks(false, cx),
            KiroTab::Knowledge => thread.refresh_kiro_knowledge(cx),
            KiroTab::Mcp | KiroTab::Tools | KiroTab::Steering | KiroTab::Rewind => {}
        });
        cx.notify();
    }

    fn toggle_kiro_panel(&mut self, cx: &mut Context<Self>) {
        match self.kiro_tab {
            Some(_) => {
                self.kiro_tab = None;
                cx.notify();
            }
            None => self.open_kiro_tab(KiroTab::Context, cx),
        }
    }

    /// Puts `text` in the composer for the user to finish, such as the path
    /// of `/context add`.
    pub(super) fn prefill_composer(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |editor, cx| {
            editor.set_text(text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    pub(super) fn render_kiro_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        thread.kiro()?;
        let open = self.kiro_tab.is_some();
        Some(
            IconButton::new("kiro-panel-toggle", IconName::Settings)
                .icon_size(IconSize::Small)
                .icon_color(if open { Color::Accent } else { Color::Muted })
                .toggle_state(open)
                .tooltip(Tooltip::text(
                    "Context, MCP servers, tools, hooks, steering, knowledge and rewind",
                ))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_kiro_panel(cx)))
                .into_any_element(),
        )
    }

    /// What runs in the background of a Kiro turn: compaction, and the
    /// messages waiting to join it.
    pub(super) fn render_kiro_status(&self, cx: &App) -> Option<AnyElement> {
        let kiro = self.thread.read(cx).kiro()?;
        if !kiro.compacting && kiro.queued_steering.is_empty() {
            return None;
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        if kiro.compacting {
            rows.push(status_row(
                IconName::ArrowCircle,
                "Compacting the conversation…".into(),
            ));
        }
        for (_, content) in &kiro.queued_steering {
            rows.push(status_row(
                IconName::ListTodo,
                format!("Joins the running turn: {content}").into(),
            ));
        }
        Some(v_flex().gap_0p5().px_1().children(rows).into_any_element())
    }

    pub(super) fn render_kiro_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let tab = self.kiro_tab?;
        self.thread.read(cx).kiro()?;
        let tabs = KiroTab::ALL
            .into_iter()
            .map(|each| {
                Button::new(
                    SharedString::from(format!("kiro-tab-{}", each.label())),
                    each.label(),
                )
                .style(ButtonStyle::Subtle)
                .size(ButtonSize::Compact)
                .toggle_state(each == tab)
                .on_click(cx.listener(move |this, _, _, cx| this.open_kiro_tab(each, cx)))
            })
            .collect::<Vec<_>>();
        let body = match tab {
            KiroTab::Context => self.render_kiro_context(cx),
            KiroTab::Mcp => self.render_kiro_mcp(cx),
            KiroTab::Tools => self.render_kiro_tools(cx),
            KiroTab::Hooks => self.render_kiro_hooks(cx),
            KiroTab::Steering => self.render_kiro_steering(cx),
            KiroTab::Knowledge => self.render_kiro_knowledge(cx),
            KiroTab::Rewind => self.render_kiro_rewind(cx),
        };
        Some(
            v_flex()
                .id("kiro-panel")
                .popup_surface(cx)
                .w_full()
                .p_2()
                .gap_2()
                .child(
                    h_flex()
                        .gap_0p5()
                        .child(h_flex().flex_1().flex_wrap().gap_0p5().children(tabs))
                        .child(
                            CloseButton::new("kiro-panel-close", CloseButtonSize::Header)
                                .aria_label("Close the Kiro panel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.kiro_tab = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .id("kiro-panel-body")
                        .max_h(rems(18.))
                        .overflow_y_scroll()
                        .gap_1()
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_kiro_context(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(kiro) = thread.kiro() else {
            return div().into_any_element();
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
                        .justify_between()
                        .child(Label::new(format!(
                            "{percent:.1}% of the context window used"
                        )))
                        .children(threshold.map(|threshold| {
                            Label::new(format!("Compacts at {threshold:.0}%"))
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                        }))
                        .into_any_element(),
                );
                rows.push(
                    ProgressBar::new("kiro-context-bar", percent as f32, 100., cx)
                        .into_any_element(),
                );
            }
            None => rows.push(muted(
                "Kiro reports the context once the session has a turn.",
            )),
        }
        if let Some(breakdown) = &kiro.breakdown {
            for part in &breakdown.parts {
                rows.push(value_row(
                    part.name.clone(),
                    format!("{} tokens · {:.1}%", part.tokens, part.percent).into(),
                ));
            }
            if !breakdown.files.is_empty() {
                rows.push(heading("Files in context"));
                for file in &breakdown.files {
                    rows.push(value_row(
                        file.name.clone(),
                        format!("{} tokens", file.tokens).into(),
                    ));
                }
            }
        }
        if !kiro.session_credits.is_empty() || !kiro.last_turn_credits.is_empty() {
            rows.push(heading("Credits"));
            for credits in &kiro.session_credits {
                rows.push(value_row("This session".into(), credits.label().into()));
            }
            for credits in &kiro.last_turn_credits {
                rows.push(value_row("Last turn".into(), credits.label().into()));
            }
        }
        if !kiro.context_rules.is_empty() {
            rows.push(heading("Added with /context add"));
            for (index, rule) in kiro.context_rules.iter().enumerate() {
                let path = rule.path.clone();
                rows.push(
                    h_flex()
                        .gap_2()
                        .child(Label::new(rule.path.clone()).size(LabelSize::Small))
                        .when(!rule.matched, |row| {
                            row.child(
                                Label::new("matches no file")
                                    .size(LabelSize::Small)
                                    .color(Color::Warning),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            IconButton::new(("kiro-context-remove", index), IconName::Trash)
                                .icon_size(IconSize::Small)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text("Remove from the context"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let path = path.to_string();
                                    this.thread.update(cx, |thread, cx| {
                                        thread.change_kiro_context(
                                            json!({"subcommand": "remove", "path": path}),
                                            cx,
                                        )
                                    });
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        let running = thread.status.is_running();
        let compacting = kiro.compacting;
        rows.push(
            h_flex()
                .gap_1()
                .pt_1()
                .child(
                    Button::new("kiro-context-add", "Add path…")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prefill_composer("/context add ", window, cx)
                        })),
                )
                .child(
                    Button::new("kiro-context-clear", "Clear added paths")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread.update(cx, |thread, cx| {
                                thread.change_kiro_context(json!({"subcommand": "clear"}), cx)
                            })
                        })),
                )
                .child(
                    Button::new("kiro-context-compact", "Compact")
                        .style(ButtonStyle::Filled)
                        .size(ButtonSize::Compact)
                        .disabled(running || compacting)
                        .tooltip(Tooltip::text(
                            "Summarize the conversation to free context, as /compact does",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.compact_kiro(None, cx))
                        })),
                )
                .child(
                    Button::new("kiro-context-compact-with", "Compact with instructions…")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .disabled(running || compacting)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prefill_composer("/compact ", window, cx)
                        })),
                )
                .into_any_element(),
        );
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_mcp(&self, cx: &Context<Self>) -> AnyElement {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return div().into_any_element();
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
                McpState::Failed => (Color::Error, "failed"),
                McpState::NeedsSignIn => (Color::Warning, "needs sign-in"),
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
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Indicator::dot().color(color))
                            .child(Label::new(server.name.clone()))
                            .child(
                                Label::new(detail.join(" · "))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .children(server.error.clone().map(|error| {
                        div()
                            .pl_4()
                            .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                    }))
                    .into_any_element(),
            );
        }
        for (index, request) in kiro.external_urls.iter().enumerate() {
            let url = request.url.clone();
            let dismissed = request.url.clone();
            rows.push(
                h_flex()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Link)
                            .size(IconSize::Small)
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
                        Button::new(("kiro-open-url", index), "Open")
                            .style(ButtonStyle::Filled)
                            .size(ButtonSize::Compact)
                            .tooltip(Tooltip::text(url.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.open_url(&url);
                                let url = url.clone();
                                this.thread
                                    .update(cx, |thread, cx| thread.dismiss_kiro_url(&url, cx));
                            })),
                    )
                    .child(
                        Button::new(("kiro-dismiss-url", index), "Dismiss")
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let url = dismissed.clone();
                                this.thread
                                    .update(cx, |thread, cx| thread.dismiss_kiro_url(&url, cx));
                            })),
                    )
                    .into_any_element(),
            );
        }
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_tools(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(kiro) = thread.kiro() else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = vec![
            Switch::new(
                "kiro-trust-all",
                if kiro.trust_all_tools {
                    ToggleState::Selected
                } else {
                    ToggleState::Unselected
                },
            )
            .label("Trust all tools for this session (/tools trust-all)")
            .on_click(cx.listener(|this, state: &ToggleState, _, cx| {
                let trust = *state == ToggleState::Selected;
                this.thread
                    .update(cx, |thread, cx| thread.set_trust_all_tools(trust, cx));
            }))
            .into_any_element(),
        ];
        if !kiro.tool_tags.is_empty() {
            rows.push(heading("Tools"));
            for tag in &kiro.tool_tags {
                rows.push(value_row(
                    format!("@{}", tag.tag).into(),
                    match &tag.description {
                        Some(description) => format!("{description} · {}", tag.source).into(),
                        None => tag.source.clone(),
                    },
                ));
            }
        }
        if let Some((status, reason)) = &kiro.sandbox {
            rows.push(heading("Command sandbox"));
            rows.push(value_row(
                status.clone(),
                reason.clone().unwrap_or_default(),
            ));
        }
        if !kiro.powers.is_empty() {
            rows.push(heading("Powers"));
            for power in &kiro.powers {
                rows.push(value_row(power.clone(), SharedString::default()));
            }
        }
        let settings: Vec<_> = thread
            .options
            .iter()
            .filter(|option| kiro::is_session_setting(&option.id))
            .filter_map(|option| {
                let (is_on, other) = kiro::toggled(option)?;
                Some((option.id.clone(), option.name.clone(), is_on, other))
            })
            .collect();
        if !settings.is_empty() {
            rows.push(heading("Session settings"));
        }
        for (option_id, name, is_on, other) in settings {
            rows.push(
                Switch::new(
                    SharedString::from(format!("kiro-setting-{option_id}")),
                    if is_on {
                        ToggleState::Selected
                    } else {
                        ToggleState::Unselected
                    },
                )
                .label(name)
                .on_click(cx.listener(move |this, _: &ToggleState, _, cx| {
                    let option_id = option_id.clone();
                    let value = other.clone();
                    this.thread
                        .update(cx, |thread, cx| thread.set_option(&option_id, value, cx));
                }))
                .into_any_element(),
            );
        }
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_hooks(&self, cx: &Context<Self>) -> AnyElement {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if kiro.hooks.is_empty() {
            rows.push(muted(
                "No hooks. Kiro reads them from the agent's configuration and .kiro/hooks.",
            ));
        }
        for hook in &kiro.hooks {
            let mut detail = Vec::new();
            if let Some(trigger) = &hook.trigger {
                detail.push(trigger.to_string());
            }
            if let Some(matcher) = &hook.matcher {
                detail.push(format!("matches {matcher}"));
            }
            if !hook.action.is_empty() {
                detail.push(hook.action.to_string());
            }
            if !hook.enabled {
                detail.push("disabled".to_string());
            }
            rows.push(value_row(hook.name.clone(), detail.join(" · ").into()));
        }
        rows.push(
            Button::new("kiro-hooks-refresh", "Refresh")
                .style(ButtonStyle::Subtle)
                .size(ButtonSize::Compact)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.thread
                        .update(cx, |thread, cx| thread.refresh_kiro_hooks(false, cx))
                }))
                .into_any_element(),
        );
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_steering(&self, cx: &Context<Self>) -> AnyElement {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(heading("Steering"));
        if kiro.steering.is_empty() {
            rows.push(muted(
                "No steering files. Kiro reads them from ~/.kiro/steering and .kiro/steering.",
            ));
        }
        for document in &kiro.steering {
            let detail = [document.inclusion.clone(), document.scope.clone()]
                .into_iter()
                .flatten()
                .map(|part| part.to_string())
                .collect::<Vec<_>>()
                .join(" · ");
            rows.push(value_row(document.name.clone(), detail.into()));
        }
        rows.push(heading("Prompts and skills"));
        if kiro.prompts.is_empty() {
            rows.push(muted(
                "No prompts. Kiro reads them from ~/.kiro/prompts and .kiro/prompts.",
            ));
        }
        for (index, prompt) in kiro.prompts.iter().enumerate() {
            let invocation = format!("{} ", prompt.invocation());
            rows.push(
                Button::new(("kiro-prompt", index), prompt.invocation())
                    .style(ButtonStyle::Subtle)
                    .size(ButtonSize::Compact)
                    .tooltip(Tooltip::text(prompt.description.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.prefill_composer(&invocation, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_knowledge(&self, cx: &Context<Self>) -> AnyElement {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        match &kiro.knowledge {
            None => rows.push(muted("Loading the knowledge bases…")),
            Some(entries) if entries.is_empty() => rows.push(muted(
                "No knowledge bases. Add a folder to let Kiro search it.",
            )),
            Some(entries) => {
                for (index, entry) in entries.iter().enumerate() {
                    let name = entry.name.clone();
                    rows.push(
                        h_flex()
                            .gap_2()
                            .child(Label::new(entry.name.clone()))
                            .children(entry.detail.clone().map(|detail| {
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                            }))
                            .child(div().flex_1())
                            .child(
                                IconButton::new(("kiro-knowledge-remove", index), IconName::Trash)
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Remove the knowledge base"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let command = format!("remove {name}");
                                        this.thread.update(cx, |thread, cx| {
                                            thread.run_kiro_knowledge_command(&command, cx)
                                        });
                                    })),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        rows.push(
            h_flex()
                .gap_1()
                .pt_1()
                .child(
                    Button::new("kiro-knowledge-add", "Add…")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .tooltip(Tooltip::text("/knowledge add <name> <path>"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prefill_composer("/knowledge add ", window, cx)
                        })),
                )
                .child(
                    Button::new("kiro-knowledge-clear", "Clear all")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread.update(cx, |thread, cx| {
                                thread.run_kiro_knowledge_command("clear", cx)
                            })
                        })),
                )
                .child(
                    Button::new("kiro-knowledge-refresh", "Refresh")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.refresh_kiro_knowledge(cx))
                        })),
                )
                .into_any_element(),
        );
        v_flex().gap_1().children(rows).into_any_element()
    }

    fn render_kiro_rewind(&self, cx: &Context<Self>) -> AnyElement {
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
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(preview).size(LabelSize::Small).truncate()),
                    )
                    .child(
                        Button::new(("kiro-rewind", index), "Rewind here")
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .disabled(!can_rewind)
                            .tooltip(Tooltip::text(
                                "Continue in a copy of the session that ends with this turn",
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.thread
                                    .update(cx, |thread, cx| thread.rewind_kiro(index, cx));
                            })),
                    )
                    .into_any_element(),
            );
        }
        let running = thread.status.is_running();
        rows.push(
            h_flex()
                .gap_1()
                .pt_1()
                .child(
                    Button::new("kiro-new-session", "New session")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .disabled(running)
                        .tooltip(Tooltip::text("Clear the conversation, as /clear does"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.new_conversation(cx))
                        })),
                )
                .when(thread.can_resume(), |row| {
                    row.child(
                        Button::new("kiro-past-sessions", "Past sessions…")
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .disabled(running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.history_menu.show(window, cx)
                            })),
                    )
                })
                .into_any_element(),
        );
        v_flex().gap_1().children(rows).into_any_element()
    }

    /// What a Kiro permission covers, and how far its "always" answers
    /// reach: this session, this workspace or every session of the user.
    pub(super) fn render_kiro_consent(
        &self,
        index: usize,
        permission: &PendingPermission,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let consent = permission.consent.as_ref()?;
        let lasting = permission.options.iter().any(|option| {
            matches!(
                option.kind,
                agent_client_protocol_schema::v1::PermissionOptionKind::AllowAlways
                    | agent_client_protocol_schema::v1::PermissionOptionKind::RejectAlways
            )
        });
        let subject = match (&consent.capability, &consent.resource) {
            (Some(capability), Some(resource)) => Some(format!("{capability}: {resource}")),
            (Some(capability), None) => Some(capability.to_string()),
            (None, Some(resource)) => Some(resource.to_string()),
            (None, None) => None,
        };
        let scope = self.kiro_consent_scope;
        Some(
            h_flex()
                .gap_2()
                .children(subject.map(|subject| {
                    Label::new(subject)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate()
                }))
                .child(div().flex_1())
                .when(lasting && consent.persistable, |row| {
                    row.child(
                        Button::new(
                            ("kiro-consent-scope", index),
                            format!("Always: {}", scope.label()),
                        )
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Compact)
                        .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::XSmall))
                        .tooltip(Tooltip::text(
                            "Where an \"always\" answer is kept; click to change",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.kiro_consent_scope = next_scope(this.kiro_consent_scope);
                            cx.notify();
                        })),
                    )
                })
                .into_any_element(),
        )
    }
}

fn next_scope(scope: ConsentScope) -> ConsentScope {
    let index = ConsentScope::ALL
        .iter()
        .position(|each| *each == scope)
        .unwrap_or(0);
    ConsentScope::ALL
        .get(index + 1)
        .copied()
        .unwrap_or(ConsentScope::Session)
}

fn heading(text: &'static str) -> AnyElement {
    div()
        .pt_1()
        .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}

fn muted(text: &'static str) -> AnyElement {
    Label::new(text)
        .size(LabelSize::Small)
        .color(Color::Muted)
        .into_any_element()
}

fn value_row(name: SharedString, value: SharedString) -> AnyElement {
    h_flex()
        .gap_2()
        .child(Label::new(name).size(LabelSize::Small))
        .child(
            div().flex_1().min_w_0().child(
                Label::new(value)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            ),
        )
        .into_any_element()
}

fn status_row(icon: IconName, text: SharedString) -> AnyElement {
    h_flex()
        .gap_2()
        .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
        .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::thread::ThreadOption;
    use crate::thread::kiro::{self, Consent, Credits, KiroTab as Tab};

    #[test]
    fn the_consent_scope_cycles_through_session_workspace_and_user() {
        assert_eq!(next_scope(ConsentScope::Session), ConsentScope::Workspace);
        assert_eq!(next_scope(ConsentScope::Workspace), ConsentScope::User);
        assert_eq!(next_scope(ConsentScope::User), ConsentScope::Session);
    }

    #[test]
    fn kiro_tabs_keep_their_order() {
        assert_eq!(
            Tab::ALL,
            [
                Tab::Context,
                Tab::Mcp,
                Tab::Tools,
                Tab::Hooks,
                Tab::Steering,
                Tab::Knowledge,
                Tab::Rewind,
            ]
        );
    }

    #[test]
    fn kiro_tab_labels_read_like_the_terminal_menu() {
        assert_eq!(
            Tab::ALL.map(Tab::label),
            [
                "Context",
                "MCP",
                "Tools",
                "Hooks",
                "Steering",
                "Knowledge",
                "Rewind"
            ]
        );
    }

    #[test]
    fn kiro_tab_labels_are_unique() {
        let mut labels = Tab::ALL.map(Tab::label).to_vec();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Tab::ALL.len());
    }

    #[test]
    fn kiro_tabs_hash_independently() {
        let tabs = Tab::ALL
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(tabs.len(), 7);
    }

    #[test]
    fn consent_scopes_keep_their_order() {
        assert_eq!(
            ConsentScope::ALL,
            [
                ConsentScope::Session,
                ConsentScope::Workspace,
                ConsentScope::User
            ]
        );
    }

    #[test]
    fn consent_scope_labels_describe_where_answers_are_kept() {
        assert_eq!(
            ConsentScope::ALL.map(ConsentScope::label),
            ["for this session", "in this workspace", "for your user"]
        );
    }

    #[test]
    fn cycling_consent_scope_three_times_returns_to_start() {
        let start = ConsentScope::Workspace;
        let twice = next_scope(next_scope(next_scope(start)));
        assert_eq!(twice, start);
    }

    fn credits(value: f64, unit: &str, plural: &str) -> Credits {
        Credits {
            value,
            unit: unit.to_string().into(),
            unit_plural: plural.to_string().into(),
        }
    }

    #[test]
    fn credits_one_is_singular() {
        assert_eq!(credits(1., "credit", "credits").label(), "1.00 credit");
    }

    #[test]
    fn credits_near_one_uses_singular_unit() {
        assert_eq!(credits(1.004, "credit", "credits").label(), "1.00 credit");
    }

    #[test]
    fn credits_just_past_one_uses_plural_unit() {
        assert_eq!(credits(1.006, "credit", "credits").label(), "1.01 credits");
    }

    #[test]
    fn credits_below_ten_have_two_decimals() {
        assert_eq!(credits(2.344, "credit", "credits").label(), "2.34 credits");
    }

    #[test]
    fn credits_at_ten_have_one_decimal() {
        assert_eq!(credits(12.34, "credit", "credits").label(), "12.3 credits");
    }

    #[test]
    fn credits_zero_has_two_decimals() {
        assert_eq!(credits(0., "credit", "credits").label(), "0.00 credits");
    }

    #[test]
    fn credits_empty_unit_omit_suffix() {
        assert_eq!(credits(2.5, "", "").label(), "2.50");
    }

    #[test]
    fn credits_singular_unit_at_large_value_still_singular() {
        assert_eq!(credits(1., "request", "requests").label(), "1.00 request");
    }

    #[test]
    fn session_setting_ids_are_recognized() {
        for id in [
            "memoryReflection",
            "sessionToolsAwareness",
            "sessionToolsMessaging",
            "sessionToolsLocal",
            "sessionToolsCloud",
            "sessionToolsConductor",
            "contentCollection",
        ] {
            assert!(kiro::is_session_setting(id), "{id}");
        }
    }

    #[test]
    fn ordinary_option_ids_are_not_session_settings() {
        for id in ["model", "mode", "effortLevel", "", "sessionTools"] {
            assert!(!kiro::is_session_setting(id), "{id}");
        }
    }

    fn option(current: &str, choices: &[&str]) -> ThreadOption {
        ThreadOption {
            id: "setting".into(),
            name: "Setting".into(),
            category: crate::thread::OptionCategory::Other,
            current: current.to_string().into(),
            choices: choices
                .iter()
                .map(|value| crate::thread::OptionChoice {
                    value: (*value).to_string().into(),
                    name: (*value).to_string().into(),
                    description: None,
                    group: None,
                })
                .collect(),
            source: crate::thread::OptionSource::ConfigOption,
        }
    }

    #[test]
    fn toggled_reads_on_values_as_true() {
        for value in ["on", "enabled", "true", "yes"] {
            let option = option(value, &[value, "off"]);
            assert_eq!(
                kiro::toggled(&option),
                Some((true, "off".to_string().into())),
                "{value}"
            );
        }
    }

    #[test]
    fn toggled_reads_other_values_as_false() {
        for value in ["off", "disabled", "false", "no", "random"] {
            let option = option(value, &["on", value]);
            assert_eq!(
                kiro::toggled(&option),
                Some((false, "on".to_string().into())),
                "{value}"
            );
        }
    }

    #[test]
    fn toggled_requires_exactly_two_choices() {
        assert_eq!(kiro::toggled(&option("on", &["on"])), None);
        assert_eq!(kiro::toggled(&option("on", &["on", "off", "auto"])), None);
        assert_eq!(kiro::toggled(&option("on", &[])), None);
    }

    #[test]
    fn toggled_without_a_different_choice_is_none() {
        assert_eq!(kiro::toggled(&option("on", &["on", "on"])), None);
    }

    #[test]
    fn kiro_parse_command_splits_name_and_arguments() {
        assert_eq!(kiro::parse_command("/model opus"), Some(("model", "opus")));
    }

    #[test]
    fn kiro_parse_command_without_arguments() {
        assert_eq!(kiro::parse_command("/clear"), Some(("clear", "")));
    }

    #[test]
    fn kiro_parse_command_trims_outer_whitespace() {
        assert_eq!(
            kiro::parse_command("  /context add src  "),
            Some(("context", "add src"))
        );
    }

    #[test]
    fn kiro_parse_command_trims_arguments() {
        assert_eq!(
            kiro::parse_command("/model    opus   "),
            Some(("model", "opus"))
        );
    }

    #[test]
    fn kiro_parse_command_rejects_empty_slash() {
        assert_eq!(kiro::parse_command("/"), None);
        assert_eq!(kiro::parse_command("   /   "), None);
    }

    #[test]
    fn kiro_parse_command_requires_leading_slash() {
        assert_eq!(kiro::parse_command("model opus"), None);
        assert_eq!(kiro::parse_command(""), None);
    }

    #[test]
    fn kiro_parse_command_keeps_unicode_name() {
        assert_eq!(
            kiro::parse_command("/модель опус"),
            Some(("модель", "опус"))
        );
    }

    #[test]
    fn kiro_parse_command_preserves_spaces_between_arguments() {
        assert_eq!(
            kiro::parse_command("/context add a b"),
            Some(("context", "add a b"))
        );
    }

    #[test]
    fn kiro_parse_command_handles_newline() {
        assert_eq!(
            kiro::parse_command("/rename new title"),
            Some(("rename", "new title"))
        );
        assert_eq!(kiro::parse_command("/clear\n"), Some(("clear", "")));
    }

    #[test]
    fn kiro_local_commands_mirror_the_terminal_constant() {
        let commands = kiro::local_commands();
        assert_eq!(commands.len(), kiro::COMMANDS.len());
        for (index, command) in commands.iter().enumerate() {
            let (name, description, hint) = kiro::COMMANDS[index];
            assert_eq!(command.name.as_ref(), name);
            assert_eq!(command.description.as_ref(), description);
            assert_eq!(command.hint.as_deref(), hint);
        }
    }

    #[test]
    fn kiro_local_commands_have_non_empty_names() {
        assert!(
            kiro::local_commands()
                .iter()
                .all(|command| !command.name.is_empty())
        );
    }

    fn choice(value: &str, name: &str, description: Option<&str>) -> crate::thread::OptionChoice {
        crate::thread::OptionChoice {
            value: value.to_string().into(),
            name: name.to_string().into(),
            description: description.map(Into::into),
            group: None,
        }
    }

    #[test]
    fn kiro_matching_choice_finds_by_value_ignoring_case() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "a".into(),
            choices: vec![choice("claude-opus", "Claude Opus", None)],
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert_eq!(
            kiro::matching_choice(&option, "CLAUDE-OPUS").map(|choice| choice.value.as_ref()),
            Some("claude-opus")
        );
    }

    #[test]
    fn kiro_matching_choice_finds_by_name_ignoring_case() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "a".into(),
            choices: vec![choice("x", "Claude Opus", None)],
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert_eq!(
            kiro::matching_choice(&option, "claude opus").map(|choice| choice.value.as_ref()),
            Some("x")
        );
    }

    #[test]
    fn kiro_matching_choice_trims_typed_text() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "a".into(),
            choices: vec![choice("auto", "Auto", None)],
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert!(kiro::matching_choice(&option, "  auto  ").is_some());
    }

    #[test]
    fn kiro_matching_choice_returns_none_when_absent() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "a".into(),
            choices: vec![choice("x", "X", None)],
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert!(kiro::matching_choice(&option, "y").is_none());
        assert!(kiro::matching_choice(&option, "").is_none());
    }

    #[test]
    fn kiro_choices_report_marks_current_and_others() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "b".into(),
            choices: vec![
                choice("a", "Alpha", None),
                choice("b", "Beta", Some("fast")),
            ],
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert_eq!(
            kiro::choices_report(&option),
            "Model:\n○ Alpha\n● Beta — fast"
        );
    }

    #[test]
    fn kiro_choices_report_empty_choices() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "a".into(),
            choices: Vec::new(),
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert_eq!(kiro::choices_report(&option), "Model:\n");
    }

    #[test]
    fn kiro_presets_report_lists_name_and_description() {
        let report = kiro::presets_report(&json!({"presets": [
            {"name": "Ask", "description": "Confirm each tool"},
            {"id": "auto"}
        ]}));
        assert_eq!(
            report,
            "Permission presets (turn one on with /permissions add <preset>):\nAsk — Confirm each tool\nauto"
        );
    }

    #[test]
    fn kiro_presets_report_empty_message() {
        assert_eq!(
            kiro::presets_report(&json!({})),
            "Kiro offers no permission presets."
        );
        assert_eq!(
            kiro::presets_report(&json!({"presets": []})),
            "Kiro offers no permission presets."
        );
    }

    #[test]
    fn kiro_presets_report_skips_unnamed_presets() {
        assert_eq!(
            kiro::presets_report(&json!({"presets": [{"description": "none"}]})),
            "Kiro offers no permission presets."
        );
    }

    #[test]
    fn kiro_mcp_parses_server_states() {
        let servers = kiro::parse_mcp_servers(&json!({"servers": [
            {"name": "a", "status": "connected"},
            {"name": "b", "status": "connecting"},
            {"name": "c", "status": "disabled"},
            {"name": "d", "failedAuthorization": true},
            {"name": "e"}
        ]}));
        let states = servers
            .iter()
            .map(|server| server.state)
            .collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                McpState::Connected,
                McpState::Connecting,
                McpState::Disabled,
                McpState::NeedsSignIn,
                McpState::Failed,
            ]
        );
    }

    #[test]
    fn kiro_mcp_reads_tools_error_and_origin() {
        let servers = kiro::parse_mcp_servers(&json!({"servers": [{
            "name": "  docs  ",
            "status": "connected",
            "errorMessage": "  auth expired  ",
            "tools": [{"name": "a"}, {"name": "b"}],
            "_meta": {"kiro": {"resource": {"source": {"origin": "workspace"}}}}
        }]}));
        assert_eq!(servers.len(), 1);
        let server = &servers[0];
        assert_eq!(server.name.as_ref(), "docs");
        assert_eq!(server.error.as_deref(), Some("auth expired"));
        assert_eq!(server.tool_count, 2);
        assert_eq!(server.origin.as_deref(), Some("workspace"));
    }

    #[test]
    fn kiro_mcp_skips_servers_without_names() {
        let servers = kiro::parse_mcp_servers(&json!({"servers": [{"status": "connected"}]}));
        assert!(servers.is_empty());
    }

    #[test]
    fn kiro_mcp_handles_missing_servers_array() {
        assert!(kiro::parse_mcp_servers(&json!({})).is_empty());
        assert!(kiro::parse_mcp_servers(&json!({"servers": "x"})).is_empty());
    }

    #[test]
    fn kiro_context_breakdown_reads_top_level_percent() {
        let breakdown = kiro::parse_context_breakdown(&json!({
            "usagePercentage": 42.5,
            "summarizationThreshold": 80.0
        }))
        .expect("a breakdown");
        assert_eq!(breakdown.percent, 42.5);
        assert_eq!(breakdown.threshold, Some(80.0));
        assert!(breakdown.parts.is_empty());
    }

    #[test]
    fn kiro_context_breakdown_reads_nested_context_usage() {
        let breakdown = kiro::parse_context_breakdown(&json!({
            "contextUsage": {"usagePercentage": 30.0, "summarizationThreshold": 75.0}
        }))
        .expect("a breakdown");
        assert_eq!(breakdown.percent, 30.0);
        assert_eq!(breakdown.threshold, Some(75.0));
    }

    #[test]
    fn kiro_context_breakdown_clamps_percent() {
        assert_eq!(
            kiro::parse_context_breakdown(&json!({"usagePercentage": 150.0}))
                .expect("a breakdown")
                .percent,
            100.0
        );
        assert_eq!(
            kiro::parse_context_breakdown(&json!({"usagePercentage": -5.0}))
                .expect("a breakdown")
                .percent,
            0.0
        );
    }

    #[test]
    fn kiro_context_breakdown_requires_percent() {
        assert_eq!(kiro::parse_context_breakdown(&json!({})), None);
        assert_eq!(
            kiro::parse_context_breakdown(&json!({"usagePercentage": "high"})),
            None
        );
    }

    #[test]
    fn kiro_context_breakdown_reads_named_parts() {
        let breakdown = kiro::parse_context_breakdown(&json!({
            "usagePercentage": 50.0,
            "breakdown": {
                "contextFiles": {"tokens": 1200, "percent": 40.0},
                "tools": {"tokens": 300, "percent": 10.0},
                "memory": {"tokens": "not a number", "percent": "x"}
            }
        }))
        .expect("a breakdown");
        let parts = breakdown
            .parts
            .iter()
            .map(|part| (part.name.to_string(), part.tokens, part.percent))
            .collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                ("Context files".to_string(), 1200, 40.0),
                ("Tools".to_string(), 300, 10.0),
                ("Memory".to_string(), 0, 0.0),
            ]
        );
    }

    #[test]
    fn kiro_context_breakdown_reads_files_from_context_and_session() {
        let breakdown = kiro::parse_context_breakdown(&json!({
            "usagePercentage": 50.0,
            "breakdown": {
                "contextFiles": {"items": [{"name": "main.rs", "tokens": 100, "percent": 5.0}]},
                "sessionFiles": {"items": [{"name": "notes.md", "tokens": 20}]}
            }
        }))
        .expect("a breakdown");
        assert_eq!(breakdown.files.len(), 2);
        assert_eq!(breakdown.files[0].name.as_ref(), "main.rs");
        assert_eq!(breakdown.files[1].tokens, 20);
        assert_eq!(breakdown.files[1].percent, 0.0);
    }

    #[test]
    fn kiro_offered_command_keeps_prompts_and_skills() {
        assert!(kiro::offered_command(None));
        assert!(kiro::offered_command(Some(
            &json!({"kiro": {"type": "prompt"}})
                .as_object()
                .cloned()
                .unwrap_or_default()
        )));
        assert!(kiro::offered_command(Some(
            &json!({"kiro": {"type": "skill"}})
                .as_object()
                .cloned()
                .unwrap_or_default()
        )));
    }

    #[test]
    fn kiro_offered_command_hides_agents_and_modes() {
        for kind in ["custom-agent", "agent", "mode"] {
            let meta = json!({"kiro": {"type": kind}})
                .as_object()
                .cloned()
                .unwrap_or_default();
            assert!(!kiro::offered_command(Some(&meta)), "{kind}");
        }
    }

    #[test]
    fn kiro_consent_is_absent_without_meta() {
        assert_eq!(Consent::from_request_meta(None), None);
        let meta = json!({"other": {}})
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert_eq!(Consent::from_request_meta(Some(&meta)), None);
    }

    #[test]
    fn kiro_consent_reads_fields_and_defaults_persistable() {
        let meta = json!({"kiro": {"consent": {
            "capability": "fs.write",
            "triggeringResource": "/code/a.rs",
            "workspaceRoot": "/code"
        }}})
        .as_object()
        .cloned()
        .unwrap_or_default();
        let consent = Consent::from_request_meta(Some(&meta)).expect("consent");
        assert_eq!(consent.capability.as_deref(), Some("fs.write"));
        assert_eq!(consent.resource.as_deref(), Some("/code/a.rs"));
        assert_eq!(consent.workspace_root.as_deref(), Some("/code"));
        assert!(consent.persistable);
    }

    #[test]
    fn kiro_consent_prefers_resource_over_triggering_resource() {
        let meta = json!({"kiro": {"consent": {
            "resource": "direct",
            "triggeringResource": "fallback",
            "persistableConsent": false
        }}})
        .as_object()
        .cloned()
        .unwrap_or_default();
        let consent = Consent::from_request_meta(Some(&meta)).expect("consent");
        assert_eq!(consent.resource.as_deref(), Some("direct"));
        assert!(!consent.persistable);
    }

    #[test]
    fn kiro_consent_response_meta_for_allowed_once_uses_invocation_scope() {
        let consent = Consent {
            capability: Some("fs.write".into()),
            resource: Some("/a.rs".into()),
            workspace_root: Some("/code".into()),
            persistable: true,
        };
        let meta = consent.response_meta(
            agent_client_protocol_schema::v1::PermissionOptionKind::AllowOnce,
            ConsentScope::User,
        );
        let value = serde_json::Value::Object(meta);
        assert_eq!(
            value,
            json!({"kiro": {"consent": {
                "capability": "fs.write",
                "scope": "invocation",
                "resource": "/a.rs",
                "workspaceRoot": "/code"
            }}})
        );
    }

    #[test]
    fn kiro_consent_response_meta_for_allow_always_uses_scope() {
        let consent = Consent {
            capability: Some("fs.write".into()),
            resource: None,
            workspace_root: None,
            persistable: true,
        };
        let meta = consent.response_meta(
            agent_client_protocol_schema::v1::PermissionOptionKind::AllowAlways,
            ConsentScope::Workspace,
        );
        let value = serde_json::Value::Object(meta);
        assert_eq!(
            value,
            json!({"kiro": {"consent": {"capability": "fs.write", "scope": "workspace"}}})
        );
    }

    #[test]
    fn kiro_consent_response_meta_for_reject_always_uses_scope() {
        let consent = Consent {
            capability: None,
            resource: Some("/a.rs".into()),
            workspace_root: None,
            persistable: true,
        };
        let meta = consent.response_meta(
            agent_client_protocol_schema::v1::PermissionOptionKind::RejectAlways,
            ConsentScope::Session,
        );
        let value = serde_json::Value::Object(meta);
        assert_eq!(
            value,
            json!({"kiro": {"consent": {"scope": "session", "resource": "/a.rs"}}})
        );
    }
}
