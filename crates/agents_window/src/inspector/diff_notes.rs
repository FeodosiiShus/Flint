use std::{path::PathBuf, sync::Arc};

use collections::HashSet;
use editor::{
    Editor,
    display_map::{BlockPlacement, BlockProperties, BlockStyle, CustomBlockId, RenderBlock},
};
use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, InteractiveElement as _, ParentElement as _,
    WeakEntity, Window, div,
};
use language::{Bias, Point, ToOffset as _};
use menu::{Cancel, Confirm};
use multi_buffer::{Anchor, MultiBufferSnapshot, ToPoint as _};
use ui::prelude::*;
use util::ResultExt as _;

use super::changes_view::{ChangesView, content_buffer_id};
use crate::{text_style::AgentText, typing::field_for_editor};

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
}

#[derive(Default)]
pub(super) struct DiffNotes {
    pub(super) notes: Vec<DiffNote>,
    editing: Option<usize>,
}

impl DiffNotes {
    /// Ends the open field in place: the note keeps the text it holds and
    /// its input block is swapped for a saved block, or it goes away when
    /// the text is empty. Returns whether a saved note was kept.
    pub(super) fn finish_editing_in_place(&mut self, cx: &mut App) -> bool {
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
        let block_id = Self::insert_saved_block(&host, anchor, &text, cx);
        if let Some(note) = self.notes.get_mut(index) {
            note.block_id = block_id;
        }
        true
    }

    pub(super) fn cancel_editing(&mut self, cx: &mut App) {
        let Some(index) = self.editing.take() else {
            return;
        };
        if index >= self.notes.len() {
            return;
        }
        let note = self.notes.remove(index);
        if let Some(block_id) = note.block_id {
            note.host.update(cx, |editor, cx| {
                editor.remove_blocks(HashSet::from_iter([block_id]), None, cx);
            });
        }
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
        // line first, then the new field opens.
        self.finish_editing_in_place(cx);
        let input = cx.new(|cx| {
            let mut input = Editor::single_line(window, cx);
            input.set_placeholder_text("Add a note…", window, cx);
            input
        });
        let input_for_block = input.clone();
        let root_for_block = root;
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
            if keep_absent(&note.path)
                && let Some(block_id) = note.block_id.take()
            {
                collect(note.host.clone(), block_id);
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

    pub(super) fn insert_saved_block(
        editor_entity: &Entity<Editor>,
        anchor: Anchor,
        text: &str,
        cx: &mut App,
    ) -> Option<CustomBlockId> {
        let text = text.to_string();
        let render: RenderBlock = Arc::new(move |bcx| {
            div()
                .id(bcx.block_id)
                .debug_selector(|| "inspector-diff-note".into())
                .flex_none()
                .w_full()
                .min_w_0()
                .pl(bcx.anchor_x)
                .child(Label::new(text.clone()).size(LabelSize::Default))
                .into_any_element()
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
        ids.first().copied()
    }

    pub(super) fn sync_blocks(
        &mut self,
        snapshot_for: &impl Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot>,
        buffer_for: &impl Fn(&DiffNote) -> Option<language::BufferId>,
        present: &HashSet<PathBuf>,
        cx: &mut App,
    ) {
        for note in &mut self.notes {
            if note.editor.is_some() || note.block_id.is_some() {
                continue;
            }
            if !present.contains(&note.path) {
                continue;
            }
            // A replaced buffer invalidates the old anchor; only re-anchor
            // when the stored row still holds the noted line.
            let Some(snapshot) = snapshot_for(&note.host, cx) else {
                continue;
            };
            if !note.anchor.is_valid(&snapshot) {
                let Some(buffer_id) = buffer_for(note) else {
                    continue;
                };
                let Some(buffer) = snapshot.buffer_for_id(buffer_id) else {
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
                if row_text != note.line_text {
                    continue;
                }
                let text_anchor = buffer.anchor_at(row_start.to_offset(&buffer.text), Bias::Right);
                let Some(anchor) = snapshot.anchor_in_excerpt(text_anchor) else {
                    continue;
                };
                note.anchor = anchor;
            }
            let host = note.host.clone();
            note.block_id = Self::insert_saved_block(&host, note.anchor, &note.text, cx);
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
        self.diff_notes
            .sync_blocks(&snapshot_for, &buffer_for, &present, cx);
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
        self.diff_notes.finish_editing_in_place(cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(super) fn cancel_diff_note_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.diff_notes.cancel_editing(cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(super) fn take_diff_notes_for_send(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(String, String)> {
        // Send while a field with text is open sends that text as a note too.
        self.diff_notes.finish_editing_in_place(cx);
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
        .child(field)
        .into_any_element()
}
