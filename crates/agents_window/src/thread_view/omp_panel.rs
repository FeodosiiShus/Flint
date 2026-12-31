//! omp's controls beside the composer: its builtin commands as a menu, the
//! model roles and task agents its terminal's `/model` and `/agents` edit,
//! and the moves only its terminal makes (`/fork`, and going on in the
//! terminal for `/tree`, `/branch`, `/settings` and the rest).

use std::rc::Rc;

use gpui::{AnyElement, Focusable as _, WeakEntity};
use picker::{Picker, RelativeHeight, RelativeWidth};
use ui::{
    ButtonLike, CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, DocumentationSide,
    GLASS_RADIUS_SMALL, PopoverMenu, PopoverMenuHandle, SideTab, Spinner, Switch, ToggleState,
    Tooltip, prelude::*,
};
use util::ResultExt as _;

use super::{
    activity_bar::harness_status::{HarnessStatus, HarnessStatusAction},
    composer::{ComposerArea, ComposerDraft},
    model_picker::{ModelButtonLabel, ModelPickerDelegate},
    named,
};
mod sections;

use crate::{
    harness::Harness,
    thread::{
        AgentThread, OptionCategory, ThreadOption,
        omp::{
            MODELS_COMMAND, ROLE_THINKING_LEVELS, ROLES, SESSION_ACTIONS, TaskAgent,
            follows_default, split_thinking,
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

/// The few entries the plus button shows at once; the rest open beside
/// [`MORE_COMMANDS`].
pub(super) fn add_omp_menu_entries(
    mut menu: ContextMenu,
    weak_thread: &WeakEntity<AgentThread>,
    view: &WeakEntity<ComposerArea>,
) -> ContextMenu {
    let models_view = view.clone();
    menu = menu.item(
        ContextMenuEntry::new("Models…")
            .icon(IconName::AiClaude)
            .handler(move |window, cx| {
                models_view
                    .update(cx, |view, cx| view.open_model_hub(window, cx))
                    .log_err();
            }),
    );
    for (tab, icon) in [
        (OmpTab::Agents, IconName::UserGroup),
        (OmpTab::Tree, IconName::GitBranch),
    ] {
        let view = view.clone();
        menu = menu.item(
            ContextMenuEntry::new(tab.label())
                .icon(icon)
                .handler(move |_, cx| {
                    view.update(cx, |view, cx| view.open_omp_tab(tab, cx))
                        .log_err();
                }),
        );
    }
    let weak_thread = weak_thread.clone();
    let view = view.clone();
    menu.submenu_with_icon(
        "More omp commands",
        IconName::Ellipsis,
        move |menu, _, _| add_more_omp_entries(menu, &weak_thread, &view),
    )
}

fn add_more_omp_entries(
    mut menu: ContextMenu,
    weak_thread: &WeakEntity<AgentThread>,
    view: &WeakEntity<ComposerArea>,
) -> ContextMenu {
    for tab in [OmpTab::Roles, OmpTab::Extensions] {
        let view = view.clone();
        menu = menu.entry(tab.label(), None, move |_, cx| {
            view.update(cx, |view, cx| view.open_omp_tab(tab, cx))
                .log_err();
        });
    }
    for (group, actions) in SESSION_ACTIONS {
        menu = menu.separator().header(*group);
        for action in *actions {
            let command = action.command;
            if command == MODELS_COMMAND {
                continue;
            }
            let weak_thread = weak_thread.clone();
            menu = menu.entry(action.label, None, move |_, cx| {
                weak_thread
                    .update(cx, |thread, cx| thread.run_omp_command(command, cx))
                    .log_err();
            });
        }
    }
    menu = menu.separator().header("Session");
    let fork_thread = weak_thread.clone();
    menu = menu.entry("Fork into a copy", None, move |_, cx| {
        fork_thread
            .update(cx, |thread, cx| thread.fork_session(cx))
            .log_err();
    });
    let terminal_thread = weak_thread.clone();
    menu.item(
        ContextMenuEntry::new("Continue in omp's terminal…")
            .documentation_aside(DocumentationSide::Right, |_| {
                Label::new("Tree, branch, settings").into_any_element()
            })
            .handler(move |_, cx| continue_in_terminal(&terminal_thread, cx)),
    )
}

impl ComposerArea {
    pub(super) fn open_omp_tab(&mut self, tab: OmpTab, cx: &mut Context<Self>) {
        self.panel_opening();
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
                this.panel_opening();
                this.omp_tab = Some(OmpTab::Tree);
            }
            if let Some(text) = composer_text {
                let mut draft = this.draft(cx);
                draft.append(ComposerDraft::new(text, Vec::new()));
                this.restore_draft(draft, window, cx);
                if this.omp_tab.is_some() || this.kiro_tab.is_some() {
                    this.close_panel(window, cx);
                } else {
                    window.focus(&this.composer.focus_handle(cx), cx);
                }
            }
            if open_tree {
                cx.notify();
            }
        });
    }

    /// While the session goes on in omp's terminal, the way back; and the
    /// way there after a command only the terminal runs.
    pub(super) fn render_omp_status(&self, cx: &Context<Self>) -> Option<HarnessStatus> {
        let thread = self.thread.read(cx);
        if thread.omp.in_terminal {
            let weak = self.thread.downgrade();
            return Some(HarnessStatus {
                text: SharedString::new_static("This session goes on in omp's terminal."),
                working: false,
                action: Some(HarnessStatusAction {
                    id: "omp-pick-up",
                    label: "Pick it up here".into(),
                    on_click: Box::new(move |_, cx| {
                        weak.update(cx, |thread, cx| thread.pick_up_from_terminal(cx))
                            .log_err();
                    }),
                }),
            });
        }
        let command = thread.omp.wants_terminal.clone()?;
        let weak = self.thread.downgrade();
        Some(HarnessStatus {
            text: SharedString::from(format!("/{command} runs in omp's own terminal.")),
            working: false,
            action: Some(HarnessStatusAction {
                id: "omp-open-terminal",
                label: "Open omp's terminal".into(),
                on_click: Box::new(move |_, cx| continue_in_terminal(&weak, cx)),
            }),
        })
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
            let selector = format!("omp-tab-{}", each.label());
            SideTab::new(selector.clone(), each.label())
                .toggle_state(each == tab)
                .debug_selector(move || selector)
                .on_click(cx.listener(move |this, _, _, cx| this.open_omp_tab(each, cx)))
        })
        .collect::<Vec<_>>();
        let notice = if thread.omp.loading && thread.omp.config.is_none() {
            self.harness_panel_loading.placeholder_visible().then(|| {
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
                                Spinner::new("omp-panel-loading")
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Label::new("Reading omp's settings…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                    .into_any_element()
            })
        } else {
            thread.omp.error.clone().map(|error| {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .min_h(px(28.))
                    .px(px(8.))
                    .child(
                        Label::new(error)
                            .size(LabelSize::Small)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                    .into_any_element()
            })
        };
        self.panel_scroll_base(if notice.is_some() { 1 } else { 0 });
        let model_option = thread.option(OptionCategory::Model).cloned();
        let body = match tab {
            OmpTab::Roles => self.render_roles(model_option, cx),
            OmpTab::Agents => self.render_agents(model_option, cx),
            OmpTab::Tree => self.render_tree(cx),
            OmpTab::Extensions => self.render_extensions(cx),
        };
        Some(
            self.panel_keys(
                v_flex()
                    .id("omp-panel")
                    .w_full()
                    .min_h_0()
                    .popup_surface(cx)
                    .child(
                        h_flex()
                            .flex_none()
                            .h(px(40.))
                            .px(px(13.))
                            .gap(px(8.))
                            .child(h_flex().flex_1().min_w_0().gap(px(14.)).children(tabs))
                            .child(named(
                                "omp-panel-refresh",
                                IconButton::new("omp-panel-refresh", IconName::RotateCw)
                                    .icon_size(IconSize::Medium)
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_panel(window, cx)
                                    })),
                            )),
                    )
                    .child(
                        v_flex()
                            .id("omp-panel-body")
                            .debug_selector(|| "omp-panel-body".into())
                            .max_h(px(320.))
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.harness_panel_scroll)
                            .px(px(5.))
                            .pb(px(5.))
                            .children(notice)
                            .children(body),
                    )
                    .into_any_element(),
                cx,
            ),
        )
    }

    fn render_roles(
        &self,
        model_option: Option<ThreadOption>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let Some(config) = thread.omp.config.clone() else {
            return Vec::new();
        };
        let weak_thread = self.thread.downgrade();
        let mut rows: Vec<AnyElement> = vec![
            h_flex()
                .w_full()
                .min_w_0()
                .h(px(28.))
                .px(px(8.))
                .child(
                    Label::new(
                        "Saved to omp's settings. Subagents pick a change up when they start; the default role also switches this session.",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
                )
                .into_any_element(),
        ];
        for (role_index, role) in ROLES.iter().enumerate() {
            let row_index = role_index + 1;
            let value = config.role(role.id).map(ToOwned::to_owned);
            let (model, level) = value
                .as_deref()
                .map(split_thinking)
                .map_or((None, None), |(model, level)| {
                    (Some(model.to_string()), level)
                });
            // Image, speech and search models are not in the session's
            // list; omp's terminal or `omp config` sets them.
            let (picker, follows_main, picker_selected) = self.role_picker(
                row_index,
                role.id,
                role.chat,
                model_option.as_ref(),
                model.as_deref(),
                level,
                &weak_thread,
            );
            let thinking_handle: PopoverMenuHandle<ContextMenu> = PopoverMenuHandle::default();
            let thinking = (role.chat && model.is_some()).then(|| {
                let weak_thread = weak_thread.clone();
                let model = model.clone().unwrap_or_default();
                let role = role.id;
                let current: SharedString = level.unwrap_or("default").to_string().into();
                let menu =
                    PopoverMenu::new(SharedString::from(format!("omp-role-thinking-{role}")))
                        .with_handle(thinking_handle.clone())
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
                            .style(ButtonStyle::Ghost)
                            .size(ButtonSize::Default)
                            .label_size(LabelSize::Default)
                            .color(Color::Muted)
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::Small)
                                    .color(Color::Placeholder),
                            ),
                            Tooltip::text("Thinking level for this role"),
                        );
                named(format!("omp-role-level-{role}"), menu)
            });
            let thinking = thinking.map(|thinking| thinking.into_any_element());
            let thinking_selected = if thinking.is_some() {
                self.panel_action_at(row_index, move |_, window, cx| {
                    thinking_handle.show(window, cx)
                })
            } else {
                false
            };
            let (clear, clear_selected) =
                self.role_clear(row_index, role.id, value.is_some(), &weak_thread);
            let selected = picker_selected || thinking_selected || clear_selected;
            let picker = self.panel_control(picker, picker_selected, cx);
            let thinking =
                thinking.map(|thinking| self.panel_control(thinking, thinking_selected, cx));
            let clear = clear.map(|clear| self.panel_control(clear, clear_selected, cx));
            rows.push(self.role_row(
                role.id,
                role.name,
                picker,
                follows_main,
                thinking,
                clear,
                selected,
                cx,
            ));
        }
        rows
    }
}

impl ComposerArea {
    fn render_extensions(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let Some(extensions) = self.thread.read(cx).omp.extensions.clone() else {
            return vec![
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
                                Spinner::new("omp-extensions-spinner")
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Label::new("Listing omp's extensions…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                    .into_any_element(),
            ];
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
                let action_thread = weak_thread.clone();
                let action_provider = provider.to_string();
                let selected = self.panel_action_at(index, move |_, _, cx| {
                    action_thread
                        .update(cx, |thread, cx| {
                            thread.toggle_omp_provider(&action_provider, !enabled, cx)
                        })
                        .ok();
                });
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
                            .when(selected, |row| self.panel_selected_row(row, cx))
                            .child(toggle)
                            .child(Label::new(name))
                            .child(div().flex_1())
                            .child(
                                Label::new(format!("{}", items.len()))
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            ),
                    )
                    .children(items.into_iter().map(|extension| {
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .h(px(24.))
                            .pl(px(42.))
                            .pr(px(8.))
                            .gap(px(8.))
                            .rounded(GLASS_RADIUS_SMALL)
                            .child(
                                div().flex_none().w(px(64.)).child(
                                    Label::new(extension.kind.clone())
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                ),
                            )
                            .child(Label::new(extension.name.clone()).color(
                                if extension.state == "active" {
                                    Color::Default
                                } else {
                                    Color::Muted
                                },
                            ))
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
                                        .color(Color::Placeholder)
                                        .truncate(),
                                )
                            })
                    }))
                    .into_any_element()
            });
        groups.collect()
    }
}

fn eraser_slot(clear: Option<AnyElement>) -> AnyElement {
    h_flex()
        .w(px(16.))
        .h(px(16.))
        .flex_none()
        .justify_center()
        .items_center()
        .children(clear)
        .into_any_element()
}

fn agent_asking_line(agent: &TaskAgent, asked: &str, runs_on: &str) -> String {
    format!(
        "Asks for {asked}{} · runs on {runs_on}",
        agent
            .thinking
            .as_ref()
            .map(|thinking| format!(", thinking {thinking}"))
            .unwrap_or_default()
    )
}

fn model_button(
    id: SharedString,
    label: ModelButtonLabel,
    option: ThreadOption,
    current: SharedString,
    handle: PopoverMenuHandle<Picker<ModelPickerDelegate>>,
    on_pick: super::model_picker::OnPick,
) -> AnyElement {
    let ModelButtonLabel { name, provider } = label;
    let provider_selector = format!("{id}-provider");
    let aria_label = name.clone();
    let trigger = ButtonLike::new(SharedString::from(format!("{id}-trigger")))
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Default)
        .aria_label(aria_label)
        .child(
            h_flex()
                .min_w_0()
                .overflow_hidden()
                .gap(px(4.))
                .child(Label::new(name).size(LabelSize::Default).truncate())
                .when_some(provider, move |this, provider| {
                    this.child(
                        div().debug_selector(move || provider_selector).child(
                            Label::new(provider)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        ),
                    )
                })
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                ),
        );
    let menu = PopoverMenu::new(id.clone())
        .with_handle(handle)
        .menu(move |window, cx| {
            let rejected = cx
                .try_global::<crate::thread::omp::unavailable::RejectedModels>()
                .cloned();
            let delegate = ModelPickerDelegate::over(
                WeakEntity::new_invalid(),
                &option,
                Some(on_pick.clone()),
                current.clone(),
                rejected.as_ref(),
            );
            Some(cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(RelativeWidth::pixels(px(416.)))
                    .max_height(RelativeHeight::pixels(px(448.)))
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
