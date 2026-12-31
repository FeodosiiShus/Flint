use std::ops::Range;

use gpui::Context;
use text::ToPoint as _;

use super::{
    AutoIndentExclusion, AutoindentMode, AutoindentRequestEntry, Buffer, BufferSnapshot,
    indent_size_for_text,
};

pub(super) fn autoindent_entry(
    buffer: &Buffer,
    before_edit: &BufferSnapshot,
    mode: &AutoindentMode,
    autoindent_exclusion: AutoIndentExclusion,
    ix: usize,
    range: Range<usize>,
    new_text: &str,
    delta: &mut isize,
    cx: &mut Context<Buffer>,
) -> AutoindentRequestEntry {
    let new_text_length = new_text.len();
    let old_start = range.start.to_point(before_edit);
    let old_end = range.end.to_point(before_edit);
    let new_start = (*delta + range.start as isize) as usize;
    let range_len = range.end - range.start;
    *delta += new_text_length as isize - range_len as isize;

    // Decide what range of the insertion to auto-indent, and whether
    // the first line of the insertion should be considered a newly-inserted line
    // or an edit to an existing line.
    let mut range_of_insertion_to_indent = 0..new_text_length;
    let mut first_line_is_new = true;

    let old_line_start = before_edit.indent_size_for_line(old_start.row).len;
    let old_line_end = before_edit.line_len(old_start.row);

    if old_start.column > old_line_start {
        first_line_is_new = false;
    }

    if !new_text.contains('\n') && (old_end.row == old_start.row || old_line_end == old_line_start)
    {
        first_line_is_new = false;
    }

    // When the insertion introduces a line boundary, exclude
    // the adjacent pre-existing line from auto-indentation.
    match autoindent_exclusion {
        AutoIndentExclusion::PrecedingLine => {
            if new_text.starts_with('\n') {
                range_of_insertion_to_indent.start += 1;
                first_line_is_new = true;
            }
        }
        AutoIndentExclusion::FollowingLine => {
            if new_text.ends_with('\n') {
                range_of_insertion_to_indent.end -= 1;
                first_line_is_new = true;
            }
        }
    }

    let mut original_indent_column = None;
    if let AutoindentMode::Block {
        original_indent_columns,
    } = &mode
    {
        original_indent_column = Some(if new_text.starts_with('\n') {
            indent_size_for_text(
                new_text
                    .get(range_of_insertion_to_indent.clone())
                    .unwrap_or("")
                    .chars(),
            )
            .len
        } else {
            original_indent_columns
                .get(ix)
                .copied()
                .flatten()
                .unwrap_or_else(|| {
                    indent_size_for_text(
                        new_text
                            .get(range_of_insertion_to_indent.clone())
                            .unwrap_or("")
                            .chars(),
                    )
                    .len
                })
        });

        // Avoid auto-indenting the line after the edit.
        if new_text
            .get(range_of_insertion_to_indent.clone())
            .is_some_and(|s| s.ends_with('\n'))
        {
            range_of_insertion_to_indent.end -= 1;
        }
    }

    AutoindentRequestEntry {
        only_explicit_outdents: matches!(mode, AutoindentMode::PreserveSingleLine)
            && old_start.row == old_end.row
            && !new_text.contains('\n'),
        original_indent_column,
        old_row: if first_line_is_new {
            None
        } else {
            Some(old_start.row)
        },
        indent_size: before_edit.language_indent_size_at(range.start, cx),
        range: buffer.anchor_before(new_start + range_of_insertion_to_indent.start)
            ..buffer.anchor_after(new_start + range_of_insertion_to_indent.end),
    }
}
