//! The bar above the composer that says what the session is busy with: the agent's plan, its
//! subagents, the files it changed and the messages that wait their turn. Each part opens on its
//! own.

use std::{path::PathBuf, rc::Rc};

use agent_client_protocol_schema::v1::PlanEntryStatus;
use editor::{Editor, EditorEvent};
use gpui::{AnyElement, App, Context, Entity, Focusable as _, SharedString, Stateful, Window};
use theme::ActiveTheme as _;
use ui::{ContextMenu, GLASS_RADIUS_SMALL, Tooltip, prelude::*, right_click_menu};
use workspace::AppState;

use super::{
    attachments::{PastedImage, attached_images_strip, images_still_marked},
    child_session_view::{ListedSubagent, SubagentState, listed_subagents},
    composer::{ComposerArea, ComposerDraft, ComposerEvent},
    format::{KnownCounts, files_changed_label, line_counts, relative_path, total_counts_if_known},
    named,
};
use crate::{
    SendMessage, StopTurn, composer_card,
    inspector::{PathMenuAction, PathMenuActions, file_icon, path_menu, reveal_in_file_manager},
    open_in_editor,
    text_style::{AgentText, text_field},
    thread::{
        PlanItem, ThreadEntry, ThreadStatus,
        message_queue::{QueuedMessageId, UserMessage},
    },
};

/// How high the rows of one part get before they scroll.
const MAX_ROWS_HEIGHT: Rems = rems(11.);
const QUEUED_TEXT_MIN_WIDTH: Rems = rems(5.);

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
    /// When the agent gets it.
    note: &'static str,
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
        let queued = self.queued_rows(cx);
        let sections = [
            self.render_background(cx),
            self.render_plan(cx),
            self.render_subagents(cx),
            self.render_edits(cx),
            self.render_queue(&queued, cx),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if sections.is_empty() {
            return None;
        }
        let border = cx.theme().colors().border_variant.opacity(0.6);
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
            .px_2()
            .py_1p5()
            .gap_2()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .child(
                Icon::new(if is_open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::Small)
                .color(Color::Placeholder),
            )
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(
                div()
                    .min_w_0()
                    .child(Label::new(title).size(LabelSize::Small).truncate()),
            )
            .child(detail)
            .on_click(cx.listener(move |this, _, window, cx| {
                if section == ActivitySection::Queue {
                    // Out of sight, the box would keep the keyboard and hold the message back.
                    this.save_queued_edit(window, cx);
                }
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
            1 => "1 command runs in the background".to_string(),
            count => format!("{count} commands run in the background"),
        };
        let name = thread.background_work_label();
        let stop = thread.can_stop_background_work().then(|| {
            named(
                "thread-background-stop",
                Button::new("thread-background-stop", "Stop")
                    .size(ButtonSize::Compact)
                    .label_size(LabelSize::Small)
                    .tooltip(Tooltip::text("Stop Background Work"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.thread
                            .update(cx, |thread, cx| thread.stop_background_work(cx));
                    })),
            )
        });
        Some(
            v_flex()
                .debug_selector(|| "thread-background".into())
                .w_full()
                .min_w_0()
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .px_2()
                        .py_1p5()
                        .gap_2()
                        .child(
                            Icon::new(IconName::ToolTerminal)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .debug_selector(|| "thread-background-label".into())
                                .min_w_0()
                                .child(Label::new(title).size(LabelSize::Small).truncate()),
                        )
                        .children(name.map(|name| {
                            Label::new(name)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate()
                        }))
                        .child(div().flex_1())
                        .children(stop),
                )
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
        let current = thread
            .plan
            .iter()
            .find(|item| item.status == PlanEntryStatus::InProgress)
            .filter(|_| !is_open);
        let detail = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(div().flex_1().min_w_0().children(current.map(|item| {
                Label::new(item.content.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate()
            })))
            .child(
                Label::new(format!("{done} of {} done", thread.plan.len()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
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
                            .children(thread.plan.iter().enumerate().map(render_plan_item)),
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
            .gap_2()
            .child(div().flex_1().min_w_0().children(current.map(|doing| {
                Label::new(doing)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate()
            })))
            .when(waits_for_answer && !is_open, |this| {
                this.child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
            })
            .child(
                Label::new(format!("{done} of {} done", subagents.len()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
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
        let (icon, icon_color) = state.icon();
        let colors = cx.theme().colors();
        let hover = colors.ghost_element_hover;
        let selected = colors.ghost_element_selected;
        let selector = format!("thread-subagent-row-{id}");
        let muted = |text: SharedString| {
            div().min_w_0().child(
                Label::new(text)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            )
        };
        h_flex()
            .id(("thread-subagent-row", index))
            .debug_selector(move || selector)
            .flex_none()
            .w_full()
            .min_w_0()
            .px_1()
            .py_0p5()
            .when(depth > 0, |this| this.pl(rems(depth as f32)))
            .gap_2()
            .rounded(GLASS_RADIUS_SMALL)
            .cursor_pointer()
            .when(is_shown, |this| this.bg(selected))
            .hover(|style| style.bg(hover))
            .child(
                div()
                    .flex_none()
                    .child(Icon::new(icon).size(IconSize::Small).color(icon_color)),
            )
            .child(
                div()
                    .min_w_0()
                    .child(Label::new(name).size(LabelSize::Small).truncate()),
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
                let selector = format!("thread-subagent-numbers-{id}");
                this.child(
                    div().flex_none().debug_selector(move || selector).child(
                        Label::new(numbers)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
            })
            .when(is_shown, |this| {
                let selector = format!("thread-subagent-row-open-{id}");
                this.child(
                    div().flex_none().debug_selector(move || selector).child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::Small)
                            .color(Color::Placeholder),
                    ),
                )
            })
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(ComposerEvent::ToggleSubagent(key.clone()))),
            )
    }

    fn render_edits(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let changed = thread.changed_diffs();
        if changed.is_empty() {
            return None;
        }
        let is_open = self.is_section_open(ActivitySection::Edits, cx);
        let counts = total_counts_if_known(changed);
        let review = named(
            "review-changes",
            Button::new("review-changes", "Review")
                .size(ButtonSize::Compact)
                .label_size(LabelSize::Small)
                .color(Color::Accent)
                .tooltip(Tooltip::for_action_title(
                    "Review Changes",
                    &crate::ToggleReview,
                ))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ComposerEvent::ShowChanges(None));
                })),
        );
        let header = SectionHeader {
            section: ActivitySection::Edits,
            selector: "thread-edits-header",
            icon: IconName::FileDiff,
            title: files_changed_label(changed.len()).into(),
            detail: h_flex()
                .flex_1()
                .gap_2()
                .when_some(counts, |detail, (added, removed)| {
                    detail.child(line_counts(added, removed))
                })
                .child(div().flex_1())
                .child(review)
                .into_any_element(),
            is_open,
        };
        let hover = cx.theme().colors().ghost_element_hover;
        let composer_area = cx.weak_entity();
        let rows = is_open.then(|| {
            self.section_rows(ActivitySection::Edits, "thread-edits-files")
                .children(changed.iter().enumerate().map(|(index, diff)| {
                    let path = diff.file.path.clone();
                    let menu_path = path.clone();
                    let menu_area = composer_area.clone();
                    let row = h_flex()
                        .id(("thread-edit", index))
                        .debug_selector(move || format!("thread-edit-{index}"))
                        .w_full()
                        .min_w_0()
                        .px_1()
                        .py_0p5()
                        .gap_2()
                        .rounded(GLASS_RADIUS_SMALL)
                        .cursor_pointer()
                        .hover(|style| style.bg(hover))
                        .child(file_icon(&diff.file.path, cx))
                        .child(
                            Label::new(relative_path(&diff.file.path, &thread.directory))
                                .size(LabelSize::Small)
                                .truncate(),
                        )
                        .child(div().flex_1())
                        .children(
                            KnownCounts::of(diff)
                                .lines()
                                .map(|(added, removed)| line_counts(added, removed)),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ComposerEvent::ShowChanges(Some(path.clone())))
                        }));
                    right_click_menu(("thread-edit-menu", index))
                        .trigger(move |_, _, _| row)
                        .maybe_menu(move |window, cx| {
                            menu_area
                                .update(cx, |this, cx| {
                                    this.path_menu(menu_path.clone(), window, cx)
                                })
                                .ok()
                                .flatten()
                        })
                }))
        });
        Some(
            v_flex()
                .debug_selector(|| "thread-edits".into())
                .w_full()
                .min_w_0()
                .child(self.render_section_header(header, cx))
                .children(rows)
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
        let directory = self.thread.read(cx).directory.clone();
        let composer_area = cx.weak_entity();
        let open: PathMenuAction = {
            let composer_area = composer_area.clone();
            Rc::new(move |path, _window, cx| {
                composer_area
                    .update(cx, |_, cx| cx.emit(ComposerEvent::OpenFile(path)))
                    .ok();
            })
        };
        let open_in_flint: PathMenuAction = {
            let composer_area = composer_area.clone();
            Rc::new(move |path, _window, cx| {
                composer_area
                    .update(cx, |_, cx| cx.emit(ComposerEvent::OpenInFlint(path)))
                    .ok();
            })
        };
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
                text: text.clone(),
                note: "Joins this turn",
                id: None,
                is_edited: false,
            });
        let queue = thread.queue();
        let note = if queue.is_paused() {
            "Waits for you"
        } else {
            "Sent when this turn ends"
        };
        let waiting = queue.iter().map(|queued| QueuedRow {
            text: queued.message.text.clone(),
            note,
            id: Some(queued.id),
            is_edited: queue.edited() == Some(queued.id),
        });
        joining.chain(waiting).collect()
    }

    fn render_queue(&self, queued: &[QueuedRow], cx: &Context<Self>) -> Option<AnyElement> {
        if queued.is_empty() {
            return None;
        }
        let is_open = self.is_section_open(ActivitySection::Queue, cx);
        let title = match queued.len() {
            1 => "1 Queued Message".to_string(),
            count => format!("{count} Queued Messages"),
        };
        let header = SectionHeader {
            section: ActivitySection::Queue,
            selector: "thread-queue-header",
            icon: IconName::QueueMessage,
            title: title.into(),
            detail: gpui::Empty.into_any_element(),
            is_open,
        };
        Some(
            v_flex()
                .debug_selector(|| "thread-queue".into())
                .w_full()
                .min_w_0()
                .child(self.render_section_header(header, cx))
                .when(is_open, |this| {
                    this.child(
                        self.section_rows(ActivitySection::Queue, "thread-queue-messages")
                            .children(queued.iter().enumerate().map(|(index, row)| {
                                match (row.is_edited, &self.queued_edit) {
                                    (true, Some((editor, _))) => {
                                        let images = &self.queued_edit_images;
                                        render_queued_edit(index, editor, images, cx)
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
                })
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
        let draft = ComposerDraft::from(message);
        let editor = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 6, window, cx);
            editor.set_text(draft.text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
            editor
        });
        window.focus(&editor.focus_handle(cx), cx);
        // The composer's height is only measured again for changes this view tells of.
        let subscription = cx.subscribe(&editor, |_, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                cx.notify();
            }
        });
        self.queued_edit = Some((editor, subscription));
        self.queued_edit_images = draft.images;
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

    fn save_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changed) = self.changed_message(cx) {
            self.queued_edit = None;
            self.finish_queued_edit(Some(changed), window, cx);
        }
    }

    /// Keeps the text of an open box in its message, as the box goes with this view.
    pub(crate) fn suspend_queued_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(changed) = self.changed_message(cx) {
            self.queued_edit = None;
            self.thread
                .update(cx, |thread, cx| thread.suspend_queued_edit(changed, cx));
        }
    }

    fn cancel_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.queued_edit = None;
        self.finish_queued_edit(None, window, cx);
    }

    fn finish_queued_edit(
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

fn section_rows(id: &'static str) -> Stateful<Div> {
    v_flex()
        .id(id)
        .debug_selector(move || id.into())
        .w_full()
        .min_w_0()
        .max_h(MAX_ROWS_HEIGHT)
        .overflow_y_scroll()
        .px_2()
        .pb_2()
        .gap_1()
}

fn render_plan_item((index, item): (usize, &PlanItem)) -> impl IntoElement {
    let is_done = item.status == PlanEntryStatus::Completed;
    let (icon, icon_color) = match item.status {
        PlanEntryStatus::Completed => (IconName::TodoComplete, Color::Success),
        PlanEntryStatus::InProgress => (IconName::TodoProgress, Color::Accent),
        _ => (IconName::TodoPending, Color::Muted),
    };
    h_flex()
        .debug_selector(move || format!("thread-plan-item-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .px_1()
        .gap_2()
        .items_start()
        .child(Icon::new(icon).size(IconSize::Small).color(icon_color))
        .child(
            Label::new(item.content.clone())
                .flex_1()
                .size(LabelSize::Small)
                .when(is_done, |label| label.strikethrough())
                .color(if is_done {
                    Color::Muted
                } else {
                    Color::Default
                }),
        )
}

/// The box in place of a message that is being changed, with the keys of the composer.
fn render_queued_edit(
    index: usize,
    editor: &Entity<Editor>,
    images: &[PastedImage],
    cx: &Context<ComposerArea>,
) -> impl IntoElement {
    h_flex()
        .key_context("AgentComposer")
        .debug_selector(move || format!("thread-queue-edit-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .px_1()
        .gap_2()
        .on_action(cx.listener(|this, _: &SendMessage, window, cx| {
            this.save_queued_edit(window, cx);
        }))
        .on_action(cx.listener(|this, _: &StopTurn, window, cx| {
            this.cancel_queued_edit(window, cx);
        }))
        .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
            if this.paste_into_queued_edit(window, cx) {
                cx.stop_propagation();
            }
        }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .children(attached_images_strip(images, editor, cx))
                .child(text_field(editor, AgentText::Body, cx)),
        )
        .child(named(
            "thread-queue-edit-save",
            IconButton::new("queued-edit-save", IconName::Check)
                .icon_size(IconSize::Small)
                .aria_label("Save")
                .tooltip(Tooltip::text("Save"))
                .on_click(cx.listener(|this, _, window, cx| this.save_queued_edit(window, cx))),
        ))
        .child(named(
            "thread-queue-edit-cancel",
            IconButton::new("queued-edit-cancel", IconName::Undo)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .aria_label("Discard Changes")
                .tooltip(Tooltip::text("Discard Changes"))
                .on_click(cx.listener(|this, _, window, cx| this.cancel_queued_edit(window, cx))),
        ))
}

fn render_queued_row(
    index: usize,
    row: &QueuedRow,
    has_earlier: bool,
    has_later: bool,
    cx: &Context<ComposerArea>,
) -> impl IntoElement {
    // Named after the message, so that the keyboard stays on the one it moves.
    let move_button = |id: QueuedMessageId,
                       name: &'static str,
                       icon: IconName,
                       label: &'static str,
                       step: isize,
                       is_possible: bool| {
        named(
            format!("thread-queue-{name}-{index}"),
            IconButton::new(SharedString::from(format!("queued-{name}-{}", id.0)), icon)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .disabled(!is_possible)
                .tab_index(0isize)
                .aria_label(label)
                .tooltip(Tooltip::text(label))
                .on_click(cx.listener(move |this, _, _, cx| this.move_queued(id, step, cx))),
        )
    };
    let buttons = row.id.map(|id| {
        h_flex()
            .flex_none()
            .when(has_earlier || has_later, |this| {
                this.child(move_button(
                    id,
                    "up",
                    IconName::ChevronUp,
                    "Move Up",
                    -1,
                    has_earlier,
                ))
                .child(move_button(
                    id,
                    "down",
                    IconName::ChevronDown,
                    "Move Down",
                    1,
                    has_later,
                ))
            })
            .child(named(
                format!("thread-queue-send-{index}"),
                IconButton::new(("queued-send", index), IconName::Send)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label("Send Now")
                    .tooltip(Tooltip::text("Send Now"))
                    .on_click(cx.listener(move |this, _, _, cx| this.send_queued_now(id, cx))),
            ))
            .child(named(
                format!("thread-queue-change-{index}"),
                IconButton::new(("queued-change", index), IconName::Pencil)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label("Edit")
                    .tooltip(Tooltip::text("Edit"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.edit_queued(id, window, cx)),
                    ),
            ))
            .child(named(
                format!("thread-queue-remove-{index}"),
                IconButton::new(("queued-remove", index), IconName::Trash)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label("Remove")
                    .tooltip(Tooltip::text("Remove"))
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_queued(id, cx))),
            ))
    });
    h_flex()
        .debug_selector(move || format!("thread-queue-item-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .px_1()
        .gap_2()
        .child(
            Icon::new(IconName::Circle)
                .size(IconSize::Small)
                .color(if index == 0 {
                    Color::Accent
                } else {
                    Color::Muted
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w(QUEUED_TEXT_MIN_WIDTH)
                .debug_selector(move || format!("thread-queue-text-{index}"))
                .child(
                    Label::new(row.text.clone())
                        .size(LabelSize::Small)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(
            div().min_w_0().child(
                Label::new(row.note)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            ),
        )
        .children(buttons)
}
