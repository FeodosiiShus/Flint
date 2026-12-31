use anyhow::Result;
use buffer_diff::BufferDiff;
use collections::HashSet;
use editor::{
    EditorEvent,
    actions::{Redo, Undo},
    multibuffer_context_lines,
};
use git::{repository::RepoPath, status::FileStatus};
use gpui::{App, Context, Entity, Focusable as _, Subscription, Task, Window};
use language::{Buffer, BufferId, DiskState};
use multi_buffer::PathKey;
use project::{ConflictSet, Project};
use util::ResultExt as _;

use super::{BufferSubscriptions, DiffMultibuffer};

/// A buffer whose file left the diff (it matches the base again, usually
/// because it was just saved) but whose latest edit can still be undone.
/// Kept alive, with its live diff and conflict subscriptions, so undo can
/// bring the hunk back instead of losing it.
pub(super) struct RetainedBuffer {
    pub(super) repo_path: RepoPath,
    pub(super) subscriptions: BufferSubscriptions,
}

/// How many removed files stay undoable. Older ones are forgotten, least
/// recently removed first.
pub(super) const MAX_RETAINED_BUFFERS: usize = 32;

impl RetainedBuffer {
    fn display_buffer_id(&self, cx: &App) -> BufferId {
        self.subscriptions.display_buffer.read(cx).remote_id()
    }

    /// Whether this buffer may be written to disk by a save of the diff:
    /// it is dirty, can be written, is not conflicted, and was not deleted.
    pub(super) fn can_save(&self, cx: &App) -> bool {
        let buffer = self.subscriptions.main_buffer.read(cx);
        buffer.is_dirty()
            && !buffer.read_only()
            && !buffer.has_conflict()
            && buffer.file().is_some_and(|file| {
                !matches!(
                    file.disk_state(),
                    DiskState::Deleted | DiskState::Historic { .. }
                )
            })
    }
}

impl DiffMultibuffer {
    pub(crate) fn forwards_editor_event(event: &EditorEvent) -> bool {
        *event == EditorEvent::BufferEdited
            || matches!(event, EditorEvent::SelectionsChanged { local: true })
    }

    /// Keeps a buffer whose file left the diff alive while its last edit can
    /// still be undone. A file that stays changed under a new status is not
    /// retained: keeping its diff alive would show the stale pre-change diff
    /// when it is registered again.
    pub(super) fn retain_buffer(
        &mut self,
        repo_path: RepoPath,
        subscriptions: BufferSubscriptions,
    ) {
        self.retained_buffers
            .retain(|(existing, _)| existing != &repo_path);
        self.retained_buffers.push((
            repo_path.clone(),
            RetainedBuffer {
                repo_path,
                subscriptions,
            },
        ));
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
                .position(|(_, buffer)| buffer.display_buffer_id(cx) == *buffer_id)
            {
                let (_, buffer) = self.retained_buffers.remove(index);
                retained.push(buffer);
            } else if let Some(repo_path) = self
                .buffer_subscriptions
                .iter()
                .find(|(_, subscriptions)| {
                    subscriptions.display_buffer.read(cx).remote_id() == *buffer_id
                })
                .map(|(repo_path, _)| repo_path.clone())
            {
                let subscriptions = self.buffer_subscriptions.remove(&repo_path);
                if let Some(subscriptions) = subscriptions {
                    retained.push(RetainedBuffer {
                        repo_path: repo_path.clone(),
                        subscriptions,
                    });
                } else {
                    still_missing.insert(*buffer_id);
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
            for buffer in retained {
                let repo_path = buffer.repo_path.clone();
                self.retained_buffers.push((repo_path, buffer));
            }
            return true;
        }

        for buffer in &retained {
            self.readmit_retained(buffer, window, cx);
        }
        cx.notify();

        let rhs_editor = self.editor.read(cx).rhs_editor().clone();
        if redo {
            rhs_editor.update(cx, |editor, cx| {
                eprintln!("DIAG retained redo call");
                editor.redo(&Redo, window, cx);
            });
        } else {
            rhs_editor.update(cx, |editor, cx| {
                eprintln!("DIAG retained undo call");
                editor.undo(&Undo, window, cx);
            });
        }
        // Route the result through the item's autosave, like a normal edit:
        // the pane checks the autosave setting and the conflict/deleted
        // guards before writing. Only a buffer the undo actually changed
        // (dirty now) counts, so a stale peek never saves anything.
        let changed: Vec<Entity<Buffer>> = retained
            .iter()
            .filter(|buffer| buffer.can_save(cx))
            .map(|buffer| buffer.subscriptions.main_buffer.clone())
            .collect();
        if !changed.is_empty() {
            cx.emit(EditorEvent::BufferEdited);
        }
        true
    }

    /// Whether a reported edit is a genuine one (typing, Restore, undo)
    /// rather than the diff refreshing its excerpts or recalculating a diff:
    /// a refresh never makes a clean buffer dirty, and a genuine edit always
    /// does (until saved), so only forward while some buffer is dirty. A
    /// refresh still running also reshapes excerpts, which must not count
    /// even while an unrelated buffer has unsaved edits.
    pub(super) fn should_forward_edit(&self, cx: &App) -> bool {
        self.suppress_edit_events == 0
            && self._task.is_ready()
            && (self
                .multibuffer
                .read(cx)
                .all_buffers()
                .iter()
                .any(|buffer| buffer.read(cx).is_dirty())
                || self
                    .retained_buffers
                    .iter()
                    .any(|(_, buffer)| buffer.can_save(cx)))
    }

    /// Chains the save of dirty retained buffers after another save task.
    /// Retained buffers have no excerpt, so the editor's save does not reach
    /// them; they are saved only with the same guards the item's autosave
    /// applies (dirty, writable, not conflicted, not deleted).
    pub(super) fn save_after(
        &self,
        first: Task<Result<()>>,
        project: Entity<Project>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let retained: HashSet<Entity<Buffer>> = self
            .retained_buffers
            .iter()
            .filter(|(_, buffer)| buffer.can_save(cx))
            .map(|(_, buffer)| buffer.subscriptions.main_buffer.clone())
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

    pub(super) fn readmit_retained(
        &mut self,
        retained: &RetainedBuffer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscriptions = &retained.subscriptions;
        self.suppress_edit_events += 1;
        self.editor.update(cx, |editor, cx| {
            let snapshot = subscriptions.display_buffer.read(cx).snapshot();
            let full = language::Point::zero()..snapshot.max_point();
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
        self.suppress_edit_events -= 1;
        cx.notify();
        if self.focus_handle.is_focused(window) {
            self.editor.update(cx, |editor, cx| {
                editor.focus_handle(cx).focus(window, cx);
            });
        }
    }
}
