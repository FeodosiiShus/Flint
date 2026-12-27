//! omp's tool calls drawn the way its terminal draws them.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, FontWeight, WeakEntity};
use ui::prelude::*;

use super::{links, named, timeline::Timeline};
use crate::thread::omp::{Answer, Source, TodoPhase, TodoStatus};

pub(super) fn render_todo(phases: &[TodoPhase], cx: &App) -> AnyElement {
    let total = phases.iter().map(|phase| phase.tasks.len()).sum::<usize>();
    let done = phases
        .iter()
        .flat_map(|phase| &phase.tasks)
        .filter(|task| task.status == TodoStatus::Completed)
        .count();
    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .p_2()
        .rounded(ui::GLASS_RADIUS_MEDIUM)
        .bg(ui::flat_card_fill(cx))
        .debug_selector(|| "omp-todo".into())
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    Icon::new(IconName::ListTodo)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(format!("{done} of {total} done"))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .children(phases.iter().enumerate().map(|(phase_index, phase)| {
            let phase_done = phase
                .tasks
                .iter()
                .filter(|task| task.status == TodoStatus::Completed)
                .count();
            v_flex()
                .w_full()
                .min_w_0()
                .gap_1()
                .debug_selector(move || format!("omp-todo-phase-{phase_index}"))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(
                            Label::new(phase.name.clone())
                                .size(LabelSize::Default)
                                .weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            Label::new(format!("{phase_done}/{}", phase.tasks.len()))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
                .children(phase.tasks.iter().enumerate().map(|(task_index, task)| {
                    let (icon, color) = match task.status {
                        TodoStatus::Pending => (IconName::Circle, Color::Muted),
                        TodoStatus::InProgress => (IconName::ArrowRight, Color::Accent),
                        TodoStatus::Completed => (IconName::Check, Color::Success),
                        TodoStatus::Abandoned => (IconName::Dash, Color::Muted),
                    };
                    h_flex()
                        .debug_selector(move || format!("omp-todo-task-{phase_index}-{task_index}"))
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .items_start()
                        .child(Icon::new(icon).size(IconSize::Small).color(color))
                        .child(
                            Label::new(task.content.clone())
                                .flex_1()
                                .size(LabelSize::Default)
                                .color(match task.status {
                                    TodoStatus::InProgress => Color::Default,
                                    _ => Color::Muted,
                                })
                                .when(task.status == TodoStatus::Abandoned, |label| {
                                    label.strikethrough()
                                }),
                        )
                }))
        }))
        .into_any_element()
}

pub(super) fn render_answers(answers: &[Answer]) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .children(answers.iter().map(|answer| {
            v_flex()
                .w_full()
                .min_w_0()
                .gap_0p5()
                .child(
                    Label::new(answer.question.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(Label::new(answer.answer.clone()).size(LabelSize::Default))
        }))
        .into_any_element()
}

pub(super) fn render_sources(
    prefix: &str,
    sources: &[Source],
    directory: &Path,
    timeline: Option<&WeakEntity<Timeline>>,
) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .children(sources.iter().enumerate().map(|(index, source)| {
            let url = source.url.clone();
            let directory = PathBuf::from(directory);
            let timeline = timeline.cloned();
            let title = if source.title.is_empty() {
                source.url.clone()
            } else {
                source.title.clone()
            };
            named(
                format!("{prefix}-source-{index}"),
                Button::new(
                    SharedString::from(format!("{prefix}-source-{index}")),
                    title,
                )
                .style(ButtonStyle::Transparent)
                .label_size(LabelSize::Small)
                .tooltip(ui::Tooltip::text(url.clone()))
                .on_click(move |_, window, cx| match &timeline {
                    Some(timeline) if links::is_web_page(&url) => {
                        links::follow(&url, &directory, timeline, window, cx)
                    }
                    Some(_) | None => links::open(&url, &directory, window, cx),
                }),
            )
        }))
        .into_any_element()
}
