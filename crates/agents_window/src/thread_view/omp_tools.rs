//! omp's tool calls drawn the way its terminal draws them.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, FontWeight, WeakEntity};
use serde_json::Value;
use ui::{ButtonLink, Spinner, prelude::*};

use super::{links, named, timeline::Timeline};
use crate::text_style::{AgentText, StyledAgentText as _};
use crate::thread::{
    ToolEntry,
    omp::{Answer, Source, TodoPhase, TodoStatus},
};

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlannedSubagent {
    pub(super) name: SharedString,
    pub(super) task: SharedString,
}

fn planned_subagent_text(value: &Value, key: &str) -> Option<SharedString> {
    let text = value.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| SharedString::from(text.to_string()))
}

pub(super) fn planned_subagents(tool: &ToolEntry) -> Vec<PlannedSubagent> {
    if tool.tool_name.as_deref() != Some("task") {
        return Vec::new();
    }
    let Some(input) = tool.raw_input.as_ref() else {
        return Vec::new();
    };
    match input.get("tasks").and_then(Value::as_array) {
        Some(tasks) => tasks.iter().filter_map(planned_subagent).collect(),
        None => planned_subagent(input).into_iter().collect(),
    }
}

fn planned_subagent(task: &Value) -> Option<PlannedSubagent> {
    let name = planned_subagent_text(task, "name")
        .or_else(|| planned_subagent_text(task, "agent"))
        .unwrap_or_default();
    let description = planned_subagent_text(task, "assignment")
        .or_else(|| planned_subagent_text(task, "description"))
        .or_else(|| planned_subagent_text(task, "task"))
        .unwrap_or_default();
    (!name.is_empty() || !description.is_empty()).then_some(PlannedSubagent {
        name,
        task: description,
    })
}

pub(super) fn render_todo(phases: &[TodoPhase], cx: &App) -> AnyElement {
    let strong = Color::Custom(ui::strong_text(cx));
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .debug_selector(|| "omp-todo".into())
        .children(phases.iter().enumerate().map(|(phase_index, phase)| {
            let phase_done = phase
                .tasks
                .iter()
                .filter(|task| task.status == TodoStatus::Completed)
                .count();
            v_flex()
                .w_full()
                .min_w_0()
                .debug_selector(move || format!("omp-todo-phase-{phase_index}"))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .h(px(24.))
                        .gap(px(8.))
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .debug_selector(move || {
                                    format!("omp-todo-phase-name-{phase_index}")
                                })
                                .child(
                                    Label::new(phase.name.clone())
                                        .size(LabelSize::Default)
                                        .weight(FontWeight::SEMIBOLD)
                                        .color(strong)
                                        .truncate(),
                                ),
                        )
                        .child(
                            div().flex_none().child(
                                Label::new(format!("{phase_done}/{}", phase.tasks.len()))
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            ),
                        ),
                )
                .children(phase.tasks.iter().enumerate().map(|(task_index, task)| {
                    let mark = match task.status {
                        TodoStatus::Completed => Icon::new(IconName::TodoComplete)
                            .size(IconSize::Medium)
                            .color(Color::Placeholder)
                            .into_any_element(),
                        TodoStatus::InProgress => {
                            let id = SharedString::from(format!(
                                "omp-todo-spinner-{phase_index}-{task_index}"
                            ));
                            div()
                                .size(px(16.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Spinner::new(id).size(IconSize::Small).still())
                                .into_any_element()
                        }
                        TodoStatus::Pending => Icon::new(IconName::TodoPending)
                            .size(IconSize::Medium)
                            .color(Color::Muted)
                            .into_any_element(),
                        TodoStatus::Abandoned => Icon::new(IconName::Dash)
                            .size(IconSize::Medium)
                            .color(Color::Placeholder)
                            .into_any_element(),
                    };
                    let (text_color, struck) = match task.status {
                        TodoStatus::Completed | TodoStatus::Abandoned => {
                            (Color::Placeholder, task.status == TodoStatus::Abandoned)
                        }
                        TodoStatus::InProgress => (strong, false),
                        TodoStatus::Pending => (Color::Muted, false),
                    };
                    h_flex()
                        .debug_selector(move || format!("omp-todo-task-{phase_index}-{task_index}"))
                        .w_full()
                        .min_w_0()
                        .h(px(24.))
                        .gap(px(8.))
                        .items_center()
                        .child(mark)
                        .child(
                            Label::new(task.content.clone())
                                .flex_1()
                                .size(LabelSize::Default)
                                .color(text_color)
                                .truncate()
                                .when(struck, |label| label.strikethrough()),
                        )
                }))
        }))
        .into_any_element()
}

pub(super) fn render_answers(answers: &[Answer]) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .py(px(4.))
        .gap(px(12.))
        .children(answers.iter().map(|answer| {
            v_flex()
                .w_full()
                .min_w_0()
                .gap(px(2.))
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
        .gap(px(0.))
        .children(sources.iter().enumerate().map(|(index, source)| {
            let url = source.url.clone();
            let directory = PathBuf::from(directory);
            let timeline = timeline.cloned();
            let title = if source.title.is_empty() {
                source.url.clone()
            } else {
                source.title.clone()
            };
            let tooltip = ui::Tooltip::text(url.clone());
            h_flex()
                .w_full()
                .min_w_0()
                .h(px(24.))
                .gap(px(8.))
                .items_center()
                .child(
                    Icon::new(IconName::ToolWeb)
                        .size(IconSize::Medium)
                        .color(Color::Muted),
                )
                .child(named(
                    format!("{prefix}-source-{index}"),
                    ButtonLink::action(
                        SharedString::from(format!("{prefix}-source-{index}")),
                        title,
                        move |_, window, cx| match &timeline {
                            Some(timeline) if links::is_web_page(&url) => {
                                links::follow(&url, &directory, timeline, window, cx)
                            }
                            Some(_) | None => links::open(&url, &directory, window, cx),
                        },
                    )
                    .label_size(LabelSize::Default)
                    .tooltip(tooltip),
                ))
        }))
        .into_any_element()
}

pub(super) fn render_planned_subagents(
    prefix: &str,
    subagents: &[PlannedSubagent],
    cx: &App,
) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .agent_text(AgentText::Caption, cx)
        .debug_selector(|| "omp-planned-subagents".into())
        .children(subagents.iter().enumerate().map(|(index, subagent)| {
            let mut row = v_flex().w_full().min_w_0().gap(px(2.));
            if !subagent.name.is_empty() {
                row = row.child(named(
                    format!("{prefix}-subagent-{index}-name"),
                    Label::new(subagent.name.clone())
                        .size(LabelSize::Small)
                        .weight(FontWeight::SEMIBOLD),
                ));
            }
            if !subagent.task.is_empty() {
                row = row.child(named(
                    format!("{prefix}-subagent-{index}-task"),
                    Label::new(subagent.task.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ));
            }
            row
        }))
        .into_any_element()
}

#[cfg(test)]
mod todo_tests {
    use gpui::{Context, IntoElement, Render, TestAppContext, Window, px};

    use crate::thread::omp::{TodoPhase, TodoStatus, TodoTask};

    struct Todo(Vec<TodoPhase>);

    impl Render for Todo {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            super::render_todo(&self.0, cx)
        }
    }

    #[gpui::test]
    fn long_names_stay_inside_the_list_at_every_width(cx: &mut TestAppContext) {
        cx.update(|cx| {
            workspace::AppState::test(cx);
        });
        let long = "check how the forecast of every single day is worded ".repeat(8);
        let phases = vec![TodoPhase {
            name: long.clone().into(),
            tasks: vec![TodoTask {
                content: long.into(),
                status: TodoStatus::InProgress,
            }],
        }];
        let (_, cx) = cx.add_window_view(|_, _| Todo(phases));
        for width in [560., 720., 1512.] {
            cx.simulate_resize(gpui::size(px(width), px(800.)));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            for selector in ["omp-todo-phase-name-0", "omp-todo-task-0-0"] {
                let bounds = cx.debug_bounds(selector).expect("it is painted");
                assert!(
                    bounds.right() <= px(width) && bounds.size.height <= px(24.),
                    "{selector} at {width}: {bounds:?}"
                );
            }
        }
    }
}
