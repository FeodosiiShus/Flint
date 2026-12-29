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
        let cards = self.file_cards(&format!("answer-{index}"), &files, is_typing, cx);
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
        let content = div().w_full().min_w_0().overflow_hidden().child(answer);
        let message = if starts_with_code_block(text) {
            content
        } else {
            let copied = markdown.downgrade();
            copyable(
                format!("answer-{}", markdown.entity_id()),
                content,
                move |cx| {
                    copied
                        .read_with(cx, |markdown, _| markdown.source().to_string())
                        .unwrap_or_default()
                },
                cx,
            )
        };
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
        let directory = self.thread.read(cx).working_directory().to_path_buf();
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
        let cards = self.file_cards(&format!("tool-{}", tool.id), &files, is_running, cx);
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
            .update(text, thread.answer_files(index), thread.working_directory())
    }

    fn file_cards(
        &self,
        prefix: &str,
        files: &[AgentFile],
        is_typing: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        file_cards::render_file_cards(prefix, files, is_typing, cx.weak_entity())
    }
}

pub(super) fn starts_with_code_block(source: &str) -> bool {
    'lines: for raw_line in source.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut rest = line;
        loop {
            let (columns, index) = leading_indentation(rest);
            let content = &rest[index..];
            if content.is_empty() {
                continue 'lines;
            }
            if columns >= 4 {
                return true;
            }
            if let Some(after) = content.strip_prefix('>') {
                rest = strip_one_space_or_tab(after);
                continue;
            }
            if let Some(after) = strip_list_marker(content) {
                rest = after;
                continue;
            }
            return is_fence_start(content);
        }
    }
    false
}

fn leading_indentation(line: &str) -> (usize, usize) {
    let mut columns = 0usize;
    let mut index = 0usize;
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += 4 - columns % 4,
            _ => break,
        }
        index += 1;
    }
    (columns, index)
}

fn strip_one_space_or_tab(text: &str) -> &str {
    match text.as_bytes().first().copied() {
        Some(b' ' | b'\t') => &text[1..],
        _ => text,
    }
}

fn strip_list_marker(content: &str) -> Option<&str> {
    let bytes = content.as_bytes();
    let marker_len = match bytes.first().copied()? {
        b'-' | b'+' | b'*' => 1,
        b'0'..=b'9' => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if digits > 9 {
                return None;
            }
            if !matches!(bytes.get(digits).copied(), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    let rest = &content[marker_len..];
    match rest.as_bytes().first().copied() {
        None => Some(rest),
        Some(b' ' | b'\t') => Some(&rest[1..]),
        Some(_) => None,
    }
}

fn is_fence_start(content: &str) -> bool {
    let Some(fence) = content.bytes().next() else {
        return false;
    };
    if !matches!(fence, b'`' | b'~') {
        return false;
    }
    let count = content.bytes().take_while(|byte| *byte == fence).count();
    count >= 3 && (fence != b'`' || !content[count..].contains('`'))
}
