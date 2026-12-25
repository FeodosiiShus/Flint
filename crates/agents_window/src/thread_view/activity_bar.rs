//! The bar above the composer that says what the session is busy with: the agent's plan, the
//! files it changed and the messages that wait their turn. Each part opens on its own.

use agent_client_protocol_schema::v1::PlanEntryStatus;
use editor::{Editor, EditorEvent};
use gpui::{AnyElement, App, Context, Entity, Focusable as _, SharedString, Stateful, Window};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_SMALL, Tooltip, prelude::*};

use super::{
    composer::{ComposerArea, ComposerEvent},
    format::{KnownCounts, files_changed_label, line_counts, relative_path, total_counts_if_known},
    named,
};
use crate::{
    SendMessage, StopTurn, composer_card,
    inspector::file_icon,
    text_style::{AgentText, text_field},
    thread::{PlanItem, ThreadStatus, message_queue::QueuedMessageId},
};

/// How high the rows of one part get before they scroll.
const MAX_ROWS_HEIGHT: Rems = rems(11.);
const QUEUED_TEXT_MIN_WIDTH: Rems = rems(5.);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ActivitySection {
    Plan,
    Edits,
    Queue,
}

impl ActivitySection {
    fn is_open_at_first(self) -> bool {
        match self {
            // The review panel shows more of the changes than their names.
            Self::Edits => false,
            Self::Plan | Self::Queue => true,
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
            self.render_plan(cx),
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

    fn is_section_open(&self, section: ActivitySection) -> bool {
        section.is_open_at_first() != self.toggled_sections.contains(&section)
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
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.toggled_sections.remove(&section) {
                    this.toggled_sections.insert(section);
                }
                cx.notify();
            }))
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
        let is_open = self.is_section_open(ActivitySection::Plan);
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
                        section_rows("thread-plan-items")
                            .children(thread.plan.iter().enumerate().map(render_plan_item)),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_edits(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let changed = thread.changed_diffs();
        if changed.is_empty() {
            return None;
        }
        let is_open = self.is_section_open(ActivitySection::Edits);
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
        let rows = is_open.then(|| {
            section_rows("thread-edits-files").children(changed.iter().enumerate().map(
                |(index, diff)| {
                    let path = diff.file.path.clone();
                    h_flex()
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
                        }))
                },
            ))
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
        let is_open = self.is_section_open(ActivitySection::Queue);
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
                    this.child(section_rows("thread-queue-messages").children(
                        queued.iter().enumerate().map(|(index, row)| {
                            match (row.is_edited, &self.queued_edit) {
                                (true, Some((editor, _))) => {
                                    render_queued_edit(index, editor, cx).into_any_element()
                                }
                                _ => render_queued_row(index, row, cx).into_any_element(),
                            }
                        }),
                    ))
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

    fn edit_queued(&mut self, id: QueuedMessageId, window: &mut Window, cx: &mut Context<Self>) {
        self.save_queued_edit(window, cx);
        let Some(text) = self
            .thread
            .update(cx, |thread, cx| thread.begin_queued_edit(id, cx))
        else {
            return;
        };
        let editor = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 6, window, cx);
            editor.set_text(text, window, cx);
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
        cx.notify();
    }

    fn save_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((editor, _)) = self.queued_edit.take() {
            let text = editor.read(cx).text(cx);
            self.finish_queued_edit(Some(text), window, cx);
        }
    }

    fn cancel_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.queued_edit = None;
        self.finish_queued_edit(None, window, cx);
    }

    fn finish_queued_edit(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.thread.update(cx, |thread, cx| {
            thread.finish_queued_edit(text.as_deref(), cx)
        });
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
        .child(
            div()
                .flex_1()
                .min_w_0()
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
    cx: &Context<ComposerArea>,
) -> impl IntoElement {
    let buttons = row.id.map(|id| {
        h_flex()
            .flex_none()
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
