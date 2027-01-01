use std::{path::PathBuf, sync::Arc};

use collections::HashSet;
use editor::{
    Editor,
    display_map::{BlockPlacement, BlockProperties, BlockStyle, CustomBlockId, RenderBlock},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    MouseButton, ParentElement as _, WeakEntity, Window, div,
};
use language::{Bias, Point, ToOffset as _};
use menu::{Cancel, Confirm};
use multi_buffer::{Anchor, MultiBufferSnapshot, ToPoint as _};
use ui::prelude::*;
use util::ResultExt as _;

use super::changes_view::{ChangesView, content_buffer_id};
use crate::{text_style::AgentText, thread_view::relative_path, typing::field_for_editor};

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
        if let Some(index) = self
            .notes
            .iter()
            .position(|note| &note.path == &path && &note.host == editor_entity && !note.outdated)
            .filter(|&index| {
                self.notes
                    .get(index)
                    .is_some_and(|note| note.buffer_row == buffer_row || note.anchor == anchor)
            })
        {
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
            host: editor_entity.clone(),
            block_id: Some(block_id),
            editor: Some(input.clone()),
            before_edit: None,
            edit_handle: None,
            delete_handle: None,
            outdated: false,
        });
        self.editing = Some(self.notes.len() - 1);
        window.focus(&input.focus_handle(cx), cx);
        true
    }

    /// Removes the shown blocks of notes whose path matches `keep_absent`
    /// from their hosts and forgets their ids, so a note whose file left
    /// the diff is not drawn any more.
    pub(super) fn remove_blocks_for(
        &mut self,
        keep_absent: &impl Fn(&PathBuf) -> bool,
        cx: &mut App,
    ) {
        // An editing note whose file leaves or whose buffer is replaced
        // must not strand its field: restore the saved text when re-editing,
        // drop a new draft, and mark it outdated.
        if let Some(editing) = self.editing
            && let Some(note) = self.notes.get(editing)
            && keep_absent(&note.path)
        {
            self.editing = None;
            if note.before_edit.is_some() {
                let Some(note) = self.notes.get_mut(editing) else {
                    return;
                };
                note.text = note.before_edit.take().unwrap_or_default();
                note.editor = None;
                note.edit_handle = None;
                note.delete_handle = None;
                note.outdated = true;
            } else {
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
        let edit_handle = cx.focus_handle().tab_index(0).tab_stop(true);
        let delete_handle = cx.focus_handle().tab_index(0).tab_stop(true);
        let text_for_block = text;
        let view_for_block = view.clone();
        let edit_for_block = edit_handle.clone();
        let delete_for_block = delete_handle.clone();
        let render: RenderBlock = Arc::new(move |bcx| {
            saved_note_block(
                bcx,
                &text_for_block,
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
            let mut outdated_now = false;
            let mut reanchor: Option<Anchor> = None;
            {
                let Some(note) = self.notes.get(index) else {
                    continue;
                };
                if !note.anchor.is_valid(&snapshot) {
                    outdated_now = true;
                    if let Some(buffer_id) = buffer_for(note)
                        && let Some(buffer) = snapshot.buffer_for_id(buffer_id)
                        && buffer.max_point().row >= note.buffer_row
                    {
                        let row_start = Point::new(note.buffer_row, 0);
                        let row_text: String = buffer
                            .text_for_range(
                                row_start
                                    ..Point::new(note.buffer_row, buffer.line_len(note.buffer_row)),
                            )
                            .collect();
                        if row_text == note.line_text {
                            let text_anchor =
                                buffer.anchor_at(row_start.to_offset(&buffer.text), Bias::Right);
                            if let Some(anchor) = snapshot.anchor_in_excerpt(text_anchor) {
                                reanchor = Some(anchor);
                                outdated_now = false;
                            }
                        }
                    }
                } else if let Some(buffer_id) = buffer_for(note)
                    && snapshot.buffer_for_id(buffer_id).is_some()
                {
                    // The anchor is valid in the multibuffer, but a replaced
                    // buffer can leave it pointing at a different line. When
                    // the noted line is gone everywhere, the note is outdated.
                    let point = note.anchor.to_point(&snapshot);
                    if let Some((buffer_at, buffer_point)) = snapshot.point_to_buffer_point(point)
                        && buffer_at.remote_id() == buffer_id
                    {
                        let row = buffer_point.row;
                        let line: String = buffer_at
                            .text_for_range(
                                Point::new(row, 0)..Point::new(row, buffer_at.line_len(row)),
                            )
                            .collect();
                        if line != note.line_text {
                            outdated_now = true;
                        }
                    }
                }
            }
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
    pub(super) fn focus_diff_editor(&self, window: &mut Window, cx: &mut App) {
        let splittable = self.editor().read(cx);
        let handle = splittable.focus_handle(cx);
        window.focus(&handle, cx);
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
            self.focus_diff_editor(window, cx);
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

/// The saved note shown below its line: the text, and Edit and Delete that
/// appear when the mouse is over the note or the keyboard is on one of them.
/// A double-click edits it too.
fn saved_note_block(
    bcx: &mut editor::display_map::BlockContext,
    text: &str,
    view: &WeakEntity<ChangesView>,
    edit_handle: &FocusHandle,
    delete_handle: &FocusHandle,
) -> AnyElement {
    let block_index = match bcx.block_id {
        editor::display_map::BlockId::Custom(block_id) => {
            let view_for_index = view.clone();
            view_for_index
                .read_with(bcx.app, |changes, _| {
                    changes
                        .diff_notes
                        .notes
                        .iter()
                        .position(|note| note.block_id == Some(block_id))
                })
                .ok()
                .flatten()
        }
        _ => None,
    };
    let Some(index) = block_index else {
        return div()
            .id(bcx.block_id)
            .debug_selector(|| "inspector-diff-note".into())
            .flex_none()
            .w_full()
            .min_w_0()
            .pl(bcx.anchor_x)
            .child(Label::new(text.to_string()).size(LabelSize::Default))
            .into_any_element();
    };
    let group = SharedString::from(format!("diff-note-{index}"));
    let keyboard_visible =
        edit_handle.is_focused(bcx.window) || delete_handle.is_focused(bcx.window);
    let edit_view = view.clone();
    let delete_view = view.clone();
    let double_view = view.clone();
    let double_index = index;
    let edit_button = Button::new(("inspector-diff-note-edit", index), "Edit")
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Compact)
        .on_click(move |_, window, cx| {
            edit_view
                .update(cx, |view, cx| view.edit_diff_note(index, window, cx))
                .log_err();
        });
    let delete_button = Button::new(("inspector-diff-note-delete", index), "Delete")
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Compact)
        .on_click(move |_, window, cx| {
            delete_view
                .update(cx, |view, cx| view.delete_diff_note(index, window, cx))
                .log_err();
        });
    h_flex()
        .id(bcx.block_id)
        .group(group.clone())
        .debug_selector(|| "inspector-diff-note".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .pl(bcx.anchor_x)
        .gap(px(8.))
        .items_center()
        .on_mouse_up(
            MouseButton::Left,
            move |event: &gpui::MouseUpEvent, _window, cx| {
                if event.click_count == 2 {
                    double_view
                        .update(cx, |view, cx| {
                            let root = view.directory.clone();
                            let view_entity = cx.weak_entity();
                            if view.diff_notes.begin_editing(
                                double_index,
                                &view_entity,
                                &root,
                                _window,
                                cx,
                            ) {
                                cx.notify();
                            }
                        })
                        .log_err();
                }
            },
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(text.to_string()).size(LabelSize::Default)),
        )
        .child(
            div()
                .flex_none()
                .tab_index(0)
                .track_focus(edit_handle)
                .when(!keyboard_visible, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(crate::thread_view::named(
                    format!("inspector-diff-note-edit-{index}"),
                    edit_button,
                )),
        )
        .child(
            div()
                .flex_none()
                .tab_index(0)
                .track_focus(edit_handle)
                .when(!keyboard_visible, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(crate::thread_view::named(
                    format!("inspector-diff-note-delete-{index}"),
                    delete_button,
                )),
        )
        .into_any_element()
}

fn note_input_block(
    bcx: &mut editor::display_map::BlockContext,
    input: &Entity<Editor>,
    view: &WeakEntity<ChangesView>,
    root: &std::path::Path,
) -> AnyElement {
    let confirm_view = view.clone();
    let cancel_view = view.clone();
    let cancel_editor_view = view.clone();
    let field = ui::field(bcx.app)
        .flex_1()
        .min_w_0()
        .track_focus(&input.focus_handle(bcx.app))
        .child(div().flex_1().min_w_0().child(field_for_editor(
            input,
            Some(root.to_path_buf()),
            AgentText::Body,
            bcx.app,
        )));
    div()
        .id(bcx.block_id)
        .key_context("DiffNoteInput")
        .debug_selector(|| "inspector-diff-note-input".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .pl(bcx.anchor_x)
        .on_action(move |_: &Confirm, window, cx| {
            confirm_view
                .update(cx, |view, cx| view.finish_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(move |_: &Cancel, window, cx| {
            cancel_view
                .update(cx, |view, cx| view.cancel_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(move |_: &editor::actions::Cancel, window, cx| {
            cancel_editor_view
                .update(cx, |view, cx| view.cancel_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
        .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
        .child(field)
        .into_any_element()
}
