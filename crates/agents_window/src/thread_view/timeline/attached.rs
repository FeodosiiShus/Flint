//! The pictures and file cards that come with answers and steps.

use super::*;
use crate::design::BLOCK_GAP;

impl Timeline {
    pub(super) fn render_answer(
        &self,
        index: usize,
        text: &str,
        markdown: &Entity<Markdown>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let images = self.thread.read(cx).answer_images(index);
        let pictures =
            (!images.is_empty()).then(|| render_pictures(&format!("answer-{index}"), images));
        let files = self.answer_files(index, text, markdown.entity_id(), cx);
        let thread = self.thread.read(cx);
        let is_typing = matches!(thread.status, ThreadStatus::Working { .. })
            && index + 1 == thread.shown_entries().len();
        let cards = self.file_cards(index, &format!("answer-{index}"), &files, is_typing, cx);
        let has_attachments = pictures.is_some() || cards.is_some();
        if text.is_empty() && has_attachments {
            return v_flex()
                .w_full()
                .gap(BLOCK_GAP)
                .children(pictures)
                .children(cards)
                .into_any_element();
        }
        let answer = self.agent_markdown(markdown, &self.markdown_style, cx);
        let copied = markdown.downgrade();
        let message = copyable(
            format!("answer-{}", markdown.entity_id()),
            div().w_full().min_w_0().overflow_hidden().child(answer),
            move |cx| {
                copied
                    .read_with(cx, |markdown, _| markdown.source().to_string())
                    .unwrap_or_default()
            },
            cx,
        );
        if !has_attachments {
            return message.into_any_element();
        }
        // A block, not a column: a column would measure the whole answer once more for
        // every frame.
        div()
            .w_full()
            .min_w_0()
            .child(message)
            .children(pictures)
            .children(cards.map(|cards| div().pt(BLOCK_GAP).child(cards)))
            .into_any_element()
    }

    /// A step, with cards for the files it came with below.
    pub(super) fn render_tool_and_files(
        &self,
        index: usize,
        tool: &ToolEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let step = self.render_tool(index, tool, window, cx);
        if !tool.has_files() {
            return step;
        }
        let directory = self.thread.read(cx).directory.clone();
        let files = file_cards::resolved(
            tool.files
                .iter()
                .chain(tool.reading(ToolEntry::sent_files).iter())
                .cloned(),
            &directory,
        );
        let is_running = matches!(
            tool.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        );
        let cards = self.file_cards(index, &format!("tool-{}", tool.id), &files, is_running, cx);
        v_flex()
            .w_full()
            .min_w_0()
            .gap(BLOCK_GAP)
            .child(step)
            .children(cards)
            .into_any_element()
    }

    /// The files of an answer: those that came with it, and those its text names.
    fn answer_files(
        &self,
        index: usize,
        text: &str,
        markdown: EntityId,
        cx: &App,
    ) -> Rc<[AgentFile]> {
        let thread = self.thread.read(cx);
        self.text_files
            .borrow_mut()
            .entry(markdown)
            .or_default()
            .update(text, thread.answer_files(index), &thread.directory)
    }

    fn file_cards(
        &self,
        row: usize,
        prefix: &str,
        files: &[AgentFile],
        is_typing: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        file_cards::render_file_cards(row, prefix, files, is_typing, cx.weak_entity())
    }
}
