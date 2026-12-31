use std::ops::Range;

use crate::MarkdownElementBuilder;

impl MarkdownElementBuilder {
    pub(crate) fn push_folded_code_block_text(&mut self, text: &str, source_range: Range<usize>) {
        let Some(remaining_lines) = self.remaining_folded_code_block_lines.as_mut() else {
            self.push_text(text, source_range);
            return;
        };
        if *remaining_lines == 0 {
            return;
        }
        let end = super::first_lines_end(text, *remaining_lines);
        let Some(visible) = text.get(..end) else {
            return;
        };
        *remaining_lines -= visible.matches('\n').count();
        let source_end = source_range.start + end.min(source_range.len());
        let visible_range = source_range.start..source_end;
        self.push_text(visible, visible_range);
    }
}
