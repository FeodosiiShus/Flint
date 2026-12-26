//! omp's controls beside the composer: its builtin commands as a menu, the
//! model roles and task agents its terminal's `/model` and `/agents` edit,
//! and the moves only its terminal makes (`/fork`, and going on in the
//! terminal for `/tree`, `/branch`, `/settings` and the rest).

use std::rc::Rc;

use gpui::{AnyElement, Focusable as _, WeakEntity};
use picker::Picker;
use ui::{
    ButtonLike, CloseButton, CloseButtonSize, ContextMenu, GLASS_RADIUS_MEDIUM, PopoverMenu,
    Switch, ToggleState, Tooltip, prelude::*,
};

use super::{
    composer::{ComposerArea, ComposerDraft},
    model_picker::{ModelButtonLabel, ModelPickerDelegate, model_button_label},
    named,
};
use crate::{
    composer_card,
    harness::Harness,
    thread::{
        AgentThread, OptionCategory, ThreadOption,
        omp::{
            AgentSource, MODELS_COMMAND, ROLE_THINKING_LEVELS, ROLES, SESSION_ACTIONS,
            extension::TreeEntryKind, follows_default, split_thinking,
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OmpTab {
    Roles,
    Agents,
    Tree,
    Extensions,
}

impl OmpTab {
    fn label(self) -> &'static str {
        match self {
            OmpTab::Roles => "Model roles",
            OmpTab::Agents => "Task agents",
            OmpTab::Tree => "Session tree",
            OmpTab::Extensions => "Extensions",
        }
    }
}

impl ComposerArea {
    pub(super) fn open_omp_tab(&mut self, tab: OmpTab, cx: &mut Context<Self>) {
        self.omp_tab = Some(tab);
        if tab == OmpTab::Extensions {
            self.thread
                .update(cx, |thread, cx| thread.refresh_omp_extensions(cx));
            cx.notify();
            return;
        }
        if tab == OmpTab::Tree {
            let refresh = {
                let thread = self.thread.read(cx);
                thread.status == crate::thread::ThreadStatus::Idle && thread.has_flint_extension()
            };
            if refresh {
                self.thread
                    .update(cx, |thread, cx| thread.refresh_omp_tree(cx));
            }
            cx.notify();
            return;
        }
        self.thread
            .update(cx, |thread, cx| thread.refresh_omp_config(cx));
        cx.notify();
    }

    pub(super) fn take_omp_extension_output(
        &mut self,
        thread: &gpui::Entity<AgentThread>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let (open_tree, composer_text) = thread.read_with(cx, |thread, _| {
            (
                thread.omp.extension.open_tree,
                thread.omp.extension.composer_text.clone(),
            )
        });
        if !open_tree && composer_text.is_none() {
            return;
        }
        let thread = thread.downgrade();
        cx.defer_in(window, move |this, window, cx| {
            let Some((open_tree, composer_text)) = thread
                .update(cx, |thread, _| {
                    (
                        std::mem::take(&mut thread.omp.extension.open_tree),
                        thread.omp.extension.composer_text.take(),
                    )
                })
                .ok()
            else {
                return;
            };
            if open_tree {
                this.omp_tab = Some(OmpTab::Tree);
            }
            if let Some(text) = composer_text {
                let mut draft = this.draft(cx);
                draft.append(ComposerDraft::new(text, Vec::new()));
                this.restore_draft(draft, window, cx);
                window.focus(&this.composer.focus_handle(cx), cx);
            }
            if open_tree {
                cx.notify();
            }
        });
    }

    pub(super) fn render_omp_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.harness != Harness::Omp {
            return None;
        }
        let running = thread.status.is_running();
        let weak_thread = self.thread.downgrade();
        let view = cx.entity().downgrade();
        let menu = PopoverMenu::new("omp-menu")
            .menu(move |window, cx| {
                let weak_thread = weak_thread.clone();
                let view = view.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for tab in [
                        OmpTab::Roles,
                        OmpTab::Agents,
                        OmpTab::Tree,
                        OmpTab::Extensions,
                    ] {
                        let view = view.clone();
                        menu = menu.entry(tab.label(), None, move |_, cx| {
                            view.update(cx, |view, cx| view.open_omp_tab(tab, cx)).ok();
                        });
                    }
                    for (group, actions) in SESSION_ACTIONS {
                        menu = menu.separator().header(*group);
                        for action in *actions {
                            let weak_thread = weak_thread.clone();
                            let view = view.clone();
                            let command = action.command;
                            menu = menu.entry(action.label, None, move |window, cx| {
                                if command == MODELS_COMMAND {
                                    view.update(cx, |view, cx| view.open_model_hub(window, cx))
                                        .ok();
                                } else {
                                    weak_thread
                                        .update(cx, |thread, cx| {
                                            thread.run_omp_command(command, cx)
                                        })
                                        .ok();
                                }
                            });
                        }
                    }
                    menu = menu.separator().header("Session");
                    let fork_thread = weak_thread.clone();
                    menu = menu.entry("Fork into a copy", None, move |_, cx| {
                        fork_thread
                            .update(cx, |thread, cx| thread.fork_session(cx))
                            .ok();
                    });
                    menu.entry(
                        "Continue in omp's terminal (tree, branch, settings…)",
                        None,
                        move |_, cx| continue_in_terminal(&weak_thread, cx),
                    )
                }))
            })
            .trigger_with_tooltip(
                IconButton::new("omp-menu-trigger", IconName::Ellipsis)
                    .icon_size(IconSize::Small)
                    .disabled(running),
                Tooltip::text("omp: commands, model roles, agents and sessions"),
            )
            .anchor(gpui::Anchor::BottomLeft);
        Some(named("omp-menu", menu).into_any_element())
    }

    /// While the session goes on in omp's terminal, the way back; and the
    /// way there after a command only the terminal runs.
    pub(super) fn render_omp_status(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (message, name, button) =
            if thread.omp.in_terminal {
                (
                    SharedString::from("This session goes on in omp's terminal."),
                    "omp-pick-up",
                    Button::new("omp-pick-up", "Pick it up here").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.thread
                                .update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
                        },
                    )),
                )
            } else if let Some(command) = thread.omp.wants_terminal.clone() {
                (
                    SharedString::from(format!("/{command} runs in omp's own terminal.")),
                    "omp-open-terminal",
                    Button::new("omp-open-terminal", "Open omp's terminal").on_click(cx.listener(
                        |this, _, _, cx| continue_in_terminal(&this.thread.downgrade(), cx),
                    )),
                )
            } else {
                return None;
            };
        Some(
            composer_card(cx)
                .flex_row()
                .items_center()
                .rounded(GLASS_RADIUS_MEDIUM)
                .gap_2()
                .px_2()
                .py_1()
                .child(
                    Icon::new(IconName::Terminal)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(message)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(div().flex_1())
                .child(named(
                    name,
                    button.style(ButtonStyle::Filled).size(ButtonSize::Compact),
                ))
                .into_any_element(),
        )
    }

    pub(super) fn render_omp_panel(
        &self,
        tab: OmpTab,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.harness != Harness::Omp {
            return None;
        }
        let tabs = [
            OmpTab::Roles,
            OmpTab::Agents,
            OmpTab::Tree,
            OmpTab::Extensions,
        ]
        .into_iter()
        .map(|each| {
            named(
                format!("omp-tab-{}", each.label()),
                Button::new(
                    SharedString::from(format!("omp-tab-{}", each.label())),
                    each.label(),
                )
                .style(ButtonStyle::Subtle)
                .size(ButtonSize::Compact)
                .toggle_state(each == tab)
                .on_click(cx.listener(move |this, _, _, cx| this.open_omp_tab(each, cx))),
            )
        })
        .collect::<Vec<_>>();
        let notice = if thread.omp.loading && thread.omp.config.is_none() {
            self.harness_panel_loading
                .placeholder_visible()
                .then(|| Label::new("Reading omp's settings…").color(Color::Muted))
        } else {
            thread
                .omp
                .error
                .clone()
                .map(|error| Label::new(error).color(Color::Error))
        };
        let model_option = thread.option(OptionCategory::Model).cloned();
        let body = match tab {
            OmpTab::Roles => self.render_roles(model_option, cx),
            OmpTab::Agents => self.render_agents(model_option, cx),
            OmpTab::Tree => self.render_tree(cx),
            OmpTab::Extensions => self.render_extensions(cx),
        };
        Some(
            crate::floating_card(cx)
                .id("omp-panel")
                .min_h_0()
                .p_2()
                .gap_2()
                .child(
                    h_flex()
                        .flex_none()
                        .gap_0p5()
                        .child(h_flex().flex_1().gap_0p5().children(tabs))
                        .child(named(
                            "omp-panel-refresh",
                            IconButton::new("omp-panel-refresh", IconName::RotateCw)
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text("Read omp's settings again"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.thread.update(cx, |thread, cx| {
                                        if tab == OmpTab::Extensions {
                                            thread.refresh_omp_extensions(cx)
                                        } else if tab == OmpTab::Tree {
                                            thread.refresh_omp_tree(cx)
                                        } else {
                                            thread.refresh_omp_config(cx)
                                        }
                                    });
                                })),
                        ))
                        .child(named(
                            "omp-panel-close",
                            CloseButton::new("omp-panel-close", CloseButtonSize::Header)
                                .aria_label("Close the omp panel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.omp_tab = None;
                                    cx.notify();
                                })),
                        )),
                )
                .children(notice.map(|notice| notice.size(LabelSize::Small)))
                .child(
                    v_flex()
                        .id("omp-panel-body")
                        .debug_selector(|| "omp-panel-body".into())
                        .max_h(rems(20.))
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.harness_panel_scroll)
                        .gap_1()
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_roles(
        &self,
        model_option: Option<ThreadOption>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(config) = thread.omp.config.clone() else {
            return div().into_any_element();
        };
        let weak_thread = self.thread.downgrade();
        let rows = ROLES.iter().map(|role| {
            let value = config.role(role.id).map(ToOwned::to_owned);
            let (model, level) = value
                .as_deref()
                .map(split_thinking)
                .map_or((None, None), |(model, level)| {
                    (Some(model.to_string()), level)
                });
            let follows_main = model.as_deref().is_some_and(follows_default);
            let model_label = match (&model, &model_option) {
                (Some(_), _) if follows_main => ModelButtonLabel {
                    name: "Same as the main model".into(),
                    provider: None,
                },
                (Some(model), Some(option)) => model_button_label(&option.choices, model),
                (Some(model), None) => ModelButtonLabel {
                    name: model.clone().into(),
                    provider: None,
                },
                (None, _) if role.id == "default" => ModelButtonLabel {
                    name: "Session model".into(),
                    provider: None,
                },
                (None, _) => ModelButtonLabel {
                    name: "Not set".into(),
                    provider: None,
                },
            };
            let picker = match (&model_option, role.chat) {
                (Some(option), true) => {
                    let level = level.map(ToOwned::to_owned);
                    model_button(
                        SharedString::from(format!("omp-role-{}", role.id)),
                        model_label,
                        option.clone(),
                        model.clone().unwrap_or_default().into(),
                        {
                            let weak_thread = weak_thread.clone();
                            let role = role.id;
                            Rc::new(move |picked: SharedString, _, cx: &mut App| {
                                let value = match &level {
                                    Some(level) => format!("{picked}:{level}"),
                                    None => picked.to_string(),
                                };
                                weak_thread
                                    .update(cx, |thread, cx| {
                                        thread.set_model_role(role, Some(value), cx)
                                    })
                                    .ok();
                            })
                        },
                    )
                }
                // Image, speech and search models are not in the session's
                // list; omp's terminal or `omp config` sets them.
                _ => Label::new(model_label.name)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            };
            let thinking = (role.chat && model.is_some()).then(|| {
                let weak_thread = weak_thread.clone();
                let model = model.clone().unwrap_or_default();
                let role = role.id;
                let current: SharedString = level.unwrap_or("default").to_string().into();
                let menu =
                    PopoverMenu::new(SharedString::from(format!("omp-role-thinking-{role}")))
                        .menu(move |window, cx| {
                            let weak_thread = weak_thread.clone();
                            let model = model.clone();
                            Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                                for level in std::iter::once("default")
                                    .chain(ROLE_THINKING_LEVELS.iter().copied())
                                {
                                    let weak_thread = weak_thread.clone();
                                    // The alias alone says nothing that an unset role doesn't.
                                    let value = if level != "default" {
                                        Some(format!("{model}:{level}"))
                                    } else {
                                        (!follows_default(&model)).then(|| model.clone())
                                    };
                                    menu = menu.entry(level, None, move |_, cx| {
                                        let value = value.clone();
                                        weak_thread
                                            .update(cx, |thread, cx| {
                                                thread.set_model_role(role, value, cx)
                                            })
                                            .ok();
                                    });
                                }
                                menu
                            }))
                        })
                        .trigger_with_tooltip(
                            Button::new(
                                SharedString::from(format!("omp-role-level-{role}")),
                                current,
                            )
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .label_size(LabelSize::Small),
                            Tooltip::text("Thinking level for this role"),
                        );
                named(format!("omp-role-level-{role}"), menu)
            });
            let clear = value.is_some().then(|| {
                let weak_thread = weak_thread.clone();
                let role = role.id;
                named(
                    format!("omp-role-clear-{role}"),
                    IconButton::new(
                        SharedString::from(format!("omp-role-clear-{role}")),
                        IconName::Eraser,
                    )
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text("Clear: use omp's fallback for this role"))
                    .on_click(move |_, _, cx| {
                        weak_thread
                            .update(cx, |thread, cx| thread.set_model_role(role, None, cx))
                            .ok();
                    }),
                )
            });
            h_flex()
                .gap_2()
                .child(
                    div()
                        .w(rems(8.))
                        .flex_none()
                        .child(Label::new(role.name))
                        .child(
                            Label::new(format!("@{}", role.id))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .child(picker)
                        .when(follows_main, |this| {
                            let id = role.id;
                            this.debug_selector(move || format!("omp-role-{id}-follows-main"))
                        }),
                )
                .children(thinking)
                .children(clear)
        });
        v_flex()
            .gap_1()
            .child(
                Label::new(
                    "Saved to omp's settings. Subagents pick a change up when they start; the default role also switches this session.",
                )
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .children(rows)
            .into_any_element()
    }

    fn render_tree(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        if !thread.has_flint_extension() {
            return Label::new(
                "The session tree needs Flint's omp extension, which omp did not load.",
            )
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element();
        }
        let extension = &thread.omp.extension;
        let colors = cx.theme().colors();
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(error) = extension.tree_error.clone() {
            rows.push(
                div()
                    .debug_selector(|| "omp-tree-error".into())
                    .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                    .into_any_element(),
            );
        }
        // A tree that is read again stays where it is until there is another one.
        if extension.tree.is_none() && self.harness_panel_loading.placeholder_visible() {
            rows.push(
                Label::new("Reading omp's session tree…")
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            );
        }
        if let Some(tree) = &extension.tree {
            if tree.entries.is_empty() {
                rows.push(
                    Label::new("The session tree is empty.")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                );
            }
            for (index, entry) in tree.entries.iter().enumerate() {
                let id = entry.id.clone();
                let weak_thread = self.thread.downgrade();
                let label = entry
                    .label
                    .clone()
                    .filter(|label| !label.trim().is_empty())
                    .or_else(|| (!entry.text.trim().is_empty()).then(|| entry.text.clone()))
                    .unwrap_or_else(|| {
                        match entry.kind {
                            TreeEntryKind::User => "User message",
                            TreeEntryKind::Assistant => "Assistant message",
                            TreeEntryKind::BranchSummary => "Branch summary",
                            TreeEntryKind::Compaction => "Compaction",
                        }
                        .into()
                    });
                let (icon, icon_color) = match entry.kind {
                    TreeEntryKind::User => (IconName::UserGroup, Color::Muted),
                    TreeEntryKind::Assistant => (IconName::Sparkle, Color::Muted),
                    TreeEntryKind::BranchSummary => (IconName::GitBranch, Color::Muted),
                    TreeEntryKind::Compaction => (IconName::Compact, Color::Muted),
                };
                let is_current = tree.leaf_id.as_ref() == Some(&entry.id);
                rows.push(
                    h_flex()
                        .id(("omp-tree-entry", index))
                        .debug_selector(move || format!("omp-tree-entry-{index}"))
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .items_start()
                        .pl(px(8. + entry.depth.min(16) as f32 * 12.))
                        .pr_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.element_hover.opacity(0.5)))
                        .when(entry.on_path, |row| {
                            row.bg(colors.element_selected.opacity(0.3))
                        })
                        .child(Icon::new(icon).size(IconSize::XSmall).color(icon_color))
                        .child(
                            Label::new(label)
                                .flex_1()
                                .size(LabelSize::Small)
                                .color(if entry.on_path {
                                    Color::Default
                                } else {
                                    Color::Muted
                                })
                                .truncate(),
                        )
                        .when(is_current, |row| {
                            row.child(
                                Label::new("current")
                                    .size(LabelSize::Small)
                                    .color(Color::Accent),
                            )
                        })
                        .on_click(move |_, _, cx| {
                            weak_thread
                                .update(cx, |thread, cx| {
                                    thread.navigate_omp_tree(id.clone(), false, cx)
                                })
                                .ok();
                        })
                        .into_any_element(),
                );
            }
        } else if !extension.tree_loading {
            rows.push(
                Label::new("No session tree yet.")
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            );
        }
        v_flex().gap_0p5().children(rows).into_any_element()
    }

    fn render_agents(
        &self,
        model_option: Option<ThreadOption>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(config) = thread.omp.config.clone() else {
            return div().into_any_element();
        };
        let weak_thread = self.thread.downgrade();
        if config.agents.is_empty() {
            return Label::new("omp lists no task agents.")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element();
        }
        let rows = config.agents.iter().enumerate().map(|(index, agent)| {
            let name = agent.name.clone();
            let enabled = !config
                .disabled_agents
                .iter()
                .any(|disabled| disabled.as_str() == name.as_ref());
            let runs_on = config
                .agent_model(agent)
                .unwrap_or_else(|| "the session's model".to_string());
            let asked = agent
                .models
                .first()
                .map(ToString::to_string)
                .unwrap_or_else(|| "session model".to_string());
            let source = match agent.source {
                AgentSource::Bundled => "bundled",
                AgentSource::User => "yours",
                AgentSource::Project => "project",
            };
            let override_value = config.agent_override(&name).map(ToOwned::to_owned);
            let picker = model_option.clone().map(|option| {
                let weak_thread = weak_thread.clone();
                let agent_name = name.to_string();
                let label = override_value.as_deref().map_or_else(
                    || ModelButtonLabel {
                        name: "Override…".into(),
                        provider: None,
                    },
                    |value| model_button_label(&option.choices, value),
                );
                model_button(
                    SharedString::from(format!("omp-agent-{index}")),
                    label,
                    option,
                    override_value.clone().unwrap_or_default().into(),
                    Rc::new(move |picked: SharedString, _, cx: &mut App| {
                        let agent_name = agent_name.clone();
                        weak_thread
                            .update(cx, |thread, cx| {
                                thread.set_agent_model(&agent_name, Some(picked.to_string()), cx)
                            })
                            .ok();
                    }),
                )
            });
            let clear = override_value.is_some().then(|| {
                let weak_thread = weak_thread.clone();
                let agent_name = name.to_string();
                named(
                    format!("omp-agent-clear-{index}"),
                    IconButton::new(
                        SharedString::from(format!("omp-agent-clear-{index}")),
                        IconName::Eraser,
                    )
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text("Clear the override"))
                    .on_click(move |_, _, cx| {
                        weak_thread
                            .update(cx, |thread, cx| {
                                thread.set_agent_model(&agent_name, None, cx)
                            })
                            .ok();
                    }),
                )
            });
            let toggle = {
                let weak_thread = weak_thread.clone();
                let agent_name = name.to_string();
                named(
                    format!("omp-agent-enabled-{index}"),
                    Switch::new(
                        SharedString::from(format!("omp-agent-enabled-{index}")),
                        if enabled {
                            ToggleState::Selected
                        } else {
                            ToggleState::Unselected
                        },
                    )
                    .on_click(move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        weak_thread
                            .update(cx, |thread, cx| {
                                thread.set_agent_enabled(&agent_name, enabled, cx)
                            })
                            .ok();
                    }),
                )
            };
            v_flex()
                .gap_0p5()
                .py_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(toggle)
                        .child(Label::new(name))
                        .child(
                            Label::new(source)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                        .child(div().flex_1())
                        .children(picker)
                        .children(clear),
                )
                .child(
                    Label::new(format!(
                        "Asks for {asked}{} · runs on {runs_on}",
                        agent
                            .thinking
                            .as_ref()
                            .map(|thinking| format!(", thinking {thinking}"))
                            .unwrap_or_default()
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .when_some(agent.description.clone(), |this, description| {
                    this.child(
                        Label::new(description)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                })
        });
        v_flex().gap_1().children(rows).into_any_element()
    }
}

impl ComposerArea {
    fn render_extensions(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(extensions) = self.thread.read(cx).omp.extensions.clone() else {
            return Label::new("Listing omp's extensions…")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element();
        };
        let mut providers: Vec<(SharedString, SharedString)> = Vec::new();
        for extension in &extensions {
            if !providers
                .iter()
                .any(|(provider, _)| *provider == extension.provider)
            {
                providers.push((extension.provider.clone(), extension.provider_name.clone()));
            }
        }
        let weak_thread = self.thread.downgrade();
        let groups = providers
            .into_iter()
            .enumerate()
            .map(|(index, (provider, name))| {
                let items = extensions
                    .iter()
                    .filter(|extension| extension.provider == provider)
                    .collect::<Vec<_>>();
                let enabled = items.iter().any(|extension| extension.state != "disabled");
                let toggle = {
                    let weak_thread = weak_thread.clone();
                    let provider = provider.to_string();
                    named(
                        format!("omp-provider-{index}"),
                        Switch::new(
                            SharedString::from(format!("omp-provider-{index}")),
                            if enabled {
                                ToggleState::Selected
                            } else {
                                ToggleState::Unselected
                            },
                        )
                        .on_click(move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            weak_thread
                                .update(cx, |thread, cx| {
                                    thread.toggle_omp_provider(&provider, enabled, cx)
                                })
                                .ok();
                        }),
                    )
                };
                v_flex()
                    .gap_0p5()
                    .py_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(toggle)
                            .child(Label::new(name))
                            .child(
                                Label::new(format!("{}", items.len()))
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            ),
                    )
                    .children(items.into_iter().map(|extension| {
                        h_flex()
                            .pl_8()
                            .gap_2()
                            .child(
                                Label::new(extension.kind.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(extension.name.clone())
                                    .size(LabelSize::Small)
                                    .color(if extension.state == "active" {
                                        Color::Default
                                    } else {
                                        Color::Muted
                                    }),
                            )
                            .when(extension.state != "active", |this| {
                                this.child(
                                    Label::new(extension.state.clone())
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                )
                            })
                            .when_some(extension.description.clone(), |this, description| {
                                this.child(
                                    Label::new(description)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                            })
                    }))
            });
        v_flex().gap_1().children(groups).into_any_element()
    }
}

fn model_button(
    id: SharedString,
    label: ModelButtonLabel,
    option: ThreadOption,
    current: SharedString,
    on_pick: super::model_picker::OnPick,
) -> AnyElement {
    let ModelButtonLabel { name, provider } = label;
    let provider_selector = format!("{id}-provider");
    let aria_label = name.clone();
    let trigger = ButtonLike::new(SharedString::from(format!("{id}-trigger")))
        .style(ButtonStyle::Subtle)
        .size(ButtonSize::Compact)
        .aria_label(aria_label)
        .child(
            h_flex()
                .min_w_0()
                .overflow_hidden()
                .gap_1()
                .child(Label::new(name).size(LabelSize::Small).truncate())
                .when_some(provider, move |this, provider| {
                    this.child(
                        div().debug_selector(move || provider_selector).child(
                            Label::new(provider)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                })
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
        );
    let menu = PopoverMenu::new(id.clone())
        .menu(move |window, cx| {
            let delegate = ModelPickerDelegate::picking(&option, current.clone(), on_pick.clone());
            Some(cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(rems(26.))
                    .max_height(rems(24.))
            }))
        })
        .trigger(trigger)
        .anchor(gpui::Anchor::BottomLeft);
    named(id.to_string(), menu)
        .flex_shrink(1.)
        .min_w_0()
        .into_any_element()
}

/// Hands the session to omp's terminal and opens it there.
fn continue_in_terminal(thread: &WeakEntity<AgentThread>, cx: &mut App) {
    let opening = thread
        .update(cx, |thread, cx| {
            let cli = thread.omp.cli.clone()?;
            let command_line = thread.continue_in_terminal(cx)?;
            Some(cli.open_terminal(thread.directory.clone(), command_line))
        })
        .ok()
        .flatten();
    let Some(opening) = opening else {
        return;
    };
    let opened = cx.background_spawn(opening);
    let thread = thread.clone();
    cx.spawn(async move |cx| {
        if let Err(error) = opened.await {
            thread
                .update(cx, |thread, cx| {
                    thread.push_notice(format!("Could not open omp's terminal: {error:#}"), true);
                    cx.notify();
                })
                .ok();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests;
