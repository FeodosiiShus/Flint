//! What Kiro's terminal shows with `/context`, `/mcp`, `/tools`, `/hooks`,
//! `/prompts`, `/knowledge` and `/rewind`, as one panel over the composer,
//! and the consent scope of its permission prompts.

use gpui::{AnyElement, App, Context, Focusable as _, SharedString, Window};
use serde_json::json;
use ui::{
    CloseButton, CloseButtonSize, Indicator, ProgressBar, Switch, ToggleState, Tooltip, prelude::*,
};

use super::ThreadView;
use crate::{
    harness::Harness,
    thread::{
        PendingPermission, ThreadEntry,
        kiro::{self, ConsentScope, KiroTab, McpState},
    },
};

/// How much of a user message a rewind row shows.
const REWIND_PREVIEW_CHARS: usize = 120;

impl ThreadView {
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
        match workspace::AppState::try_global(cx) {
            Some(app_state) => {
                workspace::open_paths(&files, app_state, workspace::OpenOptions::default(), cx)
                    .detach_and_log_err(cx)
            }
            None => log::error!("no app state to open {} files", files.len()),
        }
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
    fn prefill_composer(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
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
                                    .size(LabelSize::XSmall)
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
        .child(Label::new(text).size(LabelSize::XSmall).color(Color::Muted))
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

    #[test]
    fn the_consent_scope_cycles_through_session_workspace_and_user() {
        assert_eq!(next_scope(ConsentScope::Session), ConsentScope::Workspace);
        assert_eq!(next_scope(ConsentScope::Workspace), ConsentScope::User);
        assert_eq!(next_scope(ConsentScope::User), ConsentScope::Session);
    }
}
