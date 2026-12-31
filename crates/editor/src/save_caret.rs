//! Keeps carets where the user left them across a save that formats.
//!
//! Formatting on save can delete the spaces in front of a caret, and adding the
//! final newline can move a caret at the end of the file behind that newline.
//! Remembering where each caret stood before the format, and putting the spaces
//! and carets back right after it, works for any formatter, `format_on_save`
//! mode and line ending without teaching any of them about carets.

use std::{collections::BTreeMap, ops::Range};

use collections::HashSet;
use gpui::{App, Context, Entity, Window};
use language::{
    Buffer, BufferSnapshot, Point, ToOffset as _, ToPoint as _,
    language_settings::{FormatOnSave, LanguageSettings},
};
use multi_buffer::{MultiBuffer, MultiBufferOffset, ToOffset as _, ToPoint as _};
use project::{git_store::GitStore, lsp_store::FormatTrigger};
use text::{Selection, TransactionId};

use crate::{Editor, FormatTarget, SelectionEffects};

/// One caret in the buffer being saved, remembered before the format runs.
#[derive(Debug)]
struct RememberedCaret {
    selection_id: usize,
    /// The selection's own anchor. A caret that no longer has it was moved by
    /// the user while the format ran, and is left alone.
    head: text::Anchor,
    /// The caret before the format, biased to the left so text the format adds
    /// at that spot, such as the final newline, stays behind it.
    before: text::Anchor,
    /// The line breaks around the caret's line. A format that deletes the line
    /// deletes one of them.
    line_break_before: text::Anchor,
    line_break_after: text::Anchor,
    /// The spaces in front of a caret that ends its line. Empty on a save the
    /// user asked for, which still removes them.
    spaces: String,
    /// The line in front of those spaces. A line that no longer reads like
    /// this was rewritten.
    prefix: String,
    at_buffer_end: bool,
}

/// Where a caret belongs in the formatted buffer, and what it misses there.
struct CaretRestore<'a> {
    selection_id: usize,
    offset: usize,
    missing: &'a str,
}

/// The carets a save may not move or strip.
#[derive(Debug, Default)]
pub(crate) struct SaveCaretProtection {
    buffer: Option<Entity<Buffer>>,
    /// The buffer's version before the format, where its undo step starts.
    version: clock::Global,
    carets: Vec<RememberedCaret>,
}

impl SaveCaretProtection {
    /// Remembers every caret a save that formats could disturb. Only a save the
    /// user did not ask for (`autosave`) keeps spaces; a caret at the end of the
    /// file is remembered either way.
    pub(crate) fn for_save(editor: &Editor, format: bool, autosave: bool, cx: &App) -> Self {
        if !format {
            return Self::default();
        }
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let Some(buffer_snapshot) = snapshot.as_singleton() else {
            return Self::default();
        };
        let Some(buffer) = editor.buffer().read(cx).buffer(buffer_snapshot.remote_id()) else {
            return Self::default();
        };
        let text = buffer.read(cx).snapshot();
        let carets = editor
            .selections
            .disjoint_anchors()
            .iter()
            .filter(|selection| selection.start == selection.end)
            .filter_map(|selection| {
                let (head, _) = snapshot.anchor_to_buffer_anchor(selection.head())?;
                remember_caret(&text, selection.id, head, autosave)
            })
            .collect();

        Self {
            buffer: Some(buffer),
            version: text.version().clone(),
            carets,
        }
    }

    /// Puts back the spaces a format removed from caret lines, in the undo step
    /// of that format, and moves the carets back to where the user left them.
    pub(crate) fn restore(
        &self,
        editor: &mut Editor,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        let Some(buffer) = &self.buffer else {
            return;
        };
        let snapshot = buffer.read(cx).snapshot();
        let restores = self.restores(editor, &snapshot, cx);
        let mut inserts = BTreeMap::<usize, &str>::new();
        for restore in &restores {
            let insert = inserts.entry(restore.offset).or_default();
            if restore.missing.len() > insert.len() {
                *insert = restore.missing;
            }
        }
        // The format's undo step, also when the formatter failed after the trim.
        // Anything the user typed since starts from a later version.
        let format = buffer.read_with(cx, |buffer, _| {
            let last = buffer.peek_undo_stack()?.transaction_id();
            let transaction = buffer.get_transaction(last)?;
            (transaction.start == self.version).then_some(last)
        });
        insert_spaces(buffer, &inserts, format, cx);
        move_carets(editor, &restores, &inserts, window, cx);
        // A format keeps no selections for redo, and the anchors left from the
        // undo would fall behind the final newline again.
        if !restores.is_empty()
            && let Some(format) = format
            && let Some(selections) = editor.selection_history.transaction_mut(format)
        {
            selections.redo = Some(editor.selections.disjoint_anchors_arc());
        }
    }

    fn restores(
        &self,
        editor: &Editor,
        snapshot: &BufferSnapshot,
        cx: &App,
    ) -> Vec<CaretRestore<'_>> {
        let multi_buffer_snapshot = editor.buffer().read(cx).snapshot(cx);
        self.carets
            .iter()
            .filter(|caret| {
                editor
                    .selections
                    .disjoint_anchors()
                    .iter()
                    .any(|selection| {
                        selection.id == caret.selection_id
                            && multi_buffer_snapshot
                                .anchor_to_buffer_anchor(selection.head())
                                .is_some_and(|(head, _)| head == caret.head)
                    })
            })
            .filter_map(|caret| restore_of(caret, snapshot))
            .collect()
    }
}

fn line_around(snapshot: &BufferSnapshot, offset: usize) -> (usize, String, String) {
    let row = snapshot.offset_to_point(offset).row;
    let start = snapshot.point_to_offset(Point::new(row, 0));
    let end = snapshot.point_to_offset(Point::new(row, snapshot.line_len(row)));
    let before = snapshot.text_for_range(start..offset).collect();
    let after = snapshot.text_for_range(offset..end).collect();
    (start, before, after)
}

fn remember_caret(
    snapshot: &BufferSnapshot,
    selection_id: usize,
    head: text::Anchor,
    keep_spaces: bool,
) -> Option<RememberedCaret> {
    if !snapshot.can_resolve(&head) {
        return None;
    }
    let offset = head.to_offset(snapshot);
    let (line_start, before, after) = line_around(snapshot, offset);
    let prefix = before.trim_end_matches([' ', '\t']);
    let spaces = if keep_spaces && after.trim().is_empty() {
        before.strip_prefix(prefix).unwrap_or_default()
    } else {
        ""
    };
    let at_buffer_end = offset == snapshot.len();
    if spaces.is_empty() && !at_buffer_end {
        return None;
    }
    Some(RememberedCaret {
        selection_id,
        head,
        before: snapshot.anchor_before(offset),
        line_break_before: snapshot.anchor_before(line_start),
        line_break_after: snapshot.anchor_after(offset + after.len()),
        spaces: spaces.to_string(),
        prefix: prefix.to_string(),
        at_buffer_end,
    })
}

/// `None` when the caret's line is gone, or was rewritten and the caret is not
/// at the end of the file, where the final newline would still move it.
fn restore_of<'a>(
    caret: &'a RememberedCaret,
    snapshot: &BufferSnapshot,
) -> Option<CaretRestore<'a>> {
    if !caret.line_break_before.is_valid(snapshot) || !caret.line_break_after.is_valid(snapshot) {
        return None;
    }
    let offset = caret.before.to_offset(snapshot);
    let (_, before, after) = line_around(snapshot, offset);
    let kept = before.trim_end_matches([' ', '\t']);
    let same_line = kept == caret.prefix && after.trim().is_empty();
    if !same_line && !caret.at_buffer_end {
        return None;
    }
    let missing = if same_line {
        caret.spaces.get(before.len() - kept.len()..)
    } else {
        None
    };
    Some(CaretRestore {
        selection_id: caret.selection_id,
        offset,
        missing: missing.unwrap_or_default(),
    })
}

fn insert_spaces(
    buffer: &Entity<Buffer>,
    inserts: &BTreeMap<usize, &str>,
    format: Option<TransactionId>,
    cx: &mut Context<Editor>,
) {
    let edits = inserts
        .iter()
        .filter(|(_, spaces)| !spaces.is_empty())
        .map(|(&offset, &spaces)| (offset..offset, spaces))
        .collect::<Vec<_>>();
    if edits.is_empty() {
        return;
    }
    buffer.update(cx, |buffer, cx| {
        // Or the history would group the spaces with what the user just typed.
        buffer.finalize_last_transaction();
        buffer.start_transaction();
        buffer.edit(edits, None, cx);
        if let Some(restored) = buffer.end_transaction(cx) {
            match format {
                Some(format) => buffer.merge_transactions(restored, format),
                None => {
                    buffer.finalize_last_transaction();
                }
            }
        }
    });
}

fn move_carets(
    editor: &mut Editor,
    restores: &[CaretRestore<'_>],
    inserts: &BTreeMap<usize, &str>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let mut moved = false;
    let selections = editor
        .selections
        .disjoint_anchors()
        .iter()
        .map(|selection| {
            let restore = restores
                .iter()
                .find(|restore| restore.selection_id == selection.id);
            let Some(restore) = restore else {
                return *selection;
            };
            let inserted_above = inserts
                .range(..restore.offset)
                .map(|(_, spaces)| spaces.len())
                .sum::<usize>();
            let offset = MultiBufferOffset(restore.offset + inserted_above + restore.missing.len());
            if selection.head().to_offset(&snapshot) == offset {
                return *selection;
            }
            moved = true;
            let anchor = snapshot.anchor_after(offset);
            Selection {
                start: anchor,
                end: anchor,
                ..*selection
            }
        })
        .collect::<Vec<_>>();
    if moved {
        editor.change_selections(SelectionEffects::no_scroll(), window, cx, |collection| {
            collection.select_anchors_unexpanded(selections);
        });
    }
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
