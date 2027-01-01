use collections::HashSet;
use editor::Editor;
use gpui::{App, Entity};
use language::{Bias, Point, ToOffset as _, ToPoint as _};
use multi_buffer::{Anchor, MultiBufferSnapshot};

use super::super::changes_view::ChangesView;
use super::DiffNote;

/// The anchor in `snapshot` of the line `buffer_row` of `buffer_id`, when
/// that row still holds `line_text`. In Unified the old line is a deleted
/// hunk: its multibuffer point carries the base-text anchor.
pub(super) fn rebuilt_anchor(
    snapshot: &MultiBufferSnapshot,
    buffer_id: language::BufferId,
    buffer_row: u32,
    line_text: &str,
) -> Option<Anchor> {
    let buffer = snapshot.buffer_for_id(buffer_id)?;
    if buffer.max_point().row < buffer_row {
        return None;
    }
    let row_start = Point::new(buffer_row, 0);
    let row_text: String = buffer
        .text_for_range(row_start..Point::new(buffer_row, buffer.line_len(buffer_row)))
        .collect();
    if row_text != line_text {
        return None;
    }
    let text_anchor = buffer.anchor_at(row_start.to_offset(&buffer.text), Bias::Right);
    if let Some(anchor) = snapshot.anchor_in_excerpt(text_anchor) {
        return Some(anchor);
    }
    // Deleted hunk: find its multibuffer point within this buffer's
    // excerpts and anchor there; the anchor picks up the diff-base position
    // from the transform at that point.
    for excerpt in snapshot.excerpts_for_buffer(buffer_id) {
        let start: Point = excerpt.context.start.to_point(buffer);
        let end: Point = excerpt.context.end.to_point(buffer);
        if buffer_row < start.row || buffer_row > end.row {
            continue;
        }
        let mut row = start.row;
        while row <= end.row {
            let point = Point::new(row, 0);
            if let Some((at, buffer_point)) = snapshot.point_to_buffer_point(point)
                && at.remote_id() == buffer_id
                && buffer_point.row == buffer_row
            {
                return Some(snapshot.anchor_at(point, Bias::Right));
            }
            row += 1;
        }
    }
    None
}

pub(super) fn migrate_note(
    note: &mut DiffNote,
    rhs: &Entity<Editor>,
    lhs: Option<&Entity<Editor>>,
    hosts: &[Entity<Editor>],
    cx: &mut App,
) {
    if note.editor.is_some() {
        return;
    }
    let Some(buffer_id) = note.note_buffer_id else {
        return;
    };
    let target = if note.old_version {
        lhs.cloned().unwrap_or_else(|| rhs.clone())
    } else {
        rhs.clone()
    };
    if note.host == target && hosts.iter().any(|candidate| candidate == &note.host) {
        let snapshot = target.read(cx).buffer().read(cx).snapshot(cx);
        if note.anchor.is_valid(&snapshot) {
            return;
        }
        // The line is not in this column (e.g. an unchanged old line in
        // Unified): do not rescan on every sync.
        if note.failed_migration == Some((target.entity_id(), buffer_id)) {
            return;
        }
    }
    if let Some(block_id) = note.block_id.take() {
        let old_host = note.host.clone();
        old_host.update(cx, |editor, cx| {
            editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
        });
    }
    note.edit_handle = None;
    note.delete_handle = None;
    let snapshot = target.read(cx).buffer().read(cx).snapshot(cx);
    let rebuilt = rebuilt_anchor(&snapshot, buffer_id, note.buffer_row, &note.line_text);
    note.host = target;
    match rebuilt {
        Some(anchor) => {
            note.anchor = anchor;
            note.failed_migration = None;
            note.outdated = false;
        }
        None => {
            note.failed_migration = Some((note.host.entity_id(), buffer_id));
            note.outdated = true;
        }
    }
}

pub(super) fn migrate_notes(view: &mut ChangesView, hosts: &[Entity<Editor>], cx: &mut App) {
    let (rhs, lhs) = {
        let splittable = view.editor().read(cx);
        (
            splittable.rhs_editor().clone(),
            splittable.lhs_editor().cloned(),
        )
    };
    for note in &mut view.diff_notes.notes {
        migrate_note(note, &rhs, lhs.as_ref(), hosts, cx);
    }
}
