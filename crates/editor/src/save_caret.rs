//! Keeps carets where the user left them across a save that formats.
//!
//! Formatting on save can delete the spaces in front of a caret, and adding the
//! final newline can move a caret at the end of the file behind that newline.
//! Remembering where each caret stood before the format, and putting the spaces
//! and carets back right after it, covers every formatter, `format_on_save`
//! mode and line ending without teaching any of them about carets.

use std::{ops::Range, sync::Arc};

use collections::HashSet;
use gpui::{App, Context, Entity, Window};
use language::{
    Buffer, Point, ToOffset as _, ToPoint as _,
    language_settings::{FormatOnSave, LanguageSettings},
};
use multi_buffer::{
    Anchor as MultiBufferAnchor, MultiBuffer, MultiBufferOffset, MultiBufferSnapshot,
    ToOffset as _, ToPoint as _,
};
use project::{git_store::GitStore, lsp_store::FormatTrigger};
use text::Selection;

use crate::{Editor, FormatTarget, SelectionEffects, ToOffset as _};

/// One caret in the buffer being saved, remembered before the format runs.
#[derive(Clone, Debug)]
struct RememberedCaret {
    selection_id: usize,
    /// The caret before the format, biased to the left so text the format adds
    /// at that spot, such as the final newline, stays behind it.
    before: MultiBufferAnchor,
    /// The caret's row in its buffer.
    row: u32,
    /// The spaces in front of the caret, as they stood. Empty on a save the
    /// user asked for, which still removes them.
    spaces: Arc<str>,
    /// The line in front of those spaces, trimmed. The spaces are put back
    /// only when the line still ends with this before the caret's spot, so a
    /// line the format rewrote, or one the user typed over meanwhile, is left
    /// alone.
    prefix: Arc<str>,
    /// Whether the caret was at the end of the buffer.
    at_buffer_end: bool,
}

/// The carets a save may not move or strip.
#[derive(Clone, Debug, Default)]
pub(crate) struct SaveCaretProtection {
    buffer: Option<Entity<Buffer>>,
    carets: Vec<RememberedCaret>,
}

impl SaveCaretProtection {
    /// The protection for one save: nothing when the save does not format,
    /// otherwise the carets remembered before the format, keeping their
    /// spaces only when the save was not asked for.
    pub(crate) fn for_save(editor: &Editor, format: bool, autosave: bool, cx: &App) -> Self {
        if format {
            Self::remember(editor, autosave, cx)
        } else {
            Self::default()
        }
    }

    /// Remembers every caret in the editor's singleton buffer. `keep_spaces`
    /// is false for a save the user asked for, which still removes the spaces;
    /// a caret at the end of the file is remembered either way.
    pub(crate) fn remember(editor: &Editor, keep_spaces: bool, cx: &App) -> Self {
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let Some(buffer_snapshot) = snapshot.as_singleton() else {
            return Self::default();
        };
        let Some(buffer) = editor.buffer().read(cx).buffer(buffer_snapshot.remote_id()) else {
            return Self::default();
        };

        let buffer_len = buffer_snapshot.len();
        let mut carets = Vec::new();
        for selection in editor.selections.disjoint_anchors() {
            if selection.start != selection.end {
                continue;
            }
            let Some((text_head, _)) = snapshot.anchor_to_buffer_anchor(selection.head()) else {
                continue;
            };
            let offset = text_head.to_offset(buffer_snapshot);
            let at_buffer_end = offset == buffer_len;
            if !keep_spaces && !at_buffer_end {
                continue;
            }
            let before = snapshot.anchor_before(MultiBufferOffset(offset));
            let row = buffer_snapshot.offset_to_point(offset).row;
            let spaces = if keep_spaces {
                trailing_spaces_in_front(buffer_snapshot, offset)
            } else {
                Arc::from("")
            };
            let prefix = trimmed_prefix(buffer_snapshot, offset, spaces.len());
            carets.push(RememberedCaret {
                selection_id: selection.id,
                before,
                row,
                spaces,
                prefix,
                at_buffer_end,
            });
        }

        Self {
            buffer: Some(buffer),
            carets,
        }
    }

    /// Puts back the spaces a format removed from caret lines, in the same undo
    /// step as the format, and moves end-of-file carets in front of the final
    /// newline. A line that is gone, or that the format rewrote beyond trimming
    /// its trailing spaces, is left as the format left it.
    pub(crate) fn restore(
        &self,
        editor: &mut Editor,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        if self.carets.is_empty() {
            return;
        }
        let Some(buffer) = self.buffer.clone() else {
            return;
        };

        self.restore_spaces(editor, &buffer, cx);
        self.restore_end_carets(editor, window, cx);
    }

    fn restore_spaces(&self, editor: &Editor, buffer: &Entity<Buffer>, cx: &mut Context<Editor>) {
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let Some(buffer_snapshot) = snapshot.as_singleton() else {
            return;
        };
        let edits = space_edits(&self.carets, &snapshot, buffer_snapshot);
        if edits.is_empty() {
            return;
        }
        let format_transaction = buffer.read_with(cx, |buffer, _| {
            buffer.peek_undo_stack().map(|entry| entry.transaction_id())
        });
        buffer.update(cx, |buffer, cx| {
            buffer.start_transaction();
            buffer.edit(edits, None, cx);
            if let Some(restored) = buffer.end_transaction(cx)
                && let Some(format) = format_transaction
                && restored != format
            {
                buffer.merge_transactions(restored, format);
            }
        });
    }

    fn restore_end_carets(
        &self,
        editor: &mut Editor,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        if !self.carets.iter().any(|caret| caret.at_buffer_end) {
            return;
        }
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let Some(buffer_snapshot) = snapshot.as_singleton() else {
            return;
        };
        let mut restored_any = false;
        let selections = editor
            .selections
            .disjoint_anchors()
            .iter()
            .map(|selection| {
                let Some(caret) = self
                    .carets
                    .iter()
                    .find(|caret| caret.selection_id == selection.id && caret.at_buffer_end)
                else {
                    return *selection;
                };
                if selection.start != selection.end {
                    return *selection;
                }
                // A caret at the end of the file is a right-biased anchor that
                // the format's final newline drags with it. Move it back in
                // front of that newline, behind the spaces put back. Only move
                // it when it sits at the start of the last row, past its line,
                // so a caret the user moved meanwhile is left alone.
                let head_offset = selection.head().to_offset(&snapshot);
                let head_point = buffer_snapshot.offset_to_point(head_offset.0);
                let last_row = buffer_snapshot.max_point().row;
                if head_point.row != last_row || head_point.column != 0 {
                    return *selection;
                }
                let before_offset = caret.before.to_offset(&snapshot);
                let restored_offset = before_offset.0 + caret.spaces.len();
                if restored_offset > buffer_snapshot.len() {
                    return *selection;
                }
                let restored_point = buffer_snapshot.offset_to_point(restored_offset);
                if restored_point.row != caret.row {
                    return *selection;
                }
                let restored_anchor = snapshot.anchor_after(restored_point);
                restored_any = true;
                Selection {
                    start: restored_anchor,
                    end: restored_anchor,
                    ..*selection
                }
            })
            .collect::<Vec<_>>();
        if restored_any {
            let restored = selections;
            editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                selections.select_anchors_unexpanded(restored);
            });
        }
    }
}

fn trimmed_prefix(
    buffer_snapshot: &language::BufferSnapshot,
    caret_offset: usize,
    spaces_len: usize,
) -> Arc<str> {
    let Some(prefix_end) = caret_offset.checked_sub(spaces_len) else {
        return Arc::from("");
    };
    let point = buffer_snapshot.offset_to_point(prefix_end);
    if point.row > buffer_snapshot.max_point().row {
        return Arc::from("");
    }
    let line_start = buffer_snapshot.point_to_offset(Point::new(point.row, 0));
    if prefix_end < line_start {
        return Arc::from("");
    }
    Arc::from(
        buffer_snapshot
            .text_for_range(line_start..prefix_end)
            .collect::<String>()
            .as_str(),
    )
}

fn trailing_spaces_in_front(
    buffer_snapshot: &language::BufferSnapshot,
    caret_offset: usize,
) -> Arc<str> {
    let point = buffer_snapshot.offset_to_point(caret_offset);
    if point.row > buffer_snapshot.max_point().row {
        return Arc::from("");
    }
    let line_start = buffer_snapshot.point_to_offset(Point::new(point.row, 0));
    if caret_offset < line_start {
        return Arc::from("");
    }
    let prefix = buffer_snapshot
        .text_for_range(line_start..caret_offset)
        .collect::<String>();
    let trailing: String = prefix
        .chars()
        .rev()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Arc::from(trailing.as_str())
}

/// Inserts at every caret the spaces the format removed in front of it. The
/// remembered left-biased anchor still resolves to where the caret stood, so
/// the spaces land there even when the format moved lines around. A caret
/// whose spaces are still there, because the format kept them, is skipped, as
/// is a second caret on a line whose spaces were already put back.
fn space_edits(
    carets: &[RememberedCaret],
    snapshot: &MultiBufferSnapshot,
    buffer_snapshot: &language::BufferSnapshot,
) -> Vec<(Range<usize>, Arc<str>)> {
    let mut edits: Vec<(Range<usize>, Arc<str>)> = Vec::new();
    let mut done_at: Vec<usize> = Vec::new();
    for caret in carets {
        if caret.spaces.is_empty() {
            continue;
        }
        let Some((text_anchor, _)) = snapshot.anchor_to_buffer_anchor(caret.before) else {
            continue;
        };
        let insert_at = text_anchor.to_offset(buffer_snapshot);
        if done_at.contains(&insert_at) {
            continue;
        }
        if insert_at > buffer_snapshot.len() {
            continue;
        }
        let point = buffer_snapshot.offset_to_point(insert_at);
        let line_start = buffer_snapshot.point_to_offset(Point::new(point.row, 0));
        if insert_at < line_start {
            continue;
        }
        let before = buffer_snapshot
            .text_for_range(line_start..insert_at)
            .collect::<String>();
        if before.ends_with(caret.spaces.as_ref()) {
            continue;
        }
        if before.trim_end_matches([' ', '\t']) != caret.prefix.as_ref() {
            continue;
        }
        done_at.push(insert_at);
        edits.push((insert_at..insert_at, caret.spaces.clone()));
    }
    edits
}

/// Decides what to format based on the `format_on_save` settings of the saved buffers.
///
/// In the modifications modes, only lines with unstaged changes are formatted.
/// When no git diff is available for a buffer, `modifications` skips formatting while `modifications_if_available`
/// falls back to formatting entire buffers.
/// When a diff is available but empty, nothing is formatted in either mode.
pub(crate) fn compute_format_target(
    buffers: &HashSet<Entity<Buffer>>,
    trigger: FormatTrigger,
    multi_buffer: &Entity<MultiBuffer>,
    git_store: &Entity<GitStore>,
    cx: &App,
) -> Option<FormatTarget> {
    if trigger == FormatTrigger::Manual {
        return Some(FormatTarget::Buffers(buffers.clone()));
    }

    let multi_buffer_snapshot = multi_buffer.read(cx).snapshot(cx);
    let git_store = git_store.read(cx);

    let mut fall_back_to_full_format = false;
    let mut modified_ranges: Vec<Range<Point>> = Vec::new();

    for buffer_entity in buffers.iter() {
        let buffer = buffer_entity.read(cx);
        let settings = LanguageSettings::for_buffer(buffer, cx);
        match settings.format_on_save {
            FormatOnSave::On | FormatOnSave::Off => {
                return Some(FormatTarget::Buffers(buffers.clone()));
            }
            FormatOnSave::Modifications | FormatOnSave::ModificationsIfAvailable => {}
        }

        let Some(diff_snapshot) = git_store
            .get_unstaged_diff(buffer.remote_id(), cx)
            .map(|diff| diff.read(cx).snapshot(cx))
        else {
            if settings.format_on_save == FormatOnSave::ModificationsIfAvailable {
                fall_back_to_full_format = true;
            }
            continue;
        };

        let anchor_ranges = compute_modified_ranges(&buffer.snapshot(), &diff_snapshot);
        let flat_anchors = anchor_ranges
            .iter()
            .flat_map(|range| [range.start, range.end])
            .collect::<Vec<_>>();
        let multi_buffer_anchors =
            multi_buffer_snapshot.text_anchors_to_visible_anchors(flat_anchors);
        for pair in multi_buffer_anchors.chunks_exact(2) {
            let (Some(start), Some(end)) = (&pair[0], &pair[1]) else {
                continue;
            };
            modified_ranges
                .push(start.to_point(&multi_buffer_snapshot)..end.to_point(&multi_buffer_snapshot));
        }
    }

    if fall_back_to_full_format {
        Some(FormatTarget::Buffers(buffers.clone()))
    } else if modified_ranges.is_empty() {
        None
    } else {
        Some(FormatTarget::Ranges(modified_ranges))
    }
}

/// Computes the buffer ranges that have unstaged changes, expanded to full lines and
/// with adjacent hunks merged, for use with format-on-save. An empty result means the
/// buffer has no formattable modifications.
pub(crate) fn compute_modified_ranges(
    buffer_snapshot: &language::BufferSnapshot,
    diff_snapshot: &buffer_diff::BufferDiffSnapshot,
) -> Vec<Range<text::Anchor>> {
    let mut merged: Vec<Range<text::Anchor>> = Vec::new();
    for hunk in diff_snapshot.hunks(buffer_snapshot) {
        let range = hunk.buffer_range;
        if range.start.cmp(&range.end, buffer_snapshot).is_eq() {
            // Deletion-only hunks produce no buffer content to format.
            continue;
        }
        let start_point = range.start.to_point(buffer_snapshot);
        let end_point = range.end.to_point(buffer_snapshot);
        let start_row = start_point.row;
        let end_row = if end_point.column == 0 && end_point.row > start_point.row {
            end_point.row - 1
        } else {
            end_point.row
        };
        let line_start = text::Point::new(start_row, 0);
        let line_end = text::Point::new(end_row, buffer_snapshot.line_len(end_row));
        let expanded =
            buffer_snapshot.anchor_before(line_start)..buffer_snapshot.anchor_after(line_end);

        if let Some(last) = merged.last_mut() {
            let last_end_point = last.end.to_point(buffer_snapshot);
            if start_row <= last_end_point.row + 1 {
                if expanded.end.to_point(buffer_snapshot) > last_end_point {
                    last.end = expanded.end;
                }
                continue;
            }
        }
        merged.push(expanded);
    }
    merged
}
