use std::path::PathBuf;

use collections::HashSet;
use editor::Editor;
use gpui::{App, Context, Entity, FocusHandle, Focusable as _, WeakEntity, Window};
use language::ToOffset as _;
use multi_buffer::Anchor;
use multi_buffer::ToPoint as _;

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

    /// How many saved notes the file at `path` has; a renamed file's notes
    /// sit under its new name, so they are counted there.
    pub(in crate::inspector) fn note_count_for_path(&self, path: &std::path::Path) -> usize {
        self.diff_notes.count_for_path(path)
    }

    /// Takes the diff to the first visible note of the file at `path`:
    /// unfolds the file if folded and scrolls its first note's line to the
    /// top. A file whose notes are all outdated has nowhere in the diff to
    /// go, so the diff only unfolds to its header.
    pub(in crate::inspector) fn reveal_first_note_for_path(
        &mut self,
        path: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal(path, window, cx);
        if let Some(note) = self.first_visible_note_for_path(path, cx) {
            self.scroll_to_note(&note, path, window, cx);
        }
        self.focus_diff_editor(window, cx);
        cx.notify();
    }

    fn first_visible_note_for_path(
        &self,
        path: &std::path::Path,
        cx: &App,
    ) -> Option<super::DiffNoteRef> {
        let hosts = self.note_hosts(cx);
        let snapshot_for = |host: &Entity<Editor>, cx: &App| {
            hosts
                .iter()
                .any(|candidate| candidate == host)
                .then(|| host.read(cx).buffer().read(cx).snapshot(cx))
        };
        self.diff_notes
            .first_visible_for_path(path, &snapshot_for, cx)
    }

    fn scroll_to_note(
        &self,
        note: &super::DiffNoteRef,
        path: &std::path::Path,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The note's own host: in Split an old-version note lives in the
        // left column, whose multibuffer is the only one holding its
        // base-text anchor; the two sides share the scroll row there.
        let rhs_editor = note.host.clone();
        let layout = rhs_editor.clone().update(cx, |rhs, cx| {
            let snapshot = rhs.display_snapshot(cx);
            let multibuffer = snapshot.buffer_snapshot();
            // The note's own buffer first, so a same-text line of the other
            // version cannot win; a replaced buffer only counts where the
            // noted row still holds the noted text.
            let point = note
                .anchor
                .is_valid(multibuffer)
                .then(|| note.anchor.to_point(multibuffer))
                .or_else(|| {
                    let mut candidates: Vec<language::BufferId> = Vec::new();
                    if let Some(own) = note.note_buffer_id {
                        candidates.push(own);
                    }
                    if let Some(main) = self.buffer_id_for_path(&path.to_path_buf(), cx)
                        && !candidates.contains(&main)
                    {
                        candidates.push(main);
                    }
                    candidates.iter().find_map(|buffer_id| {
                        let buffer = multibuffer.buffer_for_id(*buffer_id)?;
                        if buffer.max_point().row < note.buffer_row {
                            return None;
                        }
                        let row_text: String = buffer
                            .text_for_range(
                                language::Point::new(note.buffer_row, 0)
                                    ..language::Point::new(
                                        note.buffer_row,
                                        buffer.line_len(note.buffer_row),
                                    ),
                            )
                            .collect();
                        if row_text != note.line_text {
                            return None;
                        }
                        let offset =
                            language::Point::new(note.buffer_row, 0).to_offset(&buffer.text);
                        let anchor = multibuffer
                            .anchor_in_excerpt(buffer.anchor_at(offset, language::Bias::Right))?;
                        Some(anchor.to_point(multibuffer))
                    })
                })?;
            let display = snapshot.point_to_display_point(point, language::Bias::Right);
            let row = display.row().0;
            let max_row = snapshot.max_point().row().0;
            let line_height = rhs.style(cx).text.line_height_in_pixels(window.rem_size());
            let visible = rhs.visible_line_count().unwrap_or_else(|| {
                (window.viewport_size().height.as_f32() / line_height.as_f32()).max(1.) as f64
            });
            Some((row, max_row, visible))
        });
        if let Some((row, max_row, visible)) = layout {
            let target = (row as f64).min((max_row as f64 + 1.0 - visible).max(0.0));
            rhs_editor.update(cx, |rhs, cx| {
                rhs.set_scroll_position(gpui::point(0., target), window, cx);
            });
        }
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
