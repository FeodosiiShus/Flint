//! The bar above the composer that says what the session is busy with: the agent's plan, the
//! files it changed and the messages that wait their turn. Each part opens on its own.

use agent_client_protocol_schema::v1::PlanEntryStatus;
use gpui::{AnyElement, App, Context, SharedString, Stateful};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_SMALL, Tooltip, prelude::*};

use super::{
    composer::{ComposerArea, ComposerEvent},
    format::{files_changed_label, line_counts, relative_path, total_counts},
    named,
};
use crate::{composer_card, inspector::file_icon, thread::PlanItem};

/// How high the rows of one part get before they scroll.
const MAX_ROWS_HEIGHT: Rems = rems(11.);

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
pub(super) struct QueuedRow {
    pub(super) text: SharedString,
    /// When the agent gets it.
    pub(super) note: &'static str,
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
            .child(Label::new(title).size(LabelSize::Small).flex_none())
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
        if thread.plan.is_empty() || !(unfinished || thread.status.is_running()) {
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
        let (added, removed) = total_counts(changed);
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
                .min_w_0()
                .gap_2()
                .child(line_counts(added, removed))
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
                        .child(line_counts(diff.added, diff.removed))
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
            });
        let waiting = thread.queued_prompt().map(|text| QueuedRow {
            text: SharedString::from(text.to_string()),
            note: "Sent when this turn ends",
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
                    this.child(
                        section_rows("thread-queue-messages")
                            .children(queued.iter().enumerate().map(render_queued_row)),
                    )
                })
                .into_any_element(),
        )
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

fn render_queued_row((index, row): (usize, &QueuedRow)) -> impl IntoElement {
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
            div().flex_1().min_w_0().child(
                Label::new(row.text.clone())
                    .size(LabelSize::Small)
                    .single_line()
                    .truncate(),
            ),
        )
        .child(
            Label::new(row.note)
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
}
