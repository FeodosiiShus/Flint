mod migrate;

use std::{path::PathBuf, sync::Arc};

use super::diff_note_blocks::{note_input_block, saved_note_block};
use collections::HashSet;
use editor::{
    Editor,
    display_map::{BlockPlacement, BlockProperties, BlockStyle, CustomBlockId, RenderBlock},
};
use gpui::{App, Context, Entity, FocusHandle, Focusable as _, WeakEntity, Window};
use language::{Bias, Point, ToOffset as _};
use multi_buffer::{Anchor, MultiBufferSnapshot, ToPoint as _};
use ui::prelude::*;

use super::changes_view::{ChangesView, content_buffer_id};
use crate::thread_view::relative_path;

pub(super) struct DiffNote {
    pub(super) formatted: String,
    pub(super) text: String,
    pub(super) path: PathBuf,
    pub(super) anchor: Anchor,
    /// Row and text of the noted line in its buffer when written, used to
    /// tell a replaced buffer apart: after a swap the note only comes back
    /// when that exact row still holds that exact line.
    pub(super) buffer_row: u32,
    pub(super) line_text: String,
    /// Host and buffer a failed migration was last tried for, so a note
    /// whose line is not in the current column is not searched for again on
    /// every sync. Cleared when the note is written again or moves hosts.
    pub(super) failed_migration: Option<(gpui::EntityId, language::BufferId)>,
    /// Whether the note was written on a line of the old version (the left
    /// column of Split, or a removed line of Unified). Such a note is shown
    /// in the column it belongs to and can move between the columns when
    /// the view switches, by its buffer row and line text.
    pub(super) old_version: bool,
    /// The buffer the note was written for, so it can find its line again
    /// after a switch between Unified and Split.
    pub(super) note_buffer_id: Option<language::BufferId>,
    /// The column the note was written in: in Split the old version has its
    /// own multibuffer, so blocks and anchors only live in that editor.
    pub(super) host: Entity<Editor>,
    pub(super) block_id: Option<CustomBlockId>,
    /// The field's editor, only while the note is being written.
    pub(super) editor: Option<Entity<Editor>>,
    /// The saved text to give back when an edit is cancelled.
    pub(super) before_edit: Option<String>,
    /// Focus handles of the saved block's Edit and Delete buttons, so the
    /// keyboard can be told which of them has it.
    pub(super) edit_handle: Option<FocusHandle>,
    pub(super) delete_handle: Option<FocusHandle>,
    /// Whether the note is listed as outdated: its file left the diff, or
    /// the line it was written for is not in the diff any more.
    pub(super) outdated: bool,
    /// Focus handle of this note's Delete button in the outdated list, so
    /// the keyboard can be told where to go when the diff editor is absent.
    pub(super) outdated_delete_handle: Option<FocusHandle>,
}

#[derive(Default)]
pub(super) struct DiffNotes {
    pub(super) notes: Vec<DiffNote>,
    editing: Option<usize>,
}

impl DiffNotes {
    /// Ends the open field in place: the note keeps the text it holds and
    /// its input block is swapped for a saved block, or it goes away when
    /// the text is empty. Returns whether a saved note was kept. When a note
    /// that was being re-edited is saved empty it is deleted, as written.
    pub(super) fn finish_editing_in_place(
        &mut self,
        view: &WeakEntity<ChangesView>,
        root: &std::path::Path,
        cx: &mut App,
    ) -> bool {
        let Some(index) = self.editing.take() else {
            return false;
        };
        let Some(note) = self.notes.get(index) else {
            return false;
        };
        let text = note
            .editor
            .as_ref()
            .map(|editor| editor.read(cx).text(cx).trim().to_string())
            .unwrap_or_default();
        let Some(note) = self.notes.get_mut(index) else {
            return false;
        };
        note.text = text;
        note.editor = None;
        note.before_edit = None;
        note.edit_handle = None;
        note.delete_handle = None;
        note.outdated = false;
        note.outdated_delete_handle = None;
        if note.text.is_empty() {
            let removed = self.notes.remove(index);
            if let Some(block_id) = removed.block_id {
                removed.host.update(cx, |editor, cx| {
                    editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
                });
            }
            return false;
        }
        if let Some(block_id) = note.block_id.take() {
            let host = note.host.clone();
            host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
            });
        }
        let host = note.host.clone();
        let anchor = note.anchor;
        let text = note.text.clone();
        let (block_id, edit_handle, delete_handle) =
            self.insert_saved_block(&host, anchor, &text, view, root, cx);
        if let Some(note) = self.notes.get_mut(index) {
            note.block_id = block_id;
            note.edit_handle = edit_handle;
            note.delete_handle = delete_handle;
        }
        true
    }

    /// Cancels the open field. A note that was being re-edited keeps the
    /// text it had before, and its saved block comes back; a new note whose
    /// field is cancelled goes away.
    pub(super) fn cancel_editing(
        &mut self,
        view: &WeakEntity<ChangesView>,
        root: &std::path::Path,
        cx: &mut App,
    ) {
        let Some(index) = self.editing.take() else {
            return;
        };
        if index >= self.notes.len() {
            return;
        }
        let before = self
            .notes
            .get(index)
            .and_then(|note| note.before_edit.clone());
        if let Some(text) = before {
            let note = match self.notes.get_mut(index) {
                Some(note) => note,
                None => return,
            };
            note.text = text;
            note.editor = None;
            note.before_edit = None;
            note.edit_handle = None;
            note.delete_handle = None;
            note.outdated_delete_handle = None;
            if note.text.is_empty() {
                let removed = self.notes.remove(index);
                if let Some(block_id) = removed.block_id {
                    removed.host.update(cx, |editor, cx| {
                        editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
                    });
                }
                return;
            }
            if let Some(block_id) = note.block_id.take() {
                let host = note.host.clone();
                host.update(cx, |editor, cx| {
                    editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
                });
            }
            let host = note.host.clone();
            let anchor = note.anchor;
            let text = note.text.clone();
            let (block_id, edit_handle, delete_handle) =
                self.insert_saved_block(&host, anchor, &text, view, root, cx);
            if let Some(note) = self.notes.get_mut(index) {
                note.block_id = block_id;
                note.edit_handle = edit_handle;
                note.delete_handle = delete_handle;
            }
            return;
        }
        let note = self.notes.remove(index);
        if let Some(block_id) = note.block_id {
            note.host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
            });
        }
    }

    /// Opens the saved note at `index` for editing: its block is swapped for
    /// the field, pre-filled with its text and the cursor at the end. A
    /// field open somewhere else is saved first, as `begin` does.
    pub(super) fn begin_editing(
        &mut self,
        index: usize,
        view: &WeakEntity<ChangesView>,
        root: &std::path::Path,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.editing == Some(index) {
            return true;
        }
        let target_block = self.notes.get(index).and_then(|note| note.block_id);
        let target_anchor = self.notes.get(index).map(|note| note.anchor);
        self.finish_editing_in_place(view, root, cx);
        let index = match target_block {
            Some(block_id) => self
                .notes
                .iter()
                .position(|note| note.block_id == Some(block_id)),
            None => target_anchor
                .and_then(|anchor| self.notes.iter().position(|note| note.anchor == anchor)),
        };
        let Some(index) = index else {
            return false;
        };
        let Some(note) = self.notes.get(index) else {
            return false;
        };
        if note.editor.is_some() || note.outdated {
            return false;
        }
        let old_text = note.text.clone();
        let old_block = note.block_id;
        let input = cx.new(|cx| {
            let mut input = Editor::single_line(window, cx);
            input.set_text(old_text.clone(), window, cx);
            input.set_placeholder_text("Add a note…", window, cx);
            input
        });
        input.update(cx, |editor, cx| {
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        let input_for_block = input.clone();
        let view_for_block = view.clone();
        let root_for_block = root.to_path_buf();
        let render: RenderBlock = Arc::new(move |bcx| {
            note_input_block(bcx, &input_for_block, &view_for_block, &root_for_block)
        });
        let host = note.host.clone();
        let anchor = note.anchor;
        let ids = host.update(cx, |editor, cx| {
            editor.insert_blocks(
                [BlockProperties {
                    placement: BlockPlacement::Below(anchor),
                    height: Some(1),
                    style: BlockStyle::Flex,
                    render,
                    priority: 0,
                }],
                None,
                cx,
            )
        });
        let Some(&block_id) = ids.first() else {
            return false;
        };
        if let Some(old_block) = old_block {
            host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([old_block]), None, cx);
            });
        }
        let Some(note) = self.notes.get_mut(index) else {
            return false;
        };
        note.before_edit = Some(note.text.clone());
        note.editor = Some(input.clone());
        note.block_id = Some(block_id);
        note.edit_handle = None;
        note.delete_handle = None;
        note.outdated_delete_handle = None;
        self.editing = Some(index);
        window.focus(&input.focus_handle(cx), cx);
        true
    }

    /// Deletes the saved note at `index` at once, without a question.
    pub(super) fn delete_note(&mut self, index: usize, cx: &mut App) -> bool {
        if self.editing == Some(index) {
            self.editing = None;
        } else if let Some(editing) = self.editing
            && editing > index
        {
            self.editing = Some(editing - 1);
        }
        if index >= self.notes.len() {
            return false;
        }
        let removed = self.notes.remove(index);
        if let Some(block_id) = removed.block_id {
            removed.host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
            });
        }
        true
    }

    pub(super) fn begin(
        &mut self,
        formatted: String,
        path: PathBuf,
        anchor: Anchor,
        buffer_row: u32,
        line_text: String,
        old_version: bool,
        note_buffer_id: Option<language::BufferId>,
        editor_entity: &Entity<Editor>,
        view: WeakEntity<ChangesView>,
        root: PathBuf,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        // One field at a time: a field with text is saved as a note of its
        // line first, then the new field opens. A line that already has a
        // saved note opens that note instead of a second one.
        self.finish_editing_in_place(&view, &root, cx);
        let host_snapshot = editor_entity.read(cx).buffer().read(cx).snapshot(cx);
        let current_row = host_snapshot
            .point_to_buffer_point(anchor.to_point(&host_snapshot))
            .map(|(_, buffer_point)| buffer_point.row);
        let index = self.notes.iter().position(|note| {
            &note.path == &path
                && &note.host == editor_entity
                && !note.outdated
                && note.line_text == line_text
                && match current_row {
                    Some(row) => {
                        note.anchor.is_valid(&host_snapshot)
                            && host_snapshot
                                .point_to_buffer_point(note.anchor.to_point(&host_snapshot))
                                .is_some_and(|(_, buffer_point)| buffer_point.row == row)
                    }
                    None => note.buffer_row == buffer_row,
                }
        });
        if let Some(index) = index {
            return self.begin_editing(index, &view, &root, window, cx);
        }
        let input = cx.new(|cx| {
            let mut input = Editor::single_line(window, cx);
            input.set_placeholder_text("Add a note…", window, cx);
            input
        });
        let input_for_block = input.clone();
        let root_for_block = root.to_path_buf();
        let render: RenderBlock =
            Arc::new(move |bcx| note_input_block(bcx, &input_for_block, &view, &root_for_block));
        let ids = editor_entity.update(cx, |editor, cx| {
            editor.insert_blocks(
                [BlockProperties {
                    placement: BlockPlacement::Below(anchor),
                    height: Some(1),
                    style: BlockStyle::Flex,
                    render,
                    priority: 0,
                }],
                None,
                cx,
            )
        });
        let Some(&block_id) = ids.first() else {
            return false;
        };
        self.notes.push(DiffNote {
            formatted,
            text: String::new(),
            path,
            anchor,
            buffer_row,
            line_text,
            failed_migration: None,
            old_version,
            note_buffer_id,
            host: editor_entity.clone(),
            block_id: Some(block_id),
            editor: Some(input.clone()),
            before_edit: None,
            edit_handle: None,
            delete_handle: None,
            outdated: false,
            outdated_delete_handle: None,
        });
        self.editing = Some(self.notes.len() - 1);
        window.focus(&input.focus_handle(cx), cx);
        true
    }

    /// Removes the shown blocks of notes whose path matches `keep_absent`
    /// from their hosts and forgets their ids, so a note whose file left
    /// the diff is not drawn any more. Returns the field editor that was
    /// being torn down, if any, so the caller can move the keyboard off it.
    pub(super) fn remove_blocks_for(
        &mut self,
        keep_absent: &impl Fn(&PathBuf) -> bool,
        cx: &mut App,
    ) -> Option<Entity<Editor>> {
        // An editing note whose file leaves or whose buffer is replaced
        // must not strand its field or lose what was typed: park the field's
        // text on the note as outdated, with `editor` cleared. When the
        // line comes back the note is shown with that text again.
        let mut torn_down_field: Option<Entity<Editor>> = None;
        if let Some(editing) = self.editing
            && let Some(note) = self.notes.get(editing)
            && keep_absent(&note.path)
        {
            self.editing = None;
            torn_down_field = note.editor.clone();
            let parked = note
                .editor
                .as_ref()
                .map(|editor| editor.read(cx).text(cx).trim().to_string())
                .unwrap_or_default();
            let Some(note) = self.notes.get_mut(editing) else {
                return torn_down_field;
            };
            // A re-edit keeps what was typed now; a re-edit emptied on
            // purpose keeps the text from before. A new draft keeps what
            // was typed, and is dropped below when nothing was typed, so
            // it is never counted, listed or sent as an empty note.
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
            if note.text.is_empty() && note.before_edit.is_none() {
                let removed = self.notes.remove(editing);
                if let Some(block_id) = removed.block_id {
                    removed.host.update(cx, |editor, cx| {
                        editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
                    });
                }
            }
        }
        let mut by_host: Vec<(Entity<Editor>, HashSet<CustomBlockId>)> = Vec::new();
        let mut collect = |host: Entity<Editor>, block_id: CustomBlockId| match by_host
            .iter_mut()
            .find(|(existing, _)| *existing == host)
        {
            Some((_, ids)) => {
                ids.insert(block_id);
            }
            None => by_host.push((host, HashSet::from_iter([block_id]))),
        };
        for note in &mut self.notes {
            if keep_absent(&note.path) {
                note.outdated = true;
                note.edit_handle = None;
                note.delete_handle = None;
                if let Some(block_id) = note.block_id.take() {
                    collect(note.host.clone(), block_id);
                }
            }
        }
        for (host, ids) in by_host {
            host.update(cx, |editor, cx| {
                editor.remove_blocks(ids, None, cx);
            });
        }
        torn_down_field
    }

    /// Removes every block from the editor that hosts it and takes the
    /// editing draft apart without its block, so a later insert is clean.
    pub(super) fn remove_blocks(&mut self, cx: &mut App) {
        let mut by_host: Vec<(Entity<Editor>, HashSet<CustomBlockId>)> = Vec::new();
        let mut collect = |host: Entity<Editor>, block_id: CustomBlockId| match by_host
            .iter_mut()
            .find(|(existing, _)| *existing == host)
        {
            Some((_, ids)) => {
                ids.insert(block_id);
            }
            None => by_host.push((host, HashSet::from_iter([block_id]))),
        };
        for note in &mut self.notes {
            note.edit_handle = None;
            note.delete_handle = None;
            if let Some(block_id) = note.block_id.take() {
                collect(note.host.clone(), block_id);
            }
        }
        self.editing = None;
        for (host, ids) in by_host {
            host.update(cx, |editor, cx| {
                editor.remove_blocks(ids, None, cx);
            });
        }
    }

    fn insert_saved_block(
        &mut self,
        editor_entity: &Entity<Editor>,
        anchor: Anchor,
        text: &str,
        view: &WeakEntity<ChangesView>,
        _root: &std::path::Path,
        cx: &mut App,
    ) -> (
        Option<CustomBlockId>,
        Option<FocusHandle>,
        Option<FocusHandle>,
    ) {
        let text = text.to_string();
        let edit_handle = cx.focus_handle().tab_index(-1isize).tab_stop(true);
        let delete_handle = cx.focus_handle().tab_index(-1isize).tab_stop(true);
        let view_for_block = view.clone();
        let edit_for_block = edit_handle.clone();
        let delete_for_block = delete_handle.clone();
        let render: RenderBlock = Arc::new(move |bcx| {
            saved_note_block(
                bcx,
                &text,
                &view_for_block,
                &edit_for_block,
                &delete_for_block,
            )
        });
        let ids = editor_entity.update(cx, |editor, cx| {
            editor.insert_blocks(
                [BlockProperties {
                    placement: BlockPlacement::Below(anchor),
                    height: Some(1),
                    style: BlockStyle::Flex,
                    render,
                    priority: 1,
                }],
                None,
                cx,
            )
        });
        let Some(&block_id) = ids.first() else {
            return (None, None, None);
        };
        (Some(block_id), Some(edit_handle), Some(delete_handle))
    }

    /// Whether the note at `index` still sits on its line in `snapshot`,
    /// and where: `(outdated, reanchor, current row)`.
    fn note_line_state(
        &self,
        index: usize,
        snapshot: &MultiBufferSnapshot,
        buffer_for: &impl Fn(&DiffNote) -> Option<language::BufferId>,
        cx: &App,
    ) -> (bool, Option<Anchor>, Option<u32>) {
        let Some(note) = self.notes.get(index) else {
            return (false, None, None);
        };
        if !note.anchor.is_valid(snapshot) {
            // The noted line may be in the main buffer, its base text
            // (old version), or the inverted diff's main buffer; the
            // note's own buffer first, so a match in the file's current
            // main buffer cannot win over its own line.
            let mut candidates: Vec<language::BufferId> = Vec::new();
            if let Some(own) = note.note_buffer_id {
                candidates.push(own);
            }
            if let Some(main) = buffer_for(note)
                && !candidates.contains(&main)
            {
                candidates.push(main);
                if let Some(diff) = snapshot.diff_for_buffer_id(main) {
                    for side in [diff.base_text().remote_id(), diff.buffer_id()] {
                        if !candidates.contains(&side) {
                            candidates.push(side);
                        }
                    }
                }
            }
            if let Some(own) = note.note_buffer_id {
                if let Some(diff) = snapshot.diff_for_buffer_id(own) {
                    for side in [diff.base_text().remote_id(), diff.buffer_id()] {
                        if !candidates.contains(&side) {
                            candidates.push(side);
                        }
                    }
                }
            }
            let _ = cx;
            for candidate in candidates {
                let Some(buffer) = snapshot.buffer_for_id(candidate) else {
                    continue;
                };
                if buffer.max_point().row < note.buffer_row {
                    continue;
                }
                let row_start = Point::new(note.buffer_row, 0);
                let row_text: String = buffer
                    .text_for_range(
                        row_start..Point::new(note.buffer_row, buffer.line_len(note.buffer_row)),
                    )
                    .collect();
                if row_text == note.line_text {
                    let text_anchor =
                        buffer.anchor_at(row_start.to_offset(&buffer.text), Bias::Right);
                    if let Some(anchor) = snapshot.anchor_in_excerpt(text_anchor) {
                        return (false, Some(anchor), Some(note.buffer_row));
                    }
                }
            }
            return (true, None, None);
        }
        // The anchor is valid, but a replaced buffer can leave it pointing
        // at a different line. An old-version note's anchor resolves to
        // the base text in Unified, so either side of the diff counts.
        let Some(buffer_id) = note.note_buffer_id else {
            return (false, None, None);
        };
        if snapshot.buffer_for_id(buffer_id).is_none()
            && snapshot.diff_for_buffer_id(buffer_id).is_none_or(|diff| {
                snapshot
                    .buffer_for_id(diff.base_text().remote_id())
                    .is_none()
                    && snapshot.buffer_for_id(diff.buffer_id()).is_none()
            })
        {
            return (false, None, None);
        }
        let base_id = snapshot
            .diff_for_buffer_id(buffer_id)
            .map(|diff| diff.base_text().remote_id());
        let main_id = snapshot
            .diff_for_buffer_id(buffer_id)
            .map(|diff| diff.buffer_id());
        let point = note.anchor.to_point(snapshot);
        let Some((buffer_at, buffer_point)) = snapshot.point_to_buffer_point(point) else {
            return (false, None, None);
        };
        if buffer_at.remote_id() != buffer_id
            && Some(buffer_at.remote_id()) != base_id
            && Some(buffer_at.remote_id()) != main_id
        {
            return (false, None, None);
        }
        let row = buffer_point.row;
        let line: String = buffer_at
            .text_for_range(Point::new(row, 0)..Point::new(row, buffer_at.line_len(row)))
            .collect();
        if line != note.line_text {
            (true, None, None)
        } else {
            (false, None, Some(row))
        }
    }

    pub(super) fn sync_blocks(
        &mut self,
        snapshot_for: &impl Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot>,
        buffer_for: &impl Fn(&DiffNote) -> Option<language::BufferId>,
        present: &HashSet<PathBuf>,
        view: &WeakEntity<ChangesView>,
        root: &std::path::Path,
        cx: &mut App,
    ) {
        for index in 0..self.notes.len() {
            let snapshot = {
                let Some(note) = self.notes.get(index) else {
                    continue;
                };
                if note.editor.is_some() {
                    continue;
                }
                if !present.contains(&note.path) {
                    continue;
                }
                snapshot_for(&note.host, cx)
            };
            let Some(snapshot) = snapshot else {
                continue;
            };
            // A note is outdated when its line is gone: the anchor no longer
            // resolves to the text it was written for. The block, if any,
            // comes off so the note only shows in the outdated list.
            let (outdated_now, reanchor, current_row) =
                self.note_line_state(index, &snapshot, buffer_for, cx);
            if outdated_now {
                let Some(note) = self.notes.get_mut(index) else {
                    continue;
                };
                if note.block_id.is_some() {
                    if let Some(block_id) = note.block_id.take() {
                        note.host.update(cx, |editor, cx| {
                            editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
                        });
                    }
                }
                if !note.outdated {
                    note.outdated = true;
                }
                note.edit_handle = None;
                note.delete_handle = None;
                continue;
            }
            let Some(note) = self.notes.get_mut(index) else {
                continue;
            };
            if note.outdated {
                note.outdated = false;
            }
            if let Some(anchor) = reanchor {
                note.anchor = anchor;
                note.buffer_row = current_row.unwrap_or(note.buffer_row);
            } else if let Some(row) = current_row {
                // Lines inserted or removed above move the anchor; the
                // stored row follows it, so `begin` and a later buffer
                // swap still tell where the noted line is now.
                note.buffer_row = row;
            }
            if note.block_id.is_some() {
                continue;
            }
            let host = note.host.clone();
            let anchor = note.anchor;
            let text = note.text.clone();
            let (block_id, edit_handle, delete_handle) =
                self.insert_saved_block(&host, anchor, &text, view, root, cx);
            if let Some(note) = self.notes.get_mut(index) {
                note.block_id = block_id;
                note.edit_handle = edit_handle;
                note.delete_handle = delete_handle;
            }
        }
    }

    pub(super) fn take_all_sorted(
        &mut self,
        snapshot_for: &impl Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot>,
        cx: &App,
    ) -> Vec<(String, String)> {
        let mut notes = std::mem::take(&mut self.notes);
        self.editing = None;
        notes.sort_by(|left, right| {
            left.path.cmp(&right.path).then_with(|| {
                let point_of = |note: &DiffNote| {
                    snapshot_for(&note.host, cx).map(|snapshot| note.anchor.to_point(&snapshot))
                };
                match (point_of(left), point_of(right)) {
                    (Some(left), Some(right)) => left.cmp(&right),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
            })
        });
        notes
            .into_iter()
            .map(|note| (note.formatted, note.text))
            .collect()
    }
}

impl ChangesView {
    /// Whether the diff editor is rendered right now: the inspector shows
    /// it only when the changes list is non-empty and its files are loaded.
    pub(super) fn diff_editor_rendered(&self, _cx: &App) -> bool {
        !self.files.is_empty()
    }

    pub(super) fn focus_diff_editor(&self, window: &mut Window, cx: &mut App) {
        let splittable = self.editor().read(cx);
        let handle = splittable.focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Gives the keyboard back after a note's field or a note itself went
    /// away: to the diff editor when it is rendered, else to the next
    /// remaining outdated Delete button, else nowhere in particular. The
    /// target is only known once the removed element is gone from the
    /// paint, so the focus move is deferred to the next frame.
    pub(super) fn park_focus_after_delete(
        &self,
        view: WeakEntity<ChangesView>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.defer(cx, move |window, cx| {
            let Some(view_entity) = view.upgrade() else {
                return;
            };
            view_entity.update(cx, |view, cx| {
                if view.diff_editor_rendered(cx) {
                    view.focus_diff_editor(window, cx);
                    return;
                }
                let next = view
                    .diff_notes
                    .notes
                    .iter()
                    .find(|note| note.outdated && note.editor.is_none() && !note.text.is_empty())
                    .and_then(|note| note.outdated_delete_handle.clone());
                if let Some(handle) = next {
                    window.focus(&handle, cx);
                }
            });
        });
    }

    fn buffer_id_for_path(&self, path: &PathBuf, cx: &App) -> Option<language::BufferId> {
        self.files
            .iter()
            .find(|entry| &entry.path == path)
            .and_then(|entry| entry.content.as_ref())
            .map(|content| content_buffer_id(content, cx))
    }

    fn note_hosts(&self, cx: &App) -> Vec<Entity<Editor>> {
        let splittable = self.editor().read(cx);
        let mut hosts = vec![splittable.rhs_editor().clone()];
        if let Some(lhs) = splittable.lhs_editor() {
            hosts.push(lhs.clone());
        }
        hosts
    }

    pub(super) fn sync_note_blocks(&mut self, cx: &mut Context<Self>) {
        if self.diff_notes.notes.is_empty() {
            return;
        }
        let present = self
            .files
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<HashSet<PathBuf>>();
        let hosts = self.note_hosts(cx);
        self.migrate_note_hosts(&hosts, cx);
        let hosts = self.note_hosts(cx);
        let snapshot_for = |host: &Entity<Editor>, cx: &App| {
            hosts
                .iter()
                .any(|candidate| candidate == host)
                .then(|| host.read(cx).buffer().read(cx).snapshot(cx))
        };
        let buffer_ids: std::collections::HashMap<PathBuf, language::BufferId> = present
            .iter()
            .filter_map(|path| {
                self.buffer_id_for_path(path, cx)
                    .map(|id| (path.clone(), id))
            })
            .collect();
        let buffer_for = |note: &DiffNote| buffer_ids.get(&note.path).copied();
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes
            .sync_blocks(&snapshot_for, &buffer_for, &present, &view, &root, cx);
    }

    fn migrate_note_hosts(&mut self, hosts: &[Entity<Editor>], cx: &mut App) {
        migrate::migrate_notes(self, hosts, cx);
    }

    /// Gives the note at `index` the focus handle its outdated Delete
    /// button is rendered with, creating one on first sight.
    pub(super) fn outdated_delete_handle(&mut self, index: usize, cx: &mut App) -> FocusHandle {
        if let Some(note) = self.diff_notes.notes.get_mut(index)
            && note.outdated_delete_handle.is_none()
        {
            note.outdated_delete_handle = Some(cx.focus_handle());
        }
        self.diff_notes
            .notes
            .get(index)
            .and_then(|note| note.outdated_delete_handle.clone())
            .unwrap_or_else(|| cx.focus_handle())
    }

    /// The notes whose line or file is gone from the diff, in the order they
    /// are sent, with their place, the line they were written for and the note.
    pub(super) fn outdated_notes(
        &self,
        directory: &std::path::Path,
    ) -> Vec<(usize, String, String, String)> {
        let mut outdated: Vec<(usize, &DiffNote)> = self
            .diff_notes
            .notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.outdated && note.editor.is_none() && !note.text.is_empty())
            .collect();
        outdated.sort_by(|left, right| left.1.path.cmp(&right.1.path));
        outdated
            .into_iter()
            .map(|(index, note)| {
                let place = relative_path(&note.path, directory);
                let first = note
                    .line_text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                (index, place, first, note.text.clone())
            })
            .collect()
    }

    /// Starts editing a saved note from its block, a double-click, or the
    /// keyboard; deletion returns the keyboard to the diff.
    pub(super) fn edit_diff_note(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.directory.clone();
        let view = cx.weak_entity();
        if self
            .diff_notes
            .begin_editing(index, &view, &root, window, cx)
        {
            cx.notify();
        }
    }

    pub(super) fn delete_diff_note(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.diff_notes.delete_note(index, cx) {
            self.park_focus_after_delete(cx.weak_entity(), window, cx);
            cx.notify();
        }
    }

    pub(super) fn begin_diff_note(
        &mut self,
        formatted: String,
        path: PathBuf,
        anchor: Anchor,
        buffer_row: u32,
        line_text: String,
        old_version: bool,
        note_buffer_id: Option<language::BufferId>,
        editor_entity: &Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.directory.clone();
        let view = cx.weak_entity();
        self.diff_notes.begin(
            formatted,
            path,
            anchor,
            buffer_row,
            line_text,
            old_version,
            note_buffer_id,
            editor_entity,
            view,
            root,
            window,
            cx,
        );
        cx.notify();
    }

    pub(super) fn finish_diff_note_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes.finish_editing_in_place(&view, &root, cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(super) fn cancel_diff_note_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes.cancel_editing(&view, &root, cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(super) fn take_diff_notes_for_send(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(String, String)> {
        // Send while a field with text is open sends that text as a note too.
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes.finish_editing_in_place(&view, &root, cx);
        self.diff_notes.remove_blocks(cx);
        let hosts = self.note_hosts(cx);
        let snapshot_for = |host: &Entity<Editor>, cx: &App| {
            hosts
                .iter()
                .any(|candidate| candidate == host)
                .then(|| host.read(cx).buffer().read(cx).snapshot(cx))
        };
        self.diff_notes.take_all_sorted(&snapshot_for, cx)
    }
}
