//! The bar above the composer that says what the session is busy with: the agent's plan, its
//! subagents, the files it changed and the messages that wait their turn. Each part opens on its
//! own.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1131 lines")
)]

use std::{path::PathBuf, rc::Rc};

use agent_client_protocol_schema::v1::PlanEntryStatus;
use editor::{Editor, EditorEvent};
use gpui::{AnyElement, App, Context, Entity, Focusable as _, SharedString, Stateful, Window};
use ui::{
    ButtonLink, ContextMenu, GLASS_RADIUS_MEDIUM, ListItem, Tooltip, prelude::*, right_click_menu,
    separator_color, window_fills,
};
use workspace::AppState;

use self::plan_item::render_plan_item;
use self::queue::{QueuedEdit, render_queued_edit, render_queued_row};
use super::{
    attachments::{hide_image_markers, images_still_marked, shown_text},
    child_session_view::{ListedSubagent, SubagentState, listed_subagents},
    composer::{ComposerArea, ComposerDraft, ComposerEvent},
    format::{KnownCounts, change_name, line_counts, relative_path, total_counts_if_known},
    named,
    timeline::state_icon,
};
use crate::{
    composer_card, design,
    inspector::{PathMenuAction, PathMenuActions, file_icon, path_menu, reveal_in_file_manager},
    open_in_editor,
    thread::{
        ThreadEntry, ThreadStatus,
        message_queue::{QueuedMessageId, UserMessage},
    },
};

pub(super) mod harness_status;
mod plan_item;
mod queue;

/// How high the rows of one part get before they scroll.
/// What stands before a message that only its Send Now lets go.
const HELD_LABEL: &str = "Waits for you";
const MAX_ROWS_HEIGHT: Pixels = px(205.);
const QUEUED_TEXT_MIN_WIDTH: Pixels = px(48.);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ActivitySection {
    Plan,
    Subagents,
    Edits,
    Queue,
}

impl ActivitySection {
    fn is_open_at_first(self) -> bool {
        match self {
            // The review panel shows more of the changes than their names.
            Self::Edits => false,
            Self::Plan | Self::Subagents | Self::Queue => true,
        }
    }
}

/// A message that was sent but that the agent does not have yet.
#[derive(Debug, Clone, PartialEq)]
struct QueuedRow {
    text: SharedString,
    pictures: usize,
    /// When the agent gets it.
    label: &'static str,
    /// Set while the message is still here to be changed.
    id: Option<QueuedMessageId>,
    is_edited: bool,
}

/// The header of one part, which opens and closes it.
struct SectionHeader {
    section: ActivitySection,
    selector: &'static str,
    icon: IconName,
    title: SharedString,
    detail: AnyElement,
    is_open: bool,
}

impl ComposerArea {
    pub(super) fn render_activity_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let sections = [self.render_plan(cx), self.render_subagents(cx)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        if sections.is_empty() {
            return None;
        }
        let border = separator_color(cx);
        Some(
            composer_card(cx)
                .debug_selector(|| "thread-activity".into())
                .min_w_0()
                .overflow_hidden()
                .children(sections.into_iter().enumerate().map(|(index, section)| {
                    div()
                        .w_full()
                        .min_w_0()
                        .when(index > 0, |this| this.border_t_1().border_color(border))
                        .child(section)
                }))
                .into_any_element(),
        )
    }

    fn section_rows(&self, section: ActivitySection, id: &'static str) -> Stateful<Div> {
        let scroll_handle = self
            .section_scrolls
            .borrow_mut()
            .entry(section)
            .or_default()
            .clone();
        section_rows(id)
            .track_scroll(&scroll_handle)
            .on_scroll_wheel(move |_, _, cx| {
                if scroll_handle.max_offset().y > px(0.) {
                    cx.stop_propagation();
                }
            })
    }

    fn makes_room_for_question(&self, section: ActivitySection, cx: &App) -> bool {
        let is_asked =
            || !self.elicitation_cards.is_empty() || !self.thread.read(cx).permissions.is_empty();
        match section {
            ActivitySection::Plan | ActivitySection::Subagents => is_asked(),
            ActivitySection::Edits | ActivitySection::Queue => false,
        }
    }

    fn is_section_open(&self, section: ActivitySection, cx: &App) -> bool {
        if self.makes_room_for_question(section, cx) {
            self.sections_opened_beside_question.contains(&section)
        } else {
            section.is_open_at_first() != self.toggled_sections.contains(&section)
        }
    }

    fn render_section_header(&self, header: SectionHeader, cx: &Context<Self>) -> Stateful<Div> {
        let SectionHeader {
            section,
            selector,
            icon,
            title,
            detail,
            is_open,
        } = header;
        h_flex()
            .id(selector)
            .debug_selector(move || selector.into())
            .w_full()
            .min_w_0()
            .px(px(15.))
            .when(is_open, |this| this.pt(px(9.)).h(px(37.)))
            .when(!is_open, |this| this.py(px(7.)).h(px(42.)))
            .gap(px(8.))
            .cursor_pointer()
            .hover(|style| style.bg(window_fills(cx).hover))
            .child(Icon::new(icon).size(IconSize::Medium).color(Color::Muted))
            .child(
                div()
                    .debug_selector(move || format!("{selector}-title"))
                    .min_w_0()
                    .child(
                        Label::new(title)
                            .color(Color::Custom(ui::strong_text(cx)))
                            .truncate(),
                    ),
            )
            .child(detail)
            .on_click(cx.listener(move |this, _, _, cx| {
                let toggled = if this.makes_room_for_question(section, cx) {
                    &mut this.sections_opened_beside_question
                } else {
                    &mut this.toggled_sections
                };
                if !toggled.remove(&section) {
                    toggled.insert(section);
                }
                cx.notify();
            }))
    }

    fn render_background(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let count = thread
            .entries
            .iter()
            .filter(|entry| matches!(entry, ThreadEntry::Tool(tool) if tool.background))
            .count();
        if count == 0 {
            return None;
        }
        let title = match count {
            1 => "1 in background".to_string(),
            count => format!("{count} in background"),
        };
        let name = thread.background_work_label();
        let stop = thread.can_stop_background_work().then(|| {
            named(
                "thread-background-stop",
                Button::new("thread-background-stop", "Stop")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .tooltip(Tooltip::text("Stop Background Work"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.thread
                            .update(cx, |thread, cx| thread.stop_background_work(cx));
                    })),
            )
        });
        Some(
            h_flex()
                .id("thread-background")
                .debug_selector(|| "thread-background".into())
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .when_some(name, |this, name| this.tooltip(Tooltip::text(name)))
                .child(
                    div()
                        .debug_selector(|| "thread-background-label".into())
                        .min_w_0()
                        .child(
                            Label::new(title)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
                .children(stop)
                .into_any_element(),
        )
    }

    fn render_plan(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        // omp keeps its todo list across turns and clears it once every item
        // is done, so an unfinished list stays in view between turns.
        let unfinished = thread
            .plan
            .iter()
            .any(|item| item.status != PlanEntryStatus::Completed);
        let is_in_turn = matches!(
            thread.status,
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        );
        let was_completed_now = is_in_turn && thread.plan != self.settled_plan;
        if thread.plan.is_empty() || !(unfinished || was_completed_now) {
            return None;
        }
        let is_open = self.is_section_open(ActivitySection::Plan, cx);
        let done = thread
            .plan
            .iter()
            .filter(|item| item.status == PlanEntryStatus::Completed)
            .count();
        let current_index = thread
            .plan
            .iter()
            .position(|item| item.status == PlanEntryStatus::InProgress);
        if !is_open {
            self.plan_in_view.set(None);
        } else if current_index != self.plan_in_view.get() {
            self.plan_in_view.set(current_index);
            if let Some(index) = current_index {
                self.section_scrolls
                    .borrow_mut()
                    .entry(ActivitySection::Plan)
                    .or_default()
                    .scroll_to_item(index);
            }
        }
        let current = current_index
            .and_then(|index| thread.plan.get(index))
            .filter(|_| !is_open);
        let detail = h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().children(current.map(|item| {
                Label::new(item.content.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate()
            })))
            .child(
                Label::new(format!("{done} of {} done", thread.plan.len()))
                    .size(LabelSize::Small)
                    .color(design::plan_count_color(cx)),
            )
            .into_any_element();
        let header = SectionHeader {
            section: ActivitySection::Plan,
            selector: "thread-plan-header",
            icon: IconName::ListTodo,
            title: "Plan".into(),
            detail,
            is_open,
        };
        Some(
            v_flex()
                .debug_selector(|| "thread-plan".into())
                .w_full()
                .min_w_0()
                .child(self.render_section_header(header, cx))
                .when(is_open, |this| {
                    this.child(
                        self.section_rows(ActivitySection::Plan, "thread-plan-items")
                            .px(px(15.))
                            .children(thread.plan.iter().enumerate().map(|(index, item)| {
                                render_plan_item((index, item), &self.pulses, cx)
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_subagents(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let subagents = listed_subagents(
            thread,
            &self.subagent_clocks,
            cx.background_executor().now(),
        );
        if subagents.is_empty() {
            return None;
        }
        let is_open = self.is_section_open(ActivitySection::Subagents, cx);
        let done = subagents
            .iter()
            .filter(|subagent| !subagent.state.is_running())
            .count();
        let current = subagents
            .iter()
            .filter(|subagent| subagent.state.is_running())
            .find_map(|subagent| subagent.doing.clone())
            .filter(|_| !is_open);
        let waits_for_answer = subagents
            .iter()
            .any(|subagent| subagent.state == SubagentState::NeedsInput);
        let title = match subagents.len() {
            1 => "1 Subagent".to_string(),
            count => format!("{count} Subagents"),
        };
        let detail = h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().children(current.map(|doing| {
                Label::new(doing)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate()
            })))
            .when(waits_for_answer && !is_open, |this| {
                this.child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Medium)
                        .color(ui::waiting_color(cx)),
                )
            })
            .child(
                Label::new(format!("{done} of {} done", subagents.len()))
                    .size(LabelSize::Small)
                    .color(design::plan_count_color(cx)),
            )
            .into_any_element();
        let header = SectionHeader {
            section: ActivitySection::Subagents,
            selector: "thread-subagents-header",
            icon: IconName::UserGroup,
            title: title.into(),
            detail,
            is_open,
        };
        let rows = is_open.then(|| {
            self.section_rows(ActivitySection::Subagents, "thread-subagents-rows")
                .px(px(7.))
                .children(
                    subagents
                        .into_iter()
                        .enumerate()
                        .map(|(index, subagent)| self.render_subagent_row(index, subagent, cx)),
                )
        });
        Some(
            v_flex()
                .debug_selector(|| "thread-subagents".into())
                .w_full()
                .min_w_0()
                .child(self.render_section_header(header, cx))
                .children(rows)
                .into_any_element(),
        )
    }

    fn render_subagent_row(
        &self,
        index: usize,
        subagent: ListedSubagent,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let ListedSubagent {
            key,
            id,
            depth,
            state,
            name,
            role,
            model,
            doing,
            numbers,
        } = subagent;
        let is_shown = self.opened_subagent.as_ref() == Some(&key);
        let name_color = if is_shown {
            Color::Custom(ui::strong_text(cx))
        } else {
            Color::Default
        };
        let muted = |text: SharedString| {
            div().min_w_0().child(
                Label::new(text)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            )
        };
        let numbers_selector = format!("thread-subagent-numbers-{id}");
        let open_selector = format!("thread-subagent-row-open-{id}");
        let item = ListItem::new(("thread-subagent-row", index))
            .rounded()
            .corner_radius(GLASS_RADIUS_MEDIUM)
            .toggle_state(is_shown)
            .horizontal_padding(px(8.), px(8.))
            .indent_level(depth)
            .indent_step_size(px(16.))
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(ComposerEvent::ToggleSubagent(key.clone()))),
            )
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .child(state_icon(state, &self.pulses, cx))
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(name).color(name_color).truncate()),
                    )
                    .children(role.map(muted))
                    .children(model.map(muted))
                    .child(div().flex_1().min_w_0().children(doing.map(|doing| {
                        Label::new(doing)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate()
                    })))
                    .when(!numbers.is_empty(), |this| {
                        this.child(
                            div()
                                .flex_none()
                                .debug_selector(move || numbers_selector)
                                .child(
                                    Label::new(numbers)
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .when(is_shown, |this| this.debug_selector(move || open_selector))
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size(IconSize::Medium)
                                    .color(Color::Placeholder),
                            ),
                    ),
            );
        named(format!("thread-subagent-row-{id}"), item)
    }

    pub(super) fn render_strip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let harness = self.render_harness_status(cx);
        let harness_status = harness
            .as_ref()
            .map(|status| self.render_harness_status_text(status, cx));
        let harness_action = harness.and_then(|status| status.action);
        let status = self.render_status(cx);
        let background = self.render_background(cx);
        let edits = self.render_edits(cx);
        if status.is_none() && harness_status.is_none() && background.is_none() && edits.is_none() {
            return None;
        }
        let has_changes = edits.is_some();
        let pushes_end = harness_action.is_some() || has_changes;
        Some(
            h_flex()
                .debug_selector(|| "thread-strip".into())
                .w_full()
                .min_w_0()
                .h(px(36.))
                .gap(px(16.))
                .pl(px(15.))
                .pr(px(15.))
                .border_b_1()
                .border_color(separator_color(cx))
                .children(status)
                .children(harness_status)
                .children(background)
                .children(edits)
                .when(pushes_end, |this| this.child(div().flex_1().min_w(px(16.))))
                .children(harness_action.map(|action| self.render_harness_action(action, cx)))
                .when(has_changes, |this| this.child(self.render_review(cx)))
                .into_any_element(),
        )
    }

    fn render_status(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let text = self.status_text(cx);
        if text == "Ready" {
            return None;
        }
        let thread = self.thread.read(cx);
        let selector = if thread.is_stopping() {
            "footer-stopping"
        } else {
            "footer-status"
        };
        let color = self.status_color(cx);
        let shows_spinner =
            matches!(thread.status, ThreadStatus::Working { .. }) && !thread.is_stopping();
        Some(
            h_flex()
                .debug_selector(move || selector.into())
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .when(shows_spinner, |this| {
                    this.child(
                        h_flex()
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .justify_center()
                            .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx)),
                    )
                })
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(color)
                        .truncate(),
                )
                .into_any_element(),
        )
    }

    fn render_edits(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let changed = thread.changed_diffs();
        // The files and their lines come in one step: before anything has been compared, there
        // are no numbers to go with the files.
        if changed
            .iter()
            .all(|diff| KnownCounts::of(diff) == KnownCounts::NotYet)
        {
            return None;
        }
        let counts = total_counts_if_known(changed);
        let header = h_flex()
            .id("thread-edits-header")
            .debug_selector(|| "thread-edits-header".into())
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .child(
                Label::new(edit_files_label(changed.len()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .when_some(counts, |this, (added, removed)| {
                this.child(line_counts(added, removed))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.toggled_sections.remove(&ActivitySection::Edits) {
                    this.toggled_sections.insert(ActivitySection::Edits);
                }
                cx.notify();
            }));
        Some(
            div()
                .debug_selector(|| "thread-edits".into())
                .min_w_0()
                .flex_none()
                .child(header)
                .into_any_element(),
        )
    }

    fn render_review(&self, cx: &Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        named(
            "review-changes",
            ButtonLink::action("review-changes", "Review", move |_, _window, cx| {
                cx.stop_propagation();
                view.update(cx, |_, cx| cx.emit(ComposerEvent::ShowChanges(None)))
                    .ok();
            })
            .label_size(LabelSize::Small)
            .tooltip(Tooltip::for_action_title(
                "Review Changes",
                &crate::ToggleReview,
            )),
        )
        .into_any_element()
    }

    pub(super) fn render_edit_files(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let changed = thread.changed_diffs();
        if changed.is_empty() || !self.is_section_open(ActivitySection::Edits, cx) {
            return None;
        }
        let directory = self.working_directory(cx);
        let composer_area = cx.weak_entity();
        Some(
            self.section_rows(ActivitySection::Edits, "thread-edits-files")
                .px(px(7.))
                .pt(px(8.))
                .pb(px(7.))
                .max_h(px(184.))
                .border_b_1()
                .border_color(separator_color(cx))
                .children(changed.iter().enumerate().map(|(index, diff)| {
                    let path = diff.file.path.clone();
                    let menu_path = path.clone();
                    let menu_area = composer_area.clone();
                    let name = if diff.renamed_from.is_some() {
                        change_name(&diff.file.path, diff.renamed_from.as_deref(), &directory)
                    } else {
                        diff.file
                            .path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| relative_path(&diff.file.path, &directory))
                    };
                    let folder = diff
                        .file
                        .path
                        .parent()
                        .map(|parent| relative_path(parent, &directory))
                        .filter(|folder| !folder.is_empty());
                    let row = ListItem::new(("thread-edit", index))
                        .rounded()
                        .horizontal_padding(px(8.), px(8.))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ComposerEvent::ShowChanges(Some(path.clone())))
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(8.))
                                .child(file_icon(&diff.file.path, cx))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_shrink(1.)
                                        .child(Label::new(name).truncate()),
                                )
                                .when_some(folder, |this, folder| {
                                    this.child(
                                        div().min_w_0().flex_shrink(1000.).child(
                                            Label::new(folder)
                                                .size(LabelSize::Small)
                                                .color(Color::Placeholder)
                                                .truncate(),
                                        ),
                                    )
                                })
                                .child(div().flex_1().min_w_0())
                                .children(
                                    KnownCounts::of(diff)
                                        .lines()
                                        .map(|(added, removed)| line_counts(added, removed)),
                                ),
                        );
                    right_click_menu(("thread-edit-menu", index))
                        .trigger(move |_, _, _| named(format!("thread-edit-{index}"), row))
                        .maybe_menu(move |window, cx| {
                            menu_area
                                .update(cx, |this, cx| {
                                    this.path_menu(menu_path.clone(), window, cx)
                                })
                                .ok()
                                .flatten()
                        })
                }))
                .into_any_element(),
        )
    }

    fn path_menu(
        &self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ContextMenu>> {
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone())?;
        let directory = self.working_directory(cx);
        let composer_area = cx.weak_entity();
        let open: PathMenuAction = {
            let composer_area = composer_area.clone();
            Rc::new(move |path, _window, cx| {
                composer_area
                    .update(cx, |_, cx| cx.emit(ComposerEvent::OpenFile(path)))
                    .ok();
            })
        };
        let open_in_flint: PathMenuAction = Rc::new(move |path, _window, cx| {
            composer_area
                .update(cx, |_, cx| cx.emit(ComposerEvent::OpenInFlint(path)))
                .ok();
        });
        let reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)> =
            Rc::new(move |path, is_directory, window, cx| {
                let missing = if is_directory {
                    open_in_editor::FOLDER_IS_MISSING
                } else {
                    open_in_editor::FILE_IS_MISSING
                };
                reveal_in_file_manager(fs.clone(), path, missing, window, cx);
            });
        Some(path_menu(
            &path,
            false,
            false,
            &directory,
            window,
            cx,
            PathMenuActions {
                open,
                open_in_flint,
                reveal,
            },
        ))
    }

    /// The messages the agent does not have yet, the next one first.
    fn queued_rows(&self, cx: &App) -> Vec<QueuedRow> {
        let thread = self.thread.read(cx);
        let joining = thread
            .kiro()
            .into_iter()
            .flat_map(|kiro| &kiro.queued_steering)
            .map(|(_, text)| QueuedRow {
                text: shown_text(text, 0),
                pictures: 0,
                label: "Joins this turn",
                id: None,
                is_edited: false,
            });
        let queue = thread.queue();
        let is_paused = queue.is_paused();
        let waiting = queue.iter().enumerate().map(move |(index, queued)| {
            let label = match index {
                _ if is_paused => HELD_LABEL,
                0 => "Next",
                _ => "Then",
            };
            let pictures = queued.message.images.len();
            QueuedRow {
                text: shown_text(&queued.message.text, pictures),
                pictures,
                label,
                id: Some(queued.id),
                is_edited: queue.edited() == Some(queued.id),
            }
        });
        joining.chain(waiting).collect()
    }

    pub(super) fn render_queue(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let queued = self.queued_rows(cx);
        if queued.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .debug_selector(|| "thread-queue".into())
                .w_full()
                .min_w_0()
                .border_b_1()
                .border_color(separator_color(cx))
                .child(
                    self.section_rows(ActivitySection::Queue, "thread-queue-messages")
                        .pb(px(0.))
                        .children(queued.iter().enumerate().map(|(index, row)| {
                            match (row.is_edited, &self.queued_edit) {
                                (true, Some((editor, _))) => {
                                    let images = &self.queued_edit_images;
                                    let note = self.refused_queued_pictures_note(cx);
                                    render_queued_edit(
                                        QueuedEdit {
                                            index,
                                            editor,
                                            images,
                                            note,
                                            root: self.working_directory(cx),
                                        },
                                        cx,
                                    )
                                    .into_any_element()
                                }
                                _ => {
                                    let waits = |row: &QueuedRow| row.id.is_some();
                                    let has_earlier = index
                                        .checked_sub(1)
                                        .and_then(|index| queued.get(index))
                                        .is_some_and(waits);
                                    let has_later = queued.get(index + 1).is_some_and(waits);
                                    render_queued_row(index, row, has_earlier, has_later, cx)
                                        .into_any_element()
                                }
                            }
                        })),
                )
                .into_any_element(),
        )
    }

    fn send_queued_now(&mut self, id: QueuedMessageId, cx: &mut Context<Self>) {
        self.thread
            .update(cx, |thread, cx| thread.send_queued_message_now(id, cx));
        cx.emit(ComposerEvent::Sent);
    }

    fn remove_queued(&mut self, id: QueuedMessageId, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| {
            thread.remove_queued_message(id, cx);
        });
    }

    fn move_queued(&mut self, id: QueuedMessageId, step: isize, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| {
            thread.move_queued_message(id, step, cx);
        });
    }

    fn edit_queued(&mut self, id: QueuedMessageId, window: &mut Window, cx: &mut Context<Self>) {
        self.save_queued_edit(window, cx);
        let Some(message) = self
            .thread
            .update(cx, |thread, cx| thread.begin_queued_edit(id, cx))
        else {
            return;
        };
        let ComposerDraft { text, images } = ComposerDraft::from(message);
        let editor = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 6, window, cx);
            editor.set_text(text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
            editor
        });
        hide_image_markers(&editor, &images, window, cx);
        window.focus(&editor.focus_handle(cx), cx);
        // The composer's height is only measured again for changes this view tells of.
        let subscription = cx.subscribe(&editor, |this, editor, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::TransactionBegun { .. }) {
                crate::thread_view::attachments::restore::note_begun(&editor, event, cx);
            } else if matches!(event, EditorEvent::BufferEdited) {
                crate::thread_view::attachments::restore::restore_missing_markers(
                    &editor,
                    &this.queued_edit_images,
                    cx,
                );
                cx.notify();
            }
        });
        self.queued_edit = Some((editor, subscription));
        self.queued_edit_images = images;
        cx.notify();
    }

    /// The waiting message that is being changed, as it is in the open box.
    pub(super) fn changed_message(&self, cx: &App) -> Option<UserMessage> {
        let (editor, _) = self.queued_edit.as_ref()?;
        let text = editor.read(cx).text(cx);
        Some(UserMessage {
            images: images_still_marked(self.queued_edit_images.clone(), &text),
            text: text.into(),
        })
    }

    fn cancel_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.queued_edit = None;
        self.finish_queued_edit(None, window, cx);
    }

    pub(super) fn finish_queued_edit(
        &mut self,
        changed: Option<UserMessage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.thread
            .update(cx, |thread, cx| thread.finish_queued_edit(changed, cx));
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }
}

fn edit_files_label(count: usize) -> String {
    if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    }
}

fn section_rows(id: &'static str) -> Stateful<Div> {
    v_flex()
        .id(id)
        .debug_selector(move || id.into())
        .w_full()
        .min_w_0()
        .max_h(MAX_ROWS_HEIGHT)
        .overflow_y_scroll()
        .pb(px(9.))
        .gap(px(0.))
}
