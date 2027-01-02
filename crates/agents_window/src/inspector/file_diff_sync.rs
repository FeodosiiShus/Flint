//! How far the diff of an open file is in step with its text.

use super::file_view::{base_text, configure_file_editor_sides, deleted_note, desired_file_base};
use super::*;
use gpui::EntityId;

pub(super) struct FileDiffSync {
    text_revision: u64,
    synced_text: u64,
    synced_base: Option<FileTabBase>,
    _editor_sides: Option<Subscription>,
    _diff_sync: Task<()>,
}

/// What syncing a tab's diff has to do next.
pub(super) enum FileSync {
    Nothing,
    Replace(FileContent),
    ReadAgain,
    ApplyPlace,
    SyncDiff { base: FileTabBase, revision: u64 },
}

impl FileDiffSync {
    pub(super) fn new() -> Self {
        Self {
            text_revision: 0,
            synced_text: 0,
            synced_base: None,
            _editor_sides: None,
            _diff_sync: Task::ready(()),
        }
    }

    /// A freshly loaded text needs its base and diff found again.
    pub(super) fn text_loaded(&mut self) {
        self.text_revision += 1;
        self.synced_base = None;
    }

    /// The text in the loaded editor was replaced.
    pub(super) fn text_revised(&mut self) {
        self.text_revision += 1;
    }

    pub(super) fn revision(&self) -> u64 {
        self.text_revision
    }

    pub(super) fn target_base(&self, desired: Option<FileTabBase>) -> FileTabBase {
        desired
            .or_else(|| self.synced_base.clone())
            .unwrap_or(FileTabBase::Text)
    }

    pub(super) fn is_synced(&self, base: &FileTabBase, revision: u64) -> bool {
        self.synced_base.as_ref() == Some(base) && self.synced_text == revision
    }

    pub(super) fn sync_with_new_editor(&mut self, base: FileTabBase, sides: Subscription) {
        self._editor_sides = Some(sides);
        self.synced_base = Some(base);
        self.synced_text = self.text_revision;
    }

    pub(super) fn mark_synced(&mut self, base: &FileTabBase, revision: u64) {
        self.synced_base = Some(base.clone());
        self.synced_text = revision;
    }

    pub(super) fn track_sync(&mut self, task: Task<()>) {
        self._diff_sync = task;
    }
}

impl FileTab {
    pub(super) fn sync_action(&self, changes: &[ChangedFile]) -> FileSync {
        let change = changes
            .iter()
            .find(|change| change.diff.path.as_path() == self.path.as_path());
        if self.disk.is_deleted()
            && let Some(action) = self.deleted_action(change)
        {
            return action;
        }
        let FileContent::Loaded { .. } = &self.content else {
            return FileSync::Nothing;
        };
        let base = self
            .diff_sync
            .target_base(desired_file_base(changes, &self.path));
        let revision = self.diff_sync.revision();
        if !self.diff_sync.is_synced(&base, revision) {
            return FileSync::SyncDiff { base, revision };
        }
        if self.place.is_some() {
            FileSync::ApplyPlace
        } else {
            FileSync::Nothing
        }
    }

    fn deleted_action(&self, change: Option<&ChangedFile>) -> Option<FileSync> {
        let Some(change) = change else {
            return Some(
                self.failed_action(SharedString::new_static("The file no longer exists.")),
            );
        };
        if let Some(note) = deleted_note(change) {
            return Some(self.failed_action(SharedString::from(note)));
        }
        if matches!(
            &self.content,
            FileContent::Loaded { .. } | FileContent::Loading
        ) {
            None
        } else {
            Some(FileSync::ReadAgain)
        }
    }

    fn failed_action(&self, note: SharedString) -> FileSync {
        let already = matches!(&self.content, FileContent::Failed(error) if error == &note);
        if already {
            FileSync::Nothing
        } else {
            FileSync::Replace(FileContent::Failed(note))
        }
    }

    pub(super) fn sync_diff(
        &mut self,
        changes: &[ChangedFile],
        base: FileTabBase,
        revision: u64,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let FileContent::Loaded { text_diff, editor } = &self.content else {
            return;
        };
        let path = self.path.clone();
        let has_entry = changes
            .iter()
            .any(|change| change.diff.path.as_path() == path.as_path());
        let buffer = text_diff.buffer.clone();
        let base_text = base_text(&base, &buffer, cx);
        let editor_id = editor.entity_id();
        let editor_handle = editor.downgrade();
        if has_entry {
            let multibuffer = editor.read(cx).rhs_editor().read(cx).buffer().clone();
            let buffer_id = buffer.read(cx).remote_id();
            let diff = text_diff.diff.clone();
            multibuffer.update(cx, |multibuffer, cx| {
                if multibuffer.diff_for(buffer_id).is_none() {
                    multibuffer.add_diff(diff, cx);
                }
            });
        }
        let set_base = text_diff.set_base_text(base_text, cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            set_base.await;
            this.update_in(cx, |this, window, cx| {
                let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return;
                };
                if !tab.sync_if_same_editor(editor_id, &base, revision) {
                    return;
                }
                tab.refresh_editor_sides(editor_handle, window, cx);
                this.apply_file_place(&path, window, cx);
            })
            .log_err();
        });
        self.diff_sync.track_sync(task);
    }

    fn sync_if_same_editor(
        &mut self,
        editor_id: EntityId,
        base: &FileTabBase,
        revision: u64,
    ) -> bool {
        let FileContent::Loaded { editor, .. } = &self.content else {
            return false;
        };
        if editor.entity_id() != editor_id {
            return false;
        }
        self.diff_sync.mark_synced(base, revision);
        true
    }

    fn refresh_editor_sides(
        &self,
        editor_handle: WeakEntity<SplittableEditor>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if let Some(editor) = editor_handle.upgrade() {
            editor.update(cx, |editor, cx| editor.update_split(window, cx));
            let inspector = cx.weak_entity();
            configure_file_editor_sides(&editor, &self.path, inspector, cx);
        }
    }
}
