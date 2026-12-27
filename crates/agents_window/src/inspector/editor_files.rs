//! What the editor windows have of the open files, which may not be saved yet.

use gpui::{EntityId, WeakEntity};
use language::{BufferEvent, Rope};
use project::{Project, buffer_store::BufferStoreEvent};
use workspace::{AppState, Workspace};

use super::*;

/// Tells when the files of the panel change in an editor.
#[derive(Default)]
pub(super) struct EditorFiles {
    projects: HashMap<EntityId, Subscription>,
    buffers: HashMap<(PathBuf, EntityId), [Subscription; 2]>,
}

fn editor_projects(cx: &App) -> Vec<Entity<Project>> {
    let Some(app_state) = AppState::try_global(cx) else {
        return Vec::new();
    };
    app_state
        .workspace_store
        .read(cx)
        .workspaces()
        .filter_map(WeakEntity::upgrade)
        .map(|workspace| workspace.read(cx).project().clone())
        .collect()
}

fn buffer_of(project: &Entity<Project>, path: &Path, cx: &App) -> Option<Entity<Buffer>> {
    let project = project.read(cx);
    let project_path = project.project_path_for_absolute_path(path, cx)?;
    project.get_open_buffer(&project_path, cx)
}

/// The text of a file with changes that an editor has not saved. Every other file is on disk as
/// the editor has it.
pub(super) fn unsaved_text(path: &Path, cx: &App) -> Option<Rope> {
    editor_projects(cx)
        .iter()
        .filter_map(|project| buffer_of(project, path, cx))
        .map(|buffer| buffer.read(cx))
        .find(|buffer| buffer.is_dirty() && buffer.len() as u64 <= MAX_FILE_BYTES)
        .map(|buffer| buffer.as_rope().clone())
}

impl Inspector {
    /// An editor window can open while the panel is on screen, and its files count as well.
    pub(super) fn follow_new_editors(&self, cx: &mut Context<Self>) -> Subscription {
        let changes = self.disk_sync.changes.clone();
        // It is among the editors only once it is made, which is when the change is taken.
        cx.observe_new(move |_: &mut Workspace, _, _| {
            changes.add(|changes| changes.editor_files = true)
        })
    }

    pub(super) fn sync_editor_files(&mut self, cx: &mut Context<Self>) {
        if !self.disk_sync.is_watching() {
            return;
        }
        let mut previous = std::mem::take(&mut self.disk_sync.editor_files);
        let mut current = EditorFiles::default();
        for project in editor_projects(cx) {
            let store = project.read(cx).buffer_store().clone();
            let subscription = previous
                .projects
                .remove(&store.entity_id())
                .unwrap_or_else(|| {
                    cx.subscribe(&store, |this, _, event, _| match event {
                        BufferStoreEvent::BufferAdded(_)
                        | BufferStoreEvent::BufferChangedFilePath { .. } => this
                            .disk_sync
                            .changes
                            .add(|changes| changes.editor_files = true),
                        BufferStoreEvent::SharedBufferClosed(..)
                        | BufferStoreEvent::BufferDropped(_) => {}
                    })
                });
            current.projects.insert(store.entity_id(), subscription);
            for tab in &self.tabs {
                let Some(buffer) = buffer_of(&project, &tab.path, cx) else {
                    continue;
                };
                let key = (tab.path.clone(), buffer.entity_id());
                let subscriptions = previous.buffers.remove(&key).unwrap_or_else(|| {
                    if buffer.read(cx).is_dirty() {
                        self.file_changed_in_editor(tab.path.clone());
                    }
                    self.follow_buffer(tab.path.clone(), &buffer, cx)
                });
                current.buffers.insert(key, subscriptions);
            }
        }
        self.disk_sync.editor_files = current;
    }

    fn follow_buffer(
        &self,
        path: PathBuf,
        buffer: &Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> [Subscription; 2] {
        let released_path = path.clone();
        [
            cx.subscribe(buffer, move |this, _, event, _| match event {
                BufferEvent::Edited { .. }
                | BufferEvent::DirtyChanged
                | BufferEvent::Saved
                | BufferEvent::Reloaded => this.file_changed_in_editor(path.clone()),
                BufferEvent::Operation { .. }
                | BufferEvent::FileHandleChanged
                | BufferEvent::ReloadNeeded
                | BufferEvent::LanguageChanged(_)
                | BufferEvent::Reparsed
                | BufferEvent::SettingsChanged
                | BufferEvent::DiagnosticsUpdated
                | BufferEvent::CapabilityChanged => {}
            }),
            // Its unsaved text is gone with it.
            cx.observe_release(buffer, move |this, _, _| {
                this.file_changed_in_editor(released_path)
            }),
        ]
    }

    fn file_changed_in_editor(&self, path: PathBuf) {
        self.disk_sync.changes.add(|changes| {
            changes.files.insert(path);
        });
    }
}
