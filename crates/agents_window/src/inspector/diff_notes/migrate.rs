use collections::HashSet;
use editor::Editor;
use gpui::{App, Entity};
use language::{Bias, Point, ToOffset as _};
use multi_buffer::{Anchor, MultiBufferSnapshot};

use super::super::changes_view::ChangesView;
use super::DiffNote;

/// The anchor in `snapshot` of the line `buffer_row` of `buffer_id`, when
/// that row still holds `line_text`. In Unified the old line is a deleted
/// hunk: its multibuffer point carries the base-text anchor. An
/// old-version note only ever matches rows of the old text: the main
/// buffer is never a candidate for it, so a repeated line (`}`, blank)
/// at the same row number in the new file cannot steal the note.
pub(super) fn rebuilt_anchor(
    snapshot: &MultiBufferSnapshot,
    buffer_id: language::BufferId,
    file_main_id: Option<language::BufferId>,
    buffer_row: u32,
    line_text: &str,
    old_version: bool,
) -> Option<Anchor> {
    // The noted line may live in `buffer_id` itself (new version) or in
    // the base text of its diff (old version in Unified). Look in both.
    // In Unified the diff is keyed by the file's main buffer, so a note
    // written on the base text finds it through that buffer.
    let diff = file_main_id
        .and_then(|main| snapshot.diff_for_buffer_id(main))
        .or_else(|| snapshot.diff_for_buffer_id(buffer_id));
    let base_id = diff.map(|diff| diff.base_text().remote_id());
    let main_id = diff.map(|diff| diff.buffer_id());
    let mut candidates: Vec<language::BufferId> = Vec::new();
    if !old_version {
        candidates.push(buffer_id);
    }
    if let Some(base) = base_id
        && !candidates.contains(&base)
    {
        candidates.push(base);
    }
    if !old_version
        && let Some(main) = main_id
        && !candidates.contains(&main)
    {
        candidates.push(main);
    }
    for &candidate in &candidates {
        let Some(buffer) = snapshot.buffer_for_id(candidate) else {
            continue;
        };
        if buffer.max_point().row < buffer_row {
            continue;
        }
        let row_start = Point::new(buffer_row, 0);
        let row_text: String = buffer
            .text_for_range(row_start..Point::new(buffer_row, buffer.line_len(buffer_row)))
            .collect();
        if row_text != line_text {
            continue;
        }
        let text_anchor = buffer.anchor_at(row_start.to_offset(&buffer.text), Bias::Right);
        if let Some(anchor) = snapshot.anchor_in_excerpt(text_anchor) {
            return Some(anchor);
        }
    }
    // Deleted hunk: the old line is not a buffer excerpt, it is a diff
    // transform whose rows carry base-text points. In Unified the base
    // text has no excerpt of its own, so `buffer_for_id` never finds it;
    // read it from the diff itself. Only rows that belong to the old text
    // count: a main-buffer row with the same number (lines inserted
    // above) is a different line.
    let Some(diff) = diff else {
        return None;
    };
    let Some(base) = base_id else {
        return None;
    };
    let base_buffer = diff.base_text();
    if base_buffer.max_point().row < buffer_row {
        return None;
    }
    let base_start = Point::new(buffer_row, 0);
    let base_line: String = base_buffer
        .text_for_range(base_start..Point::new(buffer_row, base_buffer.line_len(buffer_row)))
        .collect();
    if base_line != line_text {
        return None;
    }
    for row_info in snapshot.row_infos(multi_buffer::MultiBufferRow(0)) {
        if row_info.buffer_id != Some(base) || row_info.buffer_row != Some(buffer_row) {
            continue;
        }
        let Some(multibuffer_row) = row_info.multibuffer_row else {
            continue;
        };
        let point = Point::new(multibuffer_row.0, 0);
        let Some((at, buffer_point)) = snapshot.point_to_buffer_point(point) else {
            continue;
        };
        if at.remote_id() == base && buffer_point.row == buffer_row {
            return Some(snapshot.anchor_at(point, Bias::Right));
        }
    }
    None
}

pub(super) fn failed_migration_key(
    hosts: &[Entity<Editor>],
    target: &Entity<Editor>,
    note: &DiffNote,
    file_main_id: Option<language::BufferId>,
) -> Option<(gpui::EntityId, Option<language::BufferId>)> {
    hosts.iter().any(|candidate| candidate == target).then(|| {
        (
            target.entity_id(),
            // Only an old-version note retries when the file's main
            // buffer changes; a new-version note is keyed by its own
            // buffer, so a replaced diff never rebuilds it onto the
            // base text's deleted hunk.
            if note.old_version {
                file_main_id.or(note.note_buffer_id)
            } else {
                note.note_buffer_id
            },
        )
    })
}

pub(super) fn migrate_note(
    note: &mut DiffNote,
    rhs: &Entity<Editor>,
    lhs: Option<&Entity<Editor>>,
    hosts: &[Entity<Editor>],
    file_main_id: Option<language::BufferId>,
    cx: &mut App,
) {
    // A field being typed in is parked as outdated text (like
    // `remove_blocks_for` does) and restored by `sync_blocks` when its
    // line is shown again, so switching columns never strands it in an
    // editor that is no longer drawn.
    if note.editor.is_some() {
        let parked = note
            .editor
            .as_ref()
            .map(|editor| editor.read(cx).text(cx).trim().to_string())
            .unwrap_or_default();
        if note.before_edit.is_some() {
            let before = note.before_edit.take();
            note.text = if parked.is_empty() {
                before.unwrap_or_default()
            } else {
                parked
            };
        } else {
            note.text = parked;
        }
        note.editor = None;
        note.edit_handle = None;
        note.delete_handle = None;
        note.outdated = true;
        note.was_editing = true;
        if let Some(block_id) = note.block_id.take()
            && hosts.iter().any(|candidate| candidate == &note.host)
        {
            let old_host = note.host.clone();
            old_host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
            });
        }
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
        if note.anchor.is_valid(&snapshot) && !(note.outdated && note.old_version) {
            return;
        }
        // The line is not in this column (e.g. an unchanged old line in
        // Unified): do not rescan on every sync — unless the file's main
        // buffer was replaced, so the line may be a removed line again.
        if note.failed_migration == failed_migration_key(hosts, &target, note, file_main_id) {
            return;
        }
    }
    // A host that is no longer drawn (the left column after unsplit)
    // keeps its blocks unseen; removing them there would sync its
    // display map against a companion that no longer has this line.
    if let Some(block_id) = note.block_id.take()
        && hosts.iter().any(|candidate| candidate == &note.host)
    {
        let old_host = note.host.clone();
        old_host.update(cx, |editor, cx| {
            editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
        });
    }
    note.edit_handle = None;
    note.delete_handle = None;
    let snapshot = target.read(cx).buffer().read(cx).snapshot(cx);
    let rebuilt = rebuilt_anchor(
        &snapshot,
        buffer_id,
        file_main_id,
        note.buffer_row,
        &note.line_text,
        note.old_version,
    );
    note.host = target.clone();
    match rebuilt {
        Some(anchor) if !note.was_editing => {
            note.anchor = anchor;
            note.failed_migration = None;
            note.outdated = false;
        }
        Some(anchor) => {
            // Parked field: `sync_blocks` reopens it on this target host
            // once `note_line_state` finds the line here; keep the
            // rebuilt anchor without clearing the parked state.
            note.anchor = anchor;
            note.failed_migration = None;
        }
        None => {
            note.failed_migration = failed_migration_key(hosts, &target, note, file_main_id);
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
    let file_main_ids: Vec<Option<language::BufferId>> = view
        .diff_notes
        .notes
        .iter()
        .map(|note| view.buffer_id_for_path(&note.path, cx))
        .collect();
    for (note, file_main_id) in view.diff_notes.notes.iter_mut().zip(file_main_ids) {
        migrate_note(note, &rhs, lhs.as_ref(), hosts, file_main_id, cx);
    }
}
