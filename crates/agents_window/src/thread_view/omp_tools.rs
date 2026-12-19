//! omp's tool calls drawn the way its terminal draws them.

use gpui::AnyElement;
use ui::prelude::*;

use crate::thread::omp::{OmpToolBody, TodoStatus};

/// How many lines of a file or a search a tool shows before it cuts them.
const MAX_SHOWN_LINES: usize = 80;

fn code_block(cx: &App) -> Div {
    v_flex()
        .w_full()
        .max_h(px(320.))
        .p_2()
        .rounded_md()
        .bg(cx.theme().colors().editor_background.opacity(0.7))
        .font_buffer(cx)
        .text_xs()
        .overflow_hidden()
}

/// The body of an omp tool, or `None` when it reads as every agent's.
pub(super) fn render_body(body: &OmpToolBody, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    let element = match body {
        OmpToolBody::Default => return None,
        OmpToolBody::Command { command, output } => code_block(cx)
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .items_start()
                    .child(div().text_color(colors.text_accent).child("$"))
                    .child(div().text_color(colors.text).child(command.clone())),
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
                .child(div().text_color(colors.text_muted).child(shown))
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
                .children(lines.iter().take(MAX_SHOWN_LINES).map(|line| {
                    h_flex()
                        .gap_2()
                        .when_some(line.number, |this, number| {
                            this.child(
                                div()
                                    .text_color(colors.text_placeholder)
                                    .child(format!("{number:>gutter$}")),
                            )
                        })
                        .child(div().text_color(colors.text_muted).child(line.text.clone()))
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
                .children(
                    files
                        .iter()
                        .take(MAX_SHOWN_LINES)
                        .map(|file| div().text_color(colors.text_muted).child(file.clone())),
                )
                .when(hidden > 0, |this| {
                    this.child(
                        div()
                            .text_color(colors.text_placeholder)
                            .child(format!("… {hidden} more files")),
                    )
                })
                .into_any_element()
        }
        OmpToolBody::Todo(phases) => v_flex()
            .gap_2()
            .children(phases.iter().map(|phase| {
                v_flex()
                    .gap_0p5()
                    .child(
                        Label::new(phase.name.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .children(phase.tasks.iter().map(|task| {
                        let (icon, color) = match task.status {
                            TodoStatus::Pending => (IconName::Circle, Color::Muted),
                            TodoStatus::InProgress => (IconName::ArrowRight, Color::Accent),
                            TodoStatus::Completed => (IconName::Check, Color::Success),
                            TodoStatus::Abandoned => (IconName::Dash, Color::Muted),
                        };
                        h_flex()
                            .gap_1p5()
                            .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                            .child(
                                Label::new(task.content.clone())
                                    .size(LabelSize::Small)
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
            .into_any_element(),
        OmpToolBody::Answers(answers) => v_flex()
            .gap_1()
            .children(answers.iter().map(|answer| {
                v_flex()
                    .child(
                        Label::new(answer.question.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(Label::new(answer.answer.clone()).size(LabelSize::Small))
            }))
            .into_any_element(),
        OmpToolBody::Sources(sources) => v_flex()
            .gap_0p5()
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
