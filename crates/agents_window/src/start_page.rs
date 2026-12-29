//! The page that starts a session: the agent, the task, the folder and where it works.

mod prompt_field;

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use git_ui_core::worktree_dialog::NewWorktreeRequest;
use gpui::{
    Anchor, ClickEvent, Context, FocusHandle, Focusable, FontWeight, Pixels, Role, SharedString,
    Window, px,
};
use ui::{
    Button, ButtonLike, ButtonSize, ButtonStyle, ContextMenu, ContextMenuEntry, PopoverMenu,
    RoundButton, Tooltip, prelude::*,
};
use util::paths::PathExt as _;

use crate::{
    AgentsWindow, BaseFetch, CheckoutMode, StartEffort, StartSession, composer_card, design,
    folder_name,
    harness::Harness,
    missing_harness_message,
    sidebar::turning_ring,
    start_prompt,
    text_style::{AgentText, text_field},
    thread_view::{
        attachments::{
            Incoming, accept_file_drops, attach_button, attached_images_strip, pick_files,
        },
        composer::{MIN_OPTION_WIDTH, model_trigger, option_trigger_colored},
    },
    usage::{self, UsageState},
};

const START_PAGE_BOTTOM_SPACE: Pixels = px(74.);
const HEADING_GAP: Pixels = px(12.);
const AGENTS_GAP: Pixels = px(8.);
const AGENTS_PADDING: Pixels = px(8.);
const AGENTS_SPACING: Pixels = px(2.);
const AGENT_TAB_HEIGHT: Pixels = px(30.);
const AGENT_TAB_SIDE_PADDING: Pixels = px(12.);
const PLACE_HEIGHT: Pixels = px(28.);
const PLACE_BUTTON_HEIGHT: Pixels = px(24.);
const PLACE_BUTTON_PADDING: Pixels = px(8.);
const PLACE_FREE_MIN_WIDTH: Pixels = px(24.);
const PLACE_LIMITS_GAP: Pixels = px(4.);
const PLACE_FOLDER_SHRINK: f32 = 1.;
const PLACE_CHECKOUT_SHRINK: f32 = 1000.;
const TEXT_SIDE_INSET: Pixels = px(15.);
const TEXT_TOP_INSET: Pixels = px(11.);
const CONTROL_SIDE_INSET: Pixels = px(7.);
const CONTROL_TOP_INSET: Pixels = px(8.);
const CONTROL_BOTTOM_INSET: Pixels = px(7.);
const CONTROL_GAP: Pixels = px(4.);
const MESSAGE_TOP_GAP: Pixels = px(12.);
const MESSAGE_ICON_GAP: Pixels = px(8.);
const WORKTREE_TOP_GAP: Pixels = px(12.);
const WORKTREE_CARD_PADDING: Pixels = px(15.);
const WORKTREE_CARD_GAP: Pixels = px(12.);
const WORKTREE_TITLE_GAP: Pixels = px(8.);

fn quota_color(used_percent: f32, cx: &App) -> Color {
    if used_percent >= 80. {
        Color::Custom(ui::danger_color(cx))
    } else if used_percent >= 50. {
        ui::waiting_color(cx)
    } else {
        Color::Placeholder
    }
}

fn folder_place(folder: &Path) -> SharedString {
    let place = folder
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(folder);
    let compact = place.compact();
    let text = compact.to_string_lossy();
    let trimmed = if text.len() > 1 {
        text.strip_suffix('/').unwrap_or(text.as_ref())
    } else {
        text.as_ref()
    };
    trimmed.to_owned().into()
}

impl AgentsWindow {
    fn render_harness_button(&self, harness: Harness, cx: &mut Context<Self>) -> AnyElement {
        let selected = harness == self.selected_harness;
        let missing = self.harnesses_detected && !self.is_installed(harness);
        let color = if selected {
            Color::Custom(ui::strong_text(cx))
        } else {
            Color::Muted
        };
        let button = ButtonLike::new(SharedString::from(format!("harness-{}", harness.program())))
            .style(ButtonStyle::Ghost)
            .size(ButtonSize::Medium)
            .height(AGENT_TAB_HEIGHT.into())
            .horizontal_padding(AGENT_TAB_SIDE_PADDING, AGENT_TAB_SIDE_PADDING)
            .toggle_state(selected)
            .tab_index(1isize)
            .aria_label(harness.name())
            .when(missing && !selected, |this| this.opacity(0.45))
            .when(missing, |this| {
                this.tooltip(Tooltip::text(format!(
                    "{} is not installed. Install it with: {}",
                    harness.name(),
                    harness.install_hint()
                )))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.select_harness(harness, cx);
                // A pointer leaves the keyboard with the task; Tab keeps it on the agent.
                if matches!(event, ClickEvent::Mouse(_)) {
                    window.focus(&this.prompt_editor.focus_handle(cx), cx);
                }
            }))
            .child(
                h_flex()
                    .gap(design::HARNESS_ICON_GAP)
                    .child(
                        Icon::new(harness.icon())
                            .size(IconSize::Medium)
                            .color(color),
                    )
                    .child(
                        Label::new(harness.name())
                            .size(LabelSize::Default)
                            .color(color),
                    ),
            );
        div()
            .flex()
            .debug_selector(move || format!("harness-pill-{}", harness.program()))
            .child(button)
            .into_any_element()
    }

    fn render_start_model_picker(
        &self,
        is_narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let harness = self.selected_harness;
        let catalog = self.model_catalogs.get(&harness);
        let full_label = self.start_model_label(harness, catalog);
        let name = full_label.strip_prefix("Claude ").unwrap_or(&full_label);
        // A narrow window's card has no room for a long one.
        let limit = if is_narrow { 24 } else { 60 };
        let label = SharedString::from(util::truncate_and_trailoff(name, limit));
        let tooltip = format!("Model: {name}");
        let with_chevron = self.start_effort(harness, cx).is_none();
        let weak_this = cx.weak_entity();
        let builder = Self::start_model_menu_builder(weak_this.clone(), harness);
        let open_weak_this = weak_this;
        let is_refreshing = self.is_model_menu_refreshing.clone();
        div()
            .min_w(MIN_OPTION_WIDTH)
            .flex_shrink(1000.)
            .debug_selector(|| "start-page-model-picker".into())
            .child(
                PopoverMenu::new("start-page-model-menu")
                    .with_handle(self.model_menu.clone())
                    .anchor(Anchor::TopLeft)
                    .on_open(Rc::new(move |_window, cx| {
                        if is_refreshing.get() {
                            return;
                        }
                        let weak_this = open_weak_this.clone();
                        cx.defer(move |cx| {
                            weak_this
                                .update(cx, |this, cx| this.ensure_model_catalog(cx))
                                .ok();
                        });
                    }))
                    .menu(move |window, cx| builder(window, cx))
                    .trigger_with_tooltip(
                        model_trigger("start-page-model-picker-trigger", label, with_chevron)
                            .tab_index(3isize),
                        Tooltip::text(tooltip),
                    ),
            )
    }

    fn render_start_effort_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let harness = self.selected_harness;
        let StartEffort { label, levels } = self.start_effort(harness, cx)?;
        let weak_this = cx.weak_entity();
        let builder = Self::start_effort_menu_builder(
            weak_this.clone(),
            harness,
            levels,
            self.effort_status(harness),
        );
        let is_refreshing = self.is_effort_menu_refreshing.clone();
        Some(
            div()
                .debug_selector(|| "start-page-effort-picker".into())
                .child(
                    PopoverMenu::new("start-page-effort-menu")
                        .with_handle(self.effort_menu.clone())
                        .anchor(Anchor::TopLeft)
                        .on_open(Rc::new(move |_window, cx| {
                            if is_refreshing.get() {
                                return;
                            }
                            let weak_this = weak_this.clone();
                            cx.defer(move |cx| {
                                weak_this
                                    .update(cx, |this, cx| this.ensure_effort_levels(cx))
                                    .ok();
                            });
                        }))
                        .menu(move |window, cx| builder(window, cx))
                        .trigger_with_tooltip(
                            option_trigger_colored(
                                "start-page-effort-picker-trigger",
                                label,
                                design::option_color(Color::Muted, cx),
                            )
                            .tab_index(4isize),
                            Tooltip::text("Effort"),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_folder_chip(&self, is_narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = self
            .selected_folder
            .as_deref()
            .map(folder_name)
            .unwrap_or_else(|| "Choose a folder…".into());
        let full_path: SharedString = self
            .selected_folder
            .as_ref()
            .map(|folder| folder.to_string_lossy().to_string().into())
            .unwrap_or_else(|| SharedString::new_static("The folder the agent works in"));
        let open = self.folder_menu.is_deployed();
        let hovered = self.folder_chip_hovered;
        let text_color = if open {
            Color::Default
        } else {
            Color::Placeholder
        };
        let mut folders = self.folders.clone();
        for folder in self.session_folders(cx) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        let selected = self.selected_folder.clone();
        let this = cx.weak_entity();
        let chip = PopoverMenu::new("agent-folder-menu")
            .with_handle(self.folder_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                ButtonLike::new("agent-folder")
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Default)
                    .shrinkable()
                    .height(PLACE_BUTTON_HEIGHT.into())
                    .horizontal_padding(PLACE_BUTTON_PADDING, PLACE_BUTTON_PADDING)
                    .tab_index(5isize)
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(design::LOCATION_ICON_GAP)
                            .child(
                                Icon::new(IconName::Folder)
                                    .size(IconSize::Medium)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(SharedString::from(util::truncate_and_trailoff(
                                    &label,
                                    if is_narrow { 24 } else { 80 },
                                )))
                                .size(LabelSize::Small)
                                .color(text_color)
                                .truncate(),
                            )
                            .when(open || hovered, |this| {
                                this.child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::Small)
                                        .color(Color::Placeholder),
                                )
                            }),
                    ),
                Tooltip::text(full_path),
            )
            .menu(move |window, cx| {
                let this = this.clone();
                let folders = folders.clone();
                let selected = selected.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for folder in folders {
                        let this = this.clone();
                        let is_selected = selected.as_ref() == Some(&folder);
                        menu = menu.item(
                            ContextMenuEntry::new(folder_name(&folder))
                                .detail(folder_place(&folder))
                                .toggleable(IconPosition::Start, is_selected)
                                .handler(move |_, cx| {
                                    let folder = folder.clone();
                                    this.update(cx, |this, cx| this.select_folder(folder, cx))
                                        .ok();
                                }),
                        );
                    }
                    menu.separator()
                        .entry("Choose Folder…", None, move |_, cx| {
                            this.update(cx, |this, cx| this.pick_folder(cx)).ok();
                        })
                }))
            });
        div()
            .id("agent-folder-chip")
            .debug_selector(|| "agent-folder".into())
            .min_w_0()
            .flex_shrink(PLACE_FOLDER_SHRINK)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.folder_chip_hovered != *hovered {
                    this.folder_chip_hovered = *hovered;
                    cx.notify();
                }
            }))
            .child(chip)
    }

    fn checkout_label(&self) -> SharedString {
        match self.checkout_mode {
            CheckoutMode::Local => match self.checkouts.current_branch() {
                Some(branch) => format!("Local · {branch}").into(),
                None => "Local".into(),
            },
            CheckoutMode::NewWorktree => "New worktree".into(),
            CheckoutMode::ExistingWorktree => self
                .selected_worktree
                .as_ref()
                .and_then(|path| {
                    self.checkouts
                        .worktrees
                        .iter()
                        .find(|worktree| &worktree.path == path)
                })
                .and_then(|worktree| worktree.branch.clone())
                .map(SharedString::from)
                .unwrap_or_else(|| "Worktree".into()),
        }
    }

    fn render_checkout_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.checkout_label();
        let mode = self.checkout_mode;
        let icon = match mode {
            CheckoutMode::Local => IconName::GitBranch,
            CheckoutMode::NewWorktree | CheckoutMode::ExistingWorktree => IconName::GitWorktree,
        };
        let open = self.checkout_menu.is_deployed();
        let hovered = self.checkout_chip_hovered;
        let text_color = if open {
            Color::Default
        } else {
            Color::Placeholder
        };
        let worktrees = self
            .checkouts
            .worktrees
            .iter()
            .filter(|worktree| {
                !self.checkouts.is_current(worktree)
                    && self
                        .selected_folder
                        .as_ref()
                        .is_none_or(|folder| !folder.starts_with(&worktree.path))
            })
            .cloned()
            .collect::<Vec<_>>();
        let selected_worktree = self.selected_worktree.clone();
        let this = cx.weak_entity();
        // The label is cut short when the row has no room for it.
        let tooltip = format!("Where the agent works: {label}");
        let chip = PopoverMenu::new("agent-checkout-menu")
            .with_handle(self.checkout_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                ButtonLike::new("agent-checkout")
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Default)
                    .shrinkable()
                    .height(PLACE_BUTTON_HEIGHT.into())
                    .horizontal_padding(PLACE_BUTTON_PADDING, PLACE_BUTTON_PADDING)
                    .tab_index(6isize)
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(design::LOCATION_ICON_GAP)
                            .child(
                                Icon::new(icon)
                                    .size(IconSize::Medium)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(label)
                                    .size(LabelSize::Small)
                                    .color(text_color)
                                    .truncate(),
                            )
                            .when(open || hovered, |this| {
                                this.child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::Small)
                                        .color(Color::Placeholder),
                                )
                            }),
                    ),
                Tooltip::text(tooltip),
            )
            .menu(move |window, cx| {
                let this = this.clone();
                let worktrees = worktrees.clone();
                let selected_worktree = selected_worktree.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let choice = |mode: CheckoutMode, worktree: Option<PathBuf>| {
                        let this = this.clone();
                        move |window: &mut Window, cx: &mut App| {
                            let worktree = worktree.clone();
                            this.update(cx, |this, cx| {
                                this.set_checkout_mode(mode, worktree, window, cx)
                            })
                            .ok();
                        }
                    };
                    let mut menu = menu
                        .toggleable_entry(
                            "Work in the folder",
                            mode == CheckoutMode::Local,
                            IconPosition::Start,
                            None,
                            choice(CheckoutMode::Local, None),
                        )
                        .toggleable_entry(
                            "New worktree",
                            mode == CheckoutMode::NewWorktree,
                            IconPosition::Start,
                            None,
                            choice(CheckoutMode::NewWorktree, None),
                        );
                    if !worktrees.is_empty() {
                        menu = menu.header("Existing worktrees");
                        for worktree in worktrees {
                            let is_selected = mode == CheckoutMode::ExistingWorktree
                                && selected_worktree.as_ref() == Some(&worktree.path);
                            let name: SharedString = worktree
                                .branch
                                .clone()
                                .unwrap_or_else(|| "detached".into())
                                .into();
                            let place: SharedString = worktree
                                .path
                                .compact()
                                .to_string_lossy()
                                .into_owned()
                                .into();
                            menu = menu.item(
                                ContextMenuEntry::new(name)
                                    .detail(place)
                                    .toggleable(IconPosition::Start, is_selected)
                                    .handler(choice(
                                        CheckoutMode::ExistingWorktree,
                                        Some(worktree.path),
                                    )),
                            );
                        }
                    }
                    menu
                }))
            });
        div()
            .id("agent-checkout-chip")
            .debug_selector(|| "agent-checkout".into())
            .min_w_0()
            .flex_shrink(PLACE_CHECKOUT_SHRINK)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.checkout_chip_hovered != *hovered {
                    this.checkout_chip_hovered = *hovered;
                    cx.notify();
                }
            }))
            .child(chip)
    }

    fn render_limits(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let harness = self.selected_harness;
        if self.selected_folder.is_none()
            || (self.harnesses_detected && !self.is_installed(harness))
        {
            return None;
        }
        let report = match self.usage.read(cx).state(harness) {
            UsageState::Ready(report) | UsageState::Stale { report, .. } => report,
            UsageState::Loading | UsageState::Unavailable(_) => return None,
        };
        let show_credits =
            report.windows.is_empty() || (harness == Harness::KiroCli && report.credits.is_some());
        let mut parts = Vec::new();
        if show_credits {
            if let Some(credits) = &report.credits {
                parts.push(
                    Label::new(credits.clone())
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .into_any_element(),
                );
            }
        } else {
            for (index, window) in report.windows.iter().enumerate() {
                if index > 0 {
                    parts.push(
                        Label::new("·")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .into_any_element(),
                    );
                }
                parts.push(
                    Label::new(format!(
                        "{} {}",
                        usage::quota_label(window),
                        usage::quota_percent(window)
                    ))
                    .size(LabelSize::Small)
                    .color(quota_color(window.used_percent, cx))
                    .into_any_element(),
                );
            }
        }
        if parts.is_empty() {
            return None;
        }
        Some(
            h_flex()
                .flex_none()
                .items_center()
                .px(PLACE_BUTTON_PADDING)
                .gap(PLACE_LIMITS_GAP)
                .children(parts)
                .into_any_element(),
        )
    }

    fn render_start_button(
        &self,
        starting: bool,
        prompt_focus_handle: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if starting {
            return div()
                .id("start-agent-session-starting")
                .flex()
                .items_center()
                .justify_center()
                .size(design::ROUND_BUTTON_SIDE)
                .rounded_full()
                .bg(ui::raised_fill(cx))
                .role(Role::Status)
                .aria_label("Starting…")
                .tooltip(Tooltip::text("Starting…"))
                .child(turning_ring())
                .into_any_element();
        }
        RoundButton::new("start-agent-session", IconName::ArrowUp, "Start")
            .style(ButtonStyle::Primary)
            .tab_index(2isize)
            .tooltip(Tooltip::for_action_title_in(
                "Start",
                &StartSession,
                prompt_focus_handle,
            ))
            .on_click(
                cx.listener(|this, _, window, cx| this.start_session(&StartSession, window, cx)),
            )
            .into_any_element()
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(crate) fn render_composer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let harness_buttons = Harness::ALL
            .iter()
            .map(|harness| self.render_harness_button(*harness, cx))
            .collect::<Vec<_>>();
        let missing_harness = (self.harnesses_detected
            && !self.is_installed(self.selected_harness))
        .then(|| missing_harness_message(self.selected_harness));
        let is_repository = self.checkouts.is_repository;
        let is_narrow = window.viewport_size().width < px(900.);
        let mode_picker = self.render_start_mode_picker(cx).into_any_element();
        let model_picker = self
            .render_start_model_picker(is_narrow, cx)
            .into_any_element();
        let effort_picker = self.render_start_effort_picker(cx);
        let folder_chip = self.render_folder_chip(is_narrow, cx).into_any_element();
        let checkout_chip = is_repository.then(|| self.render_checkout_chip(cx).into_any_element());
        let limits = self.render_limits(cx);
        let worktree_form = self
            .worktree_form
            .clone()
            .filter(|_| self.checkout_mode == CheckoutMode::NewWorktree);
        let error = self.error.clone().filter(|error| {
            worktree_form.as_ref().is_none_or(|form| {
                let form = form.read(cx);
                let error: &str = error.as_ref();
                form.shown_branch_problem(cx).as_deref() != Some(error)
                    && form.shown_location_problem(cx).as_deref() != Some(error)
            })
        });
        let local_base = self
            .failed_fetch
            .as_ref()
            .and_then(NewWorktreeRequest::remote_to_fetch)
            .map(|remote| remote.display_name());
        let starting = self.starting || self.start_when_detected;
        let prompt_focus_handle = self
            .prompt_editor
            .focus_handle(cx)
            .tab_index(0)
            .tab_stop(true);
        let start_button = self.render_start_button(starting, &prompt_focus_handle, cx);
        let narrowest_model_side = MIN_OPTION_WIDTH.to_pixels(window.rem_size()) * 2.
            + design::ROUND_BUTTON_SIDE
            + CONTROL_GAP * 2.;
        let card = composer_card(cx)
            .debug_selector(|| "start-session-card".into())
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                if this.paste_into_prompt(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(Self::newline_in_prompt))
            .children(
                attached_images_strip(&self.prompt_images, &self.prompt_editor, cx)
                    .map(|strip| strip.px(px(12.)).pt(px(12.))),
            )
            .child(
                start_prompt::capture_keys(&self.start_prompt, div())
                    .key_context("AgentPrompt")
                    .track_focus(&prompt_focus_handle)
                    .px(TEXT_SIDE_INSET)
                    .pt(TEXT_TOP_INSET)
                    .child(text_field(&self.prompt_editor, AgentText::Message, cx)),
            )
            .child(
                h_flex()
                    .px(CONTROL_SIDE_INSET)
                    .pt(CONTROL_TOP_INSET)
                    .pb(CONTROL_BOTTOM_INSET)
                    .gap(CONTROL_GAP)
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(CONTROL_GAP)
                            .child(attach_button(cx.listener(|_, _, window, cx| {
                                pick_files(window, cx, |this: &mut Self, paths, window, cx| {
                                    this.attach_to_prompt(Incoming::Files(paths), window, cx)
                                })
                            })))
                            .child(mode_picker),
                    )
                    .child(
                        // Gives way before the mode does, down to room for the send button.
                        h_flex()
                            .min_w(narrowest_model_side)
                            .flex_shrink(1000.)
                            .items_center()
                            .gap(CONTROL_GAP)
                            .child(model_picker)
                            .children(
                                effort_picker
                                    .map(|picker| div().ml(design::EFFORT_PULL).child(picker)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .debug_selector(|| "start-agent-session".into())
                                    .child(start_button),
                            ),
                    ),
            );
        let card = accept_file_drops(
            card,
            cx.listener(|this, paths: &[PathBuf], window, cx| {
                this.attach_to_prompt(Incoming::Files(paths.to_vec()), window, cx)
            }),
        );

        let card = start_prompt::with_list(&self.start_prompt, card);

        let location = h_flex()
            .w_full()
            .h(PLACE_HEIGHT)
            .px(PLACE_BUTTON_PADDING)
            .items_center()
            .child(folder_chip)
            .children(checkout_chip)
            .child(div().flex_1().min_w_0().min_w(PLACE_FREE_MIN_WIDTH))
            .children(limits);
        let worktree_card = worktree_form.map(|form| {
            composer_card(cx)
                .debug_selector(|| "agent-new-worktree".into())
                .id("agent-new-worktree")
                .p(WORKTREE_CARD_PADDING)
                .gap(WORKTREE_CARD_GAP)
                .child(
                    h_flex()
                        .gap(WORKTREE_TITLE_GAP)
                        .child(
                            Icon::new(IconName::GitWorktree)
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        )
                        .child(
                            Label::new("New Worktree")
                                .color(Color::Custom(ui::strong_text(cx)))
                                .weight(FontWeight::SEMIBOLD),
                        ),
                )
                .child(form)
        });

        v_flex()
            .id("agent-composer")
            .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
            .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .px(design::COLUMN_MARGIN)
            .child(
                design::column()
                    .flex_col()
                    .pb(START_PAGE_BOTTOM_SPACE)
                    .child(
                        div().px(design::COLUMN_INSET).pb(HEADING_GAP).child(
                            Headline::new("New session")
                                .size(HeadlineSize::XLarge)
                                .color(Color::Custom(ui::strong_text(cx))),
                        ),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(AGENTS_SPACING)
                            .px(AGENTS_PADDING)
                            .pb(AGENTS_GAP)
                            .children(harness_buttons),
                    )
                    .child(card)
                    .child(location)
                    .children(worktree_card.map(|card| div().pt(WORKTREE_TOP_GAP).child(card)))
                    .when_some(missing_harness, |this, warning| {
                        let color = ui::waiting_color(cx);
                        this.child(
                            h_flex()
                                .debug_selector(|| "missing-harness".into())
                                .pt(MESSAGE_TOP_GAP)
                                .px(design::COLUMN_INSET)
                                .gap(MESSAGE_ICON_GAP)
                                .child(
                                    Icon::new(IconName::Warning)
                                        .size(IconSize::Medium)
                                        .color(color),
                                )
                                .child(Label::new(warning).size(LabelSize::Small).color(color)),
                        )
                    })
                    .when_some(error, |this, error| {
                        let color = Color::Custom(ui::danger_color(cx));
                        this.child(
                            h_flex()
                                .debug_selector(|| "start-session-error".into())
                                .pt(MESSAGE_TOP_GAP)
                                .px(design::COLUMN_INSET)
                                .gap(MESSAGE_ICON_GAP)
                                .child(
                                    Icon::new(IconName::XCircle)
                                        .size(IconSize::Medium)
                                        .color(color),
                                )
                                .child(
                                    div().min_w_0().child(
                                        Label::new(error).size(LabelSize::Small).color(color),
                                    ),
                                )
                                .children(local_base.map(|branch| {
                                    div()
                                        .flex_none()
                                        .debug_selector(|| "use-local-base".into())
                                        .child(
                                            Button::new(
                                                "use-local-base",
                                                format!("Use local {branch}"),
                                            )
                                            .style(ButtonStyle::Secondary)
                                            .color(Color::Custom(ui::strong_text(cx)))
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.start_session_with(
                                                        BaseFetch::UseLocal,
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                            ),
                                        )
                                })),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
