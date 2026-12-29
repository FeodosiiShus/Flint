use super::super::kiro_panel::muted;
use super::*;
use super::{eraser_slot, model_button};
use crate::thread::omp::{AgentSource, OmpConfig, extension::TreeEntryKind};
use crate::thread_view::model_picker::model_button_label;

impl ComposerArea {
    pub(super) fn render_tree(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        if !thread.has_flint_extension() {
            return vec![muted(
                "The session tree needs Flint's omp extension, which omp did not load.",
            )];
        }
        let extension = &thread.omp.extension;
        let fills = ui::window_fills(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(error) = extension.tree_error.clone() {
            rows.push(
                h_flex()
                    .debug_selector(|| "omp-tree-error".into())
                    .w_full()
                    .min_w_0()
                    .min_h(px(28.))
                    .px(px(8.))
                    .child(
                        Label::new(error)
                            .size(LabelSize::Small)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                    .into_any_element(),
            );
        }
        // A tree that is read again stays where it is until there is another one.
        if extension.tree.is_none() && self.harness_panel_loading.placeholder_visible() {
            rows.push(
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
                                Spinner::new("omp-tree-spinner")
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Label::new("Reading omp's session tree…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                    .into_any_element(),
            );
        }
        if let Some(tree) = &extension.tree {
            if tree.entries.is_empty() {
                rows.push(muted("The session tree is empty."));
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
                let action_thread = weak_thread.clone();
                let action_id = id.clone();
                let row_index = rows.len();
                let selected = self.panel_action_at(row_index, move |_, _, cx| {
                    action_thread
                        .update(cx, |thread, cx| {
                            thread.navigate_omp_tree(action_id.clone(), false, cx)
                        })
                        .ok();
                });
                rows.push(
                    h_flex()
                        .id(("omp-tree-entry", index))
                        .debug_selector(move || format!("omp-tree-entry-{index}"))
                        .w_full()
                        .min_w_0()
                        .h(px(24.))
                        .gap(px(8.))
                        .items_center()
                        .pl(px(8. + entry.depth.min(16) as f32 * 16.))
                        .pr(px(8.))
                        .rounded(GLASS_RADIUS_SMALL)
                        .cursor_pointer()
                        .hover(move |style| style.bg(fills.hover))
                        .when(is_current, |row| row.bg(fills.open))
                        .when(selected, |row| self.panel_selected_row(row, cx))
                        .child(Icon::new(icon).size(IconSize::Medium).color(icon_color))
                        .child(
                            Label::new(label)
                                .flex_1()
                                .color(if entry.on_path {
                                    Color::Custom(ui::strong_text(cx))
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
            rows.push(muted("No session tree yet."));
        }
        rows
    }
}

impl ComposerArea {
    pub(super) fn role_picker(
        &self,
        row_index: usize,
        role: &'static str,
        chat: bool,
        model_option: Option<&ThreadOption>,
        model: Option<&str>,
        level: Option<&str>,
        weak_thread: &WeakEntity<AgentThread>,
    ) -> (AnyElement, bool, bool) {
        let follows_main = model.is_some_and(follows_default);
        let model_label = match (model, model_option) {
            (Some(_), _) if follows_main => ModelButtonLabel {
                name: "Same as the main model".into(),
                provider: None,
            },
            (Some(model), Some(option)) => model_button_label(&option.choices, model),
            (Some(model), None) => ModelButtonLabel {
                name: model.to_string().into(),
                provider: None,
            },
            (None, _) if role == "default" => ModelButtonLabel {
                name: "Session model".into(),
                provider: None,
            },
            (None, _) => ModelButtonLabel {
                name: "Not set".into(),
                provider: None,
            },
        };
        match (model_option, chat) {
            (Some(option), true) => {
                let handle: PopoverMenuHandle<Picker<ModelPickerDelegate>> =
                    PopoverMenuHandle::default();
                let level = level.map(ToOwned::to_owned);
                let picker = model_button(
                    SharedString::from(format!("omp-role-{role}")),
                    model_label,
                    option.clone(),
                    model.unwrap_or_default().to_string().into(),
                    handle.clone(),
                    Rc::new({
                        let weak_thread = weak_thread.clone();
                        move |picked: SharedString, _, cx: &mut App| {
                            let value = match &level {
                                Some(level) => format!("{picked}:{level}"),
                                None => picked.to_string(),
                            };
                            weak_thread
                                .update(cx, |thread, cx| {
                                    thread.set_model_role(role, Some(value), cx)
                                })
                                .ok();
                        }
                    }),
                );
                let selected =
                    self.panel_action_at(row_index, move |_, window, cx| handle.show(window, cx));
                (picker, follows_main, selected)
            }
            _ => (
                Label::new(model_label.name)
                    .color(Color::Muted)
                    .into_any_element(),
                follows_main,
                false,
            ),
        }
    }

    pub(super) fn role_clear(
        &self,
        row_index: usize,
        role: &'static str,
        has_value: bool,
        weak_thread: &WeakEntity<AgentThread>,
    ) -> (Option<AnyElement>, bool) {
        if !has_value {
            return (None, false);
        }
        let action_thread = weak_thread.clone();
        let selected = self.panel_action_at(row_index, move |_, _, cx| {
            action_thread
                .update(cx, |thread, cx| thread.set_model_role(role, None, cx))
                .ok();
        });
        let weak_thread = weak_thread.clone();
        let clear = named(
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
        .into_any_element();
        (Some(clear), selected)
    }

    pub(super) fn render_agents(
        &self,
        model_option: Option<ThreadOption>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let Some(config) = thread.omp.config.clone() else {
            return Vec::new();
        };
        let weak_thread = self.thread.downgrade();
        if config.agents.is_empty() {
            return vec![muted("omp lists no task agents.")];
        }
        config
            .agents
            .iter()
            .enumerate()
            .map(|(index, agent)| {
                self.render_agent_row(
                    index,
                    &config,
                    agent,
                    model_option.as_ref(),
                    &weak_thread,
                    cx,
                )
            })
            .collect()
    }

    fn render_agent_row(
        &self,
        index: usize,
        config: &OmpConfig,
        agent: &TaskAgent,
        model_option: Option<&ThreadOption>,
        weak_thread: &WeakEntity<AgentThread>,
        cx: &Context<Self>,
    ) -> AnyElement {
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
        let (toggle, toggle_selected) =
            self.agent_toggle(index, name.as_ref(), enabled, weak_thread);
        let (picker, picker_selected) = self.agent_picker(
            index,
            name.as_ref(),
            override_value.as_deref(),
            model_option,
            weak_thread,
        );
        let (clear, clear_selected) =
            self.agent_clear(index, name.as_ref(), override_value.is_some(), weak_thread);
        let selected = toggle_selected || picker_selected || clear_selected;
        let toggle = self.panel_control(toggle, toggle_selected, cx);
        let picker = picker.map(|picker| self.panel_control(picker, picker_selected, cx));
        let clear = clear.map(|clear| self.panel_control(clear, clear_selected, cx));
        h_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .px(px(8.))
            .py(px(6.))
            .gap(px(8.))
            .when(selected, |row| self.panel_selected_row(row, cx))
            .child(toggle)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap(px(6.))
                            .child(Label::new(name))
                            .child(
                                Label::new(source)
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            ),
                    )
                    .child(
                        Label::new(agent_asking_line(agent, &asked, &runs_on))
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    )
                    .when_some(agent.description.clone(), |this, description| {
                        this.child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        )
                    }),
            )
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .children(picker)
                    .child(eraser_slot(clear)),
            )
            .into_any_element()
    }

    fn agent_toggle(
        &self,
        index: usize,
        agent_name: &str,
        enabled: bool,
        weak_thread: &WeakEntity<AgentThread>,
    ) -> (AnyElement, bool) {
        let action_thread = weak_thread.clone();
        let action_name = agent_name.to_string();
        let selected = self.panel_action_at(index, move |_, _, cx| {
            action_thread
                .update(cx, |thread, cx| {
                    thread.set_agent_enabled(&action_name, !enabled, cx)
                })
                .ok();
        });
        let weak_thread = weak_thread.clone();
        let agent_name = agent_name.to_string();
        let toggle = named(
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
        .into_any_element();
        (toggle, selected)
    }

    fn agent_picker(
        &self,
        index: usize,
        agent_name: &str,
        override_value: Option<&str>,
        model_option: Option<&ThreadOption>,
        weak_thread: &WeakEntity<AgentThread>,
    ) -> (Option<AnyElement>, bool) {
        let Some(option) = model_option.cloned() else {
            return (None, false);
        };
        let handle: PopoverMenuHandle<Picker<ModelPickerDelegate>> = PopoverMenuHandle::default();
        let label = override_value.map_or_else(
            || ModelButtonLabel {
                name: "Override…".into(),
                provider: None,
            },
            |value| model_button_label(&option.choices, value),
        );
        let action_thread = weak_thread.clone();
        let action_name = agent_name.to_string();
        let picker = model_button(
            SharedString::from(format!("omp-agent-{index}")),
            label,
            option,
            override_value.unwrap_or_default().to_string().into(),
            handle.clone(),
            Rc::new(move |picked: SharedString, _, cx: &mut App| {
                let agent_name = action_name.clone();
                action_thread
                    .update(cx, |thread, cx| {
                        thread.set_agent_model(&agent_name, Some(picked.to_string()), cx)
                    })
                    .ok();
            }),
        );
        let selected = self.panel_action_at(index, move |_, window, cx| handle.show(window, cx));
        (Some(picker), selected)
    }

    fn agent_clear(
        &self,
        index: usize,
        agent_name: &str,
        has_clear: bool,
        weak_thread: &WeakEntity<AgentThread>,
    ) -> (Option<AnyElement>, bool) {
        if !has_clear {
            return (None, false);
        }
        let action_thread = weak_thread.clone();
        let action_name = agent_name.to_string();
        let selected = self.panel_action_at(index, move |_, _, cx| {
            action_thread
                .update(cx, |thread, cx| {
                    thread.set_agent_model(&action_name, None, cx)
                })
                .ok();
        });
        let weak_thread = weak_thread.clone();
        let agent_name = agent_name.to_string();
        let clear = named(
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
        .into_any_element();
        (Some(clear), selected)
    }
}

impl ComposerArea {
    pub(super) fn role_row(
        &self,
        role: &'static str,
        name: &'static str,
        picker: AnyElement,
        follows_main: bool,
        thinking: Option<AnyElement>,
        clear: Option<AnyElement>,
        selected: bool,
        cx: &Context<ComposerArea>,
    ) -> AnyElement {
        let fills = ui::window_fills(cx);
        h_flex()
            .w_full()
            .min_w_0()
            .min_h(px(28.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(GLASS_RADIUS_SMALL)
            .hover(move |style| style.bg(fills.hover))
            .when(selected, |row| self.panel_selected_row(row, cx))
            .child(
                h_flex()
                    .w(px(200.))
                    .flex_none()
                    .gap(px(6.))
                    .child(Label::new(name))
                    .child(
                        Label::new(format!("@{role}"))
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
                        let id = role;
                        this.debug_selector(move || format!("omp-role-{id}-follows-main"))
                    }),
            )
            .children(thinking.map(|thinking| {
                h_flex()
                    .w(px(92.))
                    .flex_none()
                    .justify_end()
                    .child(thinking)
            }))
            .child(eraser_slot(clear))
            .into_any_element()
    }
}
