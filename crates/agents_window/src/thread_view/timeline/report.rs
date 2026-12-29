use super::super::code_blocks::{MAX_SHOWN_LINES, PreparedOutput, render_output};
use super::*;
use crate::thread::{
    omp::{CommandReport, command_report},
    without_code_fence,
};

pub(super) fn is_plain_report(entries: &[ThreadEntry], harness: Harness, index: usize) -> bool {
    harness == Harness::Omp && command_report(entries, index) == Some(CommandReport::Plain)
}

pub(super) fn shown_report(text: &str) -> SharedString {
    PreparedOutput::new(without_code_fence(text).to_string().into(), MAX_SHOWN_LINES).shown
}

pub(super) fn sync_report_markdown(
    report_texts: &mut Vec<Option<Entity<Markdown>>>,
    row: usize,
    shown: SharedString,
    cx: &mut Context<Timeline>,
) -> Entity<Markdown> {
    match report_texts.get(row).and_then(Option::as_ref).cloned() {
        Some(markdown) => {
            if markdown.read(cx).source() != &shown {
                markdown.update(cx, |markdown, cx| markdown.replace(shown, cx));
            }
            markdown
        }
        None => {
            let markdown = cx.new(|cx| Markdown::new_text(shown.clone(), cx));
            if report_texts.len() <= row {
                report_texts.resize_with(row + 1, || None);
            }
            report_texts[row] = Some(markdown.clone());
            markdown
        }
    }
}

impl Timeline {
    pub(super) fn render_assistant(
        &self,
        index: usize,
        text: &str,
        markdown: &Entity<Markdown>,
        cx: &Context<Self>,
    ) -> AnyElement {
        if self.thread.read(cx).harness == Harness::Omp
            && let Some(report) = command_report(self.thread.read(cx).shown_entries(), index)
        {
            return match report {
                CommandReport::Markdown => self.render_answer(index, text, markdown, cx),
                CommandReport::Plain => {
                    let output = PreparedOutput::new(
                        without_code_fence(text).to_string().into(),
                        MAX_SHOWN_LINES,
                    );
                    div()
                        .w_full()
                        .child(render_output(
                            format!("report-{index}"),
                            &output,
                            self.report_texts
                                .get(index)
                                .and_then(Option::as_ref)
                                .cloned(),
                            false,
                            true,
                            cx,
                        ))
                        .into_any_element()
                }
            };
        }
        self.render_answer(index, text, markdown, cx)
    }
}
