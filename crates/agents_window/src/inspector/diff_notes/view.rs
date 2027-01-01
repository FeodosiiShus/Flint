use std::path::PathBuf;

use collections::HashSet;
use editor::Editor;
use gpui::{App, Context, Entity, FocusHandle, Focusable as _, WeakEntity, Window};
use multi_buffer::Anchor;

use super::super::changes_view::{ChangesView, content_buffer_id};
use super::{DiffNote, migrate};
use crate::thread_view::relative_path;

impl ChangesView {
    /// Whether the diff editor is rendered right now: the inspector shows
    /// it only when the changes list is non-empty and its files are loaded.
    pub(in crate::inspector) fn diff_editor_rendered(&self, _cx: &App) -> bool {
        !self.files.is_empty()
    }

    pub(in crate::inspector) fn focus_diff_editor(&self, window: &mut Window, cx: &mut App) {
        let splittable = self.editor().read(cx);
        let handle = splittable.focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Gives the keyboard back after a note's field or a note itself went
    /// away: to the diff editor when it is rendered, else to the next
    /// remaining outdated Delete button, else nowhere in particular. The
    /// target is only known once the removed element is gone from the
    /// paint, so the focus move is deferred to the next frame.
    pub(in crate::inspector) fn park_focus_after_delete(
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

    pub(in crate::inspector) fn buffer_id_for_path(
        &self,
        path: &PathBuf,
        cx: &App,
    ) -> Option<language::BufferId> {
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

    pub(in crate::inspector) fn sync_note_blocks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.diff_notes.sync_blocks(
            &snapshot_for,
            &buffer_for,
            &present,
            &view,
            &root,
            window,
            cx,
        );
    }

    fn migrate_note_hosts(&mut self, hosts: &[Entity<Editor>], cx: &mut App) {
        migrate::migrate_notes(self, hosts, cx);
    }

    /// Gives the note at `index` the focus handle its outdated Delete
    /// button is rendered with, creating one on first sight.
    pub(in crate::inspector) fn outdated_delete_handle(
        &mut self,
        index: usize,
        cx: &mut App,
    ) -> FocusHandle {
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
    pub(in crate::inspector) fn outdated_notes(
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
    pub(in crate::inspector) fn edit_diff_note(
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

    pub(in crate::inspector) fn delete_diff_note(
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

    pub(in crate::inspector) fn begin_diff_note(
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

    pub(in crate::inspector) fn finish_diff_note_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes.finish_editing_in_place(&view, &root, cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(in crate::inspector) fn cancel_diff_note_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let root = self.directory.clone();
        self.diff_notes.cancel_editing(&view, &root, cx);
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    pub(in crate::inspector) fn take_diff_notes_for_send(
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
