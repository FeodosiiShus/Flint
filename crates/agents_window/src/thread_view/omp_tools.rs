//! omp's tool calls drawn the way its terminal draws them.

use gpui::{AnyElement, FontWeight};
use ui::prelude::*;

use crate::thread::omp::{OmpToolBody, TodoStatus};

/// How many lines of a file or a search a tool shows before it cuts them.
const MAX_SHOWN_LINES: usize = 80;

fn code_block(cx: &App) -> Div {
    v_flex()
        .w_full()
        .min_w_0()
        .max_h(px(360.))
        .p_3()
        .gap_1()
        .rounded_md()
        .bg(cx.theme().colors().editor_background.opacity(0.7))
        .font_buffer(cx)
        .text_size(px(13.))
        .line_height(relative(1.45))
        .overflow_hidden()
}

/// The body of an omp tool, or `None` when it reads as every agent's.
pub(super) fn render_body(body: &OmpToolBody, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    let element = match body {
        OmpToolBody::Default => return None,
        OmpToolBody::Command { command, output } => code_block(cx)
            .gap_2()
            .debug_selector(|| "omp-command".into())
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .items_start()
                    .child(div().flex_none().text_color(colors.text_accent).child("$"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(colors.text)
                            .child(command.clone()),
                    ),
            )
            .when_some(output.clone(), |this, output| {
                let lines = output.lines().collect::<Vec<_>>();
                // The end of a command's output usually says how it went.
                let skipped = lines.len().saturating_sub(MAX_SHOWN_LINES);
                let shown = lines.get(skipped..).unwrap_or_default().join("\n");
                this.when(skipped > 0, |this| {
                    this.child(
                        div()
                            .text_color(colors.text_placeholder)
                            .child(format!("… {skipped} earlier lines")),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(colors.text_muted)
                        .child(shown),
                )
            })
            .into_any_element(),
        OmpToolBody::Lines(lines) => {
            let hidden = lines.len().saturating_sub(MAX_SHOWN_LINES);
            let gutter = lines
                .iter()
                .filter_map(|line| line.number)
                .max()
                .map(|number| number.to_string().len())
                .unwrap_or(0);
            code_block(cx)
                .debug_selector(|| "omp-lines".into())
                .children(lines.iter().take(MAX_SHOWN_LINES).map(|line| {
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .items_start()
                        .when_some(line.number, |this, number| {
                            this.child(
                                div()
                                    .flex_none()
                                    .text_color(colors.text_placeholder)
                                    .child(format!("{number:>gutter$}")),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .text_color(colors.text_muted)
                                .child(line.text.clone()),
                        )
                }))
                .when(hidden > 0, |this| {
                    this.child(
                        div()
                            .text_color(colors.text_placeholder)
                            .child(format!("… {hidden} more lines")),
                    )
                })
                .into_any_element()
        }
        OmpToolBody::Files(files) => {
            let hidden = files.len().saturating_sub(MAX_SHOWN_LINES);
            code_block(cx)
                .debug_selector(|| "omp-files".into())
                .children(files.iter().take(MAX_SHOWN_LINES).map(|file| {
                    div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(colors.text_muted)
                        .child(file.clone())
                }))
                .when(hidden > 0, |this| {
                    this.child(
                        div()
                            .text_color(colors.text_placeholder)
                            .child(format!("… {hidden} more files")),
                    )
                })
                .into_any_element()
        }
        OmpToolBody::Todo(phases) => {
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
                .rounded_md()
                .bg(colors.element_background.opacity(0.35))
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
                                .debug_selector(move || {
                                    format!("omp-todo-task-{phase_index}-{task_index}")
                                })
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
        OmpToolBody::Answers(answers) => v_flex()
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
            .into_any_element(),
        OmpToolBody::Sources(sources) => v_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .children(sources.iter().enumerate().map(|(index, source)| {
                let url = source.url.clone();
                let title = if source.title.is_empty() {
                    source.url.clone()
                } else {
                    source.title.clone()
                };
                Button::new(("omp-source", index), title)
                    .style(ButtonStyle::Transparent)
                    .label_size(LabelSize::Small)
                    .tooltip(ui::Tooltip::text(url.clone()))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }))
            .into_any_element(),
    };
    Some(element)
}
