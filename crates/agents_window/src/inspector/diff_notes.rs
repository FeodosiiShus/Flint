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
use menu::{Cancel, Confirm};
use multi_buffer::{Anchor, MultiBufferSnapshot};
use ui::prelude::*;

use super::changes_view::ChangesView;
use crate::{text_style::AgentText, typing::field_for_editor};

pub(super) struct DiffNote {
    pub(super) formatted: String,
    pub(super) text: String,
    pub(super) path: PathBuf,
    pub(super) anchor: Anchor,
    /// The column the note was written in: in Split the old version has its
    /// own multibuffer, so blocks and anchors only live in that editor.
    pub(super) host: Entity<Editor>,
    pub(super) block_id: Option<CustomBlockId>,
}

pub(super) struct DiffNoteDraft {
    pub(super) formatted: String,
    pub(super) path: PathBuf,
    pub(super) anchor: Anchor,
    pub(super) host: Entity<Editor>,
    pub(super) editor: Entity<Editor>,
    pub(super) block_id: CustomBlockId,
}

/// A note whose field is open, with the text read from its editor when it ends.
pub(super) struct FinishedDraft {
    pub(super) formatted: String,
    pub(super) path: PathBuf,
    pub(super) anchor: Anchor,
    pub(super) host: Entity<Editor>,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct DiffNotes {
    notes: Vec<DiffNote>,
    editing: Option<DiffNoteDraft>,
}

impl DiffNotes {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.notes.len()
    }

    pub(super) fn begin(
        &mut self,
        formatted: String,
        path: PathBuf,
        anchor: Anchor,
        editor_entity: &Entity<Editor>,
        view: WeakEntity<ChangesView>,
        root: PathBuf,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.editing.is_some() {
            return false;
        }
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
        self.editing = Some(DiffNoteDraft {
            formatted,
            path,
            anchor,
            host: editor_entity.clone(),
            editor: input.clone(),
            block_id,
        });
        window.focus(&input.focus_handle(cx), cx);
        true
    }

    pub(super) fn push_note(&mut self, note: DiffNote) {
        self.notes.push(note);
    }

    /// Removes every block from the editor that hosts it and forgets the
    /// open field, so no draft outlives the blocks it was drawn with.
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
        if let Some(editing) = self.editing.take() {
            collect(editing.host, editing.block_id);
        }
        for (host, ids) in by_host {
            host.update(cx, |editor, cx| {
                editor.remove_blocks(ids, None, cx);
            });
        }
    }

    /// Ends the open field, removes its block from its own editor, and
    /// returns what was written, trimmed.
    pub(super) fn finish_editing(&mut self, cx: &mut App) -> Option<FinishedDraft> {
        let editing = self.editing.take()?;
        let text = editing.editor.read(cx).text(cx).trim().to_string();
        let host = editing.host.clone();
        host.update(cx, |editor, cx| {
            editor.remove_blocks(HashSet::from_iter([editing.block_id]), None, cx);
        });
        if text.is_empty() {
            return None;
        }
        Some(FinishedDraft {
            formatted: editing.formatted,
            path: editing.path,
            anchor: editing.anchor,
            host,
            text,
        })
    }

    pub(super) fn cancel_editing(&mut self, cx: &mut App) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        editing.host.update(cx, |editor, cx| {
            editor.remove_blocks(HashSet::from_iter([editing.block_id]), None, cx);
        });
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
        snapshot_for: &dyn Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot>,
        present: &HashSet<PathBuf>,
        cx: &mut App,
    ) {
        for note in &mut self.notes {
            if note.block_id.is_some() || !present.contains(&note.path) {
                continue;
            }
            let Some(snapshot) = snapshot_for(&note.host, cx) else {
                continue;
            };
            if !note.anchor.is_valid(&snapshot) {
                continue;
            }
            let host = note.host.clone();
            note.block_id = Self::insert_saved_block(&host, note.anchor, &note.text, cx);
        }
    }

    pub(super) fn take_all_sorted(
        &mut self,
        snapshot_for: &dyn Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot>,
        cx: &App,
    ) -> Vec<(String, String)> {
        let mut notes = std::mem::take(&mut self.notes);
        notes.sort_by(|left, right| {
            left.path.cmp(&right.path).then_with(|| {
                use multi_buffer::ToPoint as _;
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
    fn note_hosts(&self, cx: &App) -> Vec<Entity<Editor>> {
        let splittable = self.editor().read(cx);
        let mut hosts = vec![splittable.rhs_editor().clone()];
        if let Some(lhs) = splittable.lhs_editor() {
            hosts.push(lhs.clone());
        }
        hosts
    }

    fn note_snapshot_for(
        hosts: &[Entity<Editor>],
    ) -> impl Fn(&Entity<Editor>, &App) -> Option<MultiBufferSnapshot> + '_ {
        move |host: &Entity<Editor>, cx: &App| {
            hosts
                .iter()
                .any(|candidate| candidate == host)
                .then(|| host.read(cx).buffer().read(cx).snapshot(cx))
        }
    }

    pub(super) fn sync_note_blocks(&mut self, cx: &mut Context<Self>) {
        if self.diff_notes.is_empty() {
            return;
        }
        let present = self
            .files
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<HashSet<PathBuf>>();
        let hosts = self.note_hosts(cx);
        let snapshot_for = Self::note_snapshot_for(&hosts);
        self.diff_notes.sync_blocks(&snapshot_for, &present, cx);
    }

    pub(super) fn begin_diff_note(
        &mut self,
        formatted: String,
        path: PathBuf,
        anchor: Anchor,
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
            editor_entity,
            view,
            root,
            window,
            cx,
        );
        cx.notify();
    }

    pub(super) fn finish_diff_note_input(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(finished) = self.diff_notes.finish_editing(cx) else {
            cx.notify();
            return;
        };
        let hosts = self.note_hosts(cx);
        let snapshot_for = Self::note_snapshot_for(&hosts);
        let block_id = snapshot_for(&finished.host, cx)
            .filter(|snapshot| finished.anchor.is_valid(snapshot))
            .and_then(|_| {
                DiffNotes::insert_saved_block(&finished.host, finished.anchor, &finished.text, cx)
            });
        let note = DiffNote {
            formatted: finished.formatted,
            text: finished.text,
            path: finished.path,
            anchor: finished.anchor,
            host: finished.host,
            block_id,
        };
        self.diff_notes.push_note(note);
        cx.notify();
    }

    pub(super) fn cancel_diff_note_input(&mut self, cx: &mut Context<Self>) {
        self.diff_notes.cancel_editing(cx);
        cx.notify();
    }

    pub(super) fn diff_notes_count(&self) -> usize {
        self.diff_notes.len()
    }

    pub(super) fn take_diff_notes_for_send(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(String, String)> {
        self.diff_notes.remove_blocks(cx);
        let hosts = self.note_hosts(cx);
        let snapshot_for = Self::note_snapshot_for(&hosts);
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
                .ok();
        })
        .on_action(move |_: &Cancel, _window, cx| {
            cancel_view
                .update(cx, |view, cx| view.cancel_diff_note_input(cx))
                .ok();
        })
        .on_action(move |_: &editor::actions::Cancel, _window, cx| {
            cancel_editor_view
                .update(cx, |view, cx| view.cancel_diff_note_input(cx))
                .ok();
        })
        .child(field)
        .into_any_element()
}
