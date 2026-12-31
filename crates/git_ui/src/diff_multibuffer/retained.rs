use anyhow::Result;
use collections::HashSet;
use editor::{
    EditorEvent,
    actions::{Redo, Undo},
    multibuffer_context_lines,
};
use git::repository::RepoPath;
use gpui::{App, Context, Entity, Focusable as _, Task, Window};
use language::{Buffer, BufferId, DiskState, Point};
use project::Project;

use super::{BufferSubscriptions, DiffMultibuffer};

/// A buffer whose file left the diff (it matches the base again, usually
/// because it was just saved) but whose latest edit can still be undone.
/// Kept alive, with its live diff and conflict subscriptions, so undo can
/// bring the hunk back instead of losing it.
pub(super) struct RetainedBuffer {
    pub(super) repo_path: RepoPath,
    subscriptions: BufferSubscriptions,
}

/// How many removed files stay undoable. Older ones are forgotten, least
/// recently removed first.
const MAX_RETAINED_BUFFERS: usize = 32;

impl RetainedBuffer {
    fn display_buffer_id(&self, cx: &App) -> BufferId {
        self.subscriptions.display_buffer.read(cx).remote_id()
    }

    /// The buffer a save of this diff would write for this file: the base
    /// of the excerpted display buffer, like the editor's own save.
    pub(super) fn save_target(&self, cx: &App) -> Entity<Buffer> {
        self.subscriptions
            .display_buffer
            .read(cx)
            .base_buffer()
            .unwrap_or_else(|| self.subscriptions.display_buffer.clone())
    }

    /// Whether this buffer may be written to disk by an autosave of the
    /// diff: it is dirty, can be written, is not conflicted, and was not
    /// deleted. The item-level autosave gate cannot see per-buffer
    /// deletions inside a multi-file diff, so the retained-save path
    /// applies the same guards the editor's autosave filter does.
    pub(super) fn can_save(&self, cx: &App) -> bool {
        let target = self.save_target(cx);
        let buffer = target.read(cx);
        buffer.is_dirty()
            && !buffer.read_only()
            && !buffer.has_conflict()
            && is_savable_file(buffer.file().map(|file| file.disk_state()))
    }
}

/// Whether a buffer's file may be written by an autosave: a file that is
/// present, new or untitled — never one deleted on disk or a historic
/// (version-control) buffer.
pub(super) fn is_savable_file(disk_state: Option<DiskState>) -> bool {
    !matches!(
        disk_state,
        Some(DiskState::Deleted | DiskState::Historic { .. })
    )
}

impl DiffMultibuffer {
    pub(crate) fn forwards_editor_event(event: &EditorEvent) -> bool {
        *event == EditorEvent::BufferEdited
            || matches!(event, EditorEvent::SelectionsChanged { local: true })
    }

    /// Keeps a buffer whose file left the diff alive while its last edit can
    /// still be undone.
    pub(super) fn retain_buffer(&mut self, subscription: BufferSubscriptions) {
        let repo_path = subscription.repo_path.clone();
        self.retained_buffers
            .retain(|buffer| buffer.repo_path != repo_path);
        self.retained_buffers.push(RetainedBuffer {
            repo_path,
            subscriptions: subscription,
        });
        while self.retained_buffers.len() > MAX_RETAINED_BUFFERS {
            self.retained_buffers.remove(0);
        }
    }

    /// Handles undo or redo when its transaction belongs to a file that left
    /// the view after being saved: that file (matched by buffer id) comes
    /// back with its hunk and the editor undoes there, so the result is an
    /// ordinary dirty-buffer edit and reaches disk through the usual
    /// autosave, like in a normal tab.
    ///
    /// Returns `true` when the action must not reach the editor's own
    /// handler: either this handled it, or the transaction is blocked by a
    /// buffer this view cannot bring back, in which case doing nothing is
    /// better than silently undoing an older edit in another file.
    pub(super) fn undo_or_redo_retained(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let multibuffer = self.multibuffer.read(cx);
        let Some((_, missing_ids)) = (if redo {
            multibuffer.next_redo_missing_buffer_ids()
        } else {
            multibuffer.next_undo_missing_buffer_ids()
        }) else {
            return false;
        };
        let missing: HashSet<BufferId> = missing_ids.into_iter().collect();

        // Readmit exactly the buffers the blocking transaction needs, matched
        // by their display-buffer id: retained ones first, then any whose
        // subscription is still registered (the excerpt was re-registered
        // with no hunks instead of being removed).
        let mut retained: Vec<RetainedBuffer> = Vec::new();
        let mut still_missing: HashSet<BufferId> = HashSet::default();
        for buffer_id in &missing {
            if let Some(index) = self
                .retained_buffers
                .iter()
                .position(|buffer| buffer.display_buffer_id(cx) == *buffer_id)
            {
                let buffer = self.retained_buffers.remove(index);
                // The file may have been reloaded as a new buffer since it
                // left (the store only holds buffers weakly, and this view
                // was the only thing keeping the old one alive). If the
                // diff already shows the file from a different buffer,
                // readmitting the old one would show it twice; forget it
                // and swallow the action rather than undoing an older edit
                // in another file.
                let live_is_other = self
                    .buffer_subscriptions
                    .get(&buffer.repo_path)
                    .is_some_and(|live| live.display_buffer.read(cx).remote_id() != *buffer_id);
                if live_is_other {
                    self.retained_buffers.extend(retained);
                    return true;
                }
                retained.push(buffer);
            } else if let Some(repo_path) = self
                .buffer_subscriptions
                .iter()
                .find(|(_, subscriptions)| {
                    subscriptions.display_buffer.read(cx).remote_id() == *buffer_id
                })
                .map(|(repo_path, _)| repo_path.clone())
            {
                match self.buffer_subscriptions.remove(&repo_path) {
                    Some(subscriptions) => retained.push(RetainedBuffer {
                        repo_path: repo_path.clone(),
                        subscriptions,
                    }),
                    None => {
                        still_missing.insert(*buffer_id);
                    }
                }
            } else {
                still_missing.insert(*buffer_id);
            }
        }

        if retained.is_empty() {
            // The blocking edit cannot be brought back in this view; never
            // fall through to undoing an older edit instead.
            return true;
        }
        if !still_missing.is_empty() {
            // Only part of the transaction could be readmitted; put them
            // back rather than undoing half of it.
            self.retained_buffers.extend(retained);
            return true;
        }

        for buffer in &retained {
            self.readmit_retained(buffer, window, cx);
        }
        cx.notify();

        let rhs_editor = self.editor.read(cx).rhs_editor().clone();
        if redo {
            rhs_editor.update(cx, |editor, cx| editor.redo(&Redo, window, cx));
        } else {
            rhs_editor.update(cx, |editor, cx| editor.undo(&Undo, window, cx));
        }
        // The undo made the readmitted buffer dirty again, and it is
        // excerpted again, so from here it is an ordinary edit in the view:
        // the editor's BufferEdited (from the undo above) starts the usual
        // delayed autosave, and an explicit save reaches it through its
        // excerpt. Keep its subscription registered, so the next time the
        // file leaves the diff it is retained again.
        for buffer in retained {
            self.buffer_subscriptions
                .insert(buffer.repo_path.clone(), buffer.subscriptions);
        }
        true
    }

    /// Chains the save of dirty retained buffers after another save task.
    /// Retained buffers have no excerpt, so the editor's save does not
    /// reach them; they are saved only with the same guards the item's
    /// autosave applies (dirty, writable, not conflicted, not deleted).
    pub(super) fn save_after(
        &self,
        first: Task<Result<()>>,
        project: Entity<Project>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let retained: HashSet<Entity<Buffer>> = self
            .retained_buffers
            .iter()
            .filter(|buffer| buffer.can_save(cx))
            .map(|buffer| buffer.save_target(cx))
            .collect();
        if retained.is_empty() {
            return first;
        }
        cx.spawn(async move |_, cx| {
            first.await?;
            project
                .update(cx, |project, cx| project.save_buffers(retained, cx))
                .await
        })
    }

    /// Forwards genuine edits (typing, Restore, undo) as `BufferEdited`, so
    /// the pane starts the usual delayed autosave. The multibuffer reports
    /// those with the edited buffer and a dirty buffer; excerpt reshapes
    /// and diff recalculations have no edited buffer and are not edits.
    /// Edits typed while a refresh is still running count too.
    pub(super) fn handle_multibuffer_event(
        &mut self,
        event: &multi_buffer::Event,
        cx: &mut Context<Self>,
    ) {
        if let multi_buffer::Event::Edited {
            edited_buffer: Some(buffer),
            ..
        } = event
            && (buffer.read(cx).is_dirty()
                || self
                    .multibuffer
                    .read(cx)
                    .all_buffers()
                    .iter()
                    .any(|buffer| buffer.read(cx).is_dirty())
                || self
                    .retained_buffers
                    .iter()
                    .any(|buffer| buffer.can_save(cx)))
        {
            cx.emit(EditorEvent::BufferEdited);
        }
    }

    pub(super) fn readmit_retained(
        &mut self,
        retained: &RetainedBuffer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscriptions = &retained.subscriptions;
        self.editor.update(cx, |editor, cx| {
            let snapshot = subscriptions.display_buffer.read(cx).snapshot();
            let full = Point::zero()..snapshot.max_point();
            editor.update_excerpts_for_path(
                subscriptions.path_key.clone(),
                subscriptions.display_buffer.clone(),
                [full],
                multibuffer_context_lines(cx),
                subscriptions._diff.clone(),
                cx,
            );
            if let Some(conflict_set) = &subscriptions._conflict_set {
                editor.rhs_editor().update(cx, |editor, cx| {
                    crate::conflict_view::buffer_ranges_updated(editor, conflict_set.clone(), cx);
                });
            }
        });
        cx.notify();
        if self.focus_handle.is_focused(window) {
            self.editor.update(cx, |editor, cx| {
                editor.focus_handle(cx).focus(window, cx);
            });
        }
    }
}
