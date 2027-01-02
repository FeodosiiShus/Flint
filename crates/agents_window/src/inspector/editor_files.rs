//! What the editor windows have of the open files, which may not be saved yet.

use disk_watch::ChangeCollector;
use gpui::{EntityId, WeakEntity};
use language::{BufferEvent, Rope};
use project::{Project, buffer_store::BufferStoreEvent};
use workspace::{AppState, Workspace};

use super::*;

/// Tells when the files of the panel change in an editor.
#[derive(Default)]
pub(super) struct EditorFiles {
    workspaces: HashMap<EntityId, Subscription>,
    projects: HashMap<EntityId, Subscription>,
    buffers: HashMap<(PathBuf, EntityId), [Subscription; 2]>,
}

fn editor_workspaces(cx: &App) -> Vec<Entity<Workspace>> {
    let Some(app_state) = AppState::try_global(cx) else {
        return Vec::new();
    };
    app_state
        .workspace_store
        .read(cx)
        .workspaces()
        .filter_map(WeakEntity::upgrade)
        .collect()
}

fn buffer_of(project: &Entity<Project>, path: &Path, cx: &App) -> Option<Entity<Buffer>> {
    let project = project.read(cx);
    let project_path = project.project_path_for_absolute_path(path, cx)?;
    project.get_open_buffer(&project_path, cx)
}

pub(super) fn has_unsaved_changes(path: &Path, cx: &App) -> bool {
    editor_workspaces(cx).iter().any(|workspace| {
        let project = workspace.read(cx).project().clone();
        let project = project.read(cx);
        let dirty = project
            .dirty_buffers(cx)
            .filter_map(|project_path| {
                let worktree = project.worktree_for_id(project_path.worktree_id, cx)?;
                Some(worktree.read(cx).absolutize(&project_path.path))
            })
            .any(|dirty_path| dirty_path == path || dirty_path.starts_with(path));
        dirty
    })
}

/// The text of a file with changes that an editor has not saved. Every other file is on disk as
/// the editor has it.
pub(super) fn unsaved_text(path: &Path, cx: &App) -> Option<Rope> {
    editor_workspaces(cx)
        .iter()
        .filter_map(|workspace| buffer_of(workspace.read(cx).project(), path, cx))
        .map(|buffer| buffer.read(cx))
        .find(|buffer| buffer.is_dirty() && buffer.len() as u64 <= MAX_FILE_BYTES)
        .map(|buffer| buffer.as_rope().clone())
}

impl EditorFiles {
    /// An editor window can open while the panel is on screen, and its files count as well.
    pub(super) fn follow_new_editors(
        &self,
        changes: &ChangeCollector,
        cx: &mut Context<Inspector>,
    ) -> Subscription {
        let changes = changes.clone();
        // It is among the editors only once it is made, which is when the change is taken.
        cx.observe_new(move |_: &mut Workspace, _, _| {
            changes.add(|changes| changes.editor_files = true)
        })
    }

    pub(super) fn sync_editor_files(
        &mut self,
        tabs: &[FileTab],
        changes: &ChangeCollector,
        watching: bool,
        cx: &mut Context<Inspector>,
    ) {
        if !watching {
            return;
        }
        let mut previous = std::mem::take(self);
        let mut current = Self::default();
        for workspace in editor_workspaces(cx) {
            let project = workspace.read(cx).project().clone();
            let id = workspace.entity_id();
            let closing = previous.workspaces.remove(&id).unwrap_or_else(|| {
                let changes = changes.clone();
                // Something else can keep its buffers for longer.
                cx.observe_release(&workspace, move |this, _, _| {
                    for tab in &this.tabs {
                        this.disk_sync
                            .editor_files
                            .file_changed_in_editor(tab.path.clone(), &changes);
                    }
                })
            });
            current.workspaces.insert(id, closing);
            let store = project.read(cx).buffer_store().clone();
            let subscription = previous
                .projects
                .remove(&store.entity_id())
                .unwrap_or_else(|| {
                    let changes = changes.clone();
                    cx.subscribe(&store, move |_this, _, event, _| match event {
                        BufferStoreEvent::BufferAdded(_)
                        | BufferStoreEvent::BufferChangedFilePath { .. } => {
                            changes.add(|changes| changes.editor_files = true)
                        }
                        BufferStoreEvent::SharedBufferClosed(..)
                        | BufferStoreEvent::BufferDropped(_) => {}
                    })
                });
            current.projects.insert(store.entity_id(), subscription);
            for tab in tabs {
                let Some(buffer) = buffer_of(&project, &tab.path, cx) else {
                    continue;
                };
                let key = (tab.path.clone(), buffer.entity_id());
                let subscriptions = previous.buffers.remove(&key).unwrap_or_else(|| {
                    if buffer.read(cx).is_dirty() {
                        self.file_changed_in_editor(tab.path.clone(), changes);
                    }
                    self.follow_buffer(tab.path.clone(), &buffer, changes, cx)
                });
                current.buffers.insert(key, subscriptions);
            }
        }
        *self = current;
    }

    fn follow_buffer(
        &self,
        path: PathBuf,
        buffer: &Entity<Buffer>,
        changes: &ChangeCollector,
        cx: &mut Context<Inspector>,
    ) -> [Subscription; 2] {
        let released_path = path.clone();
        let edited_changes = changes.clone();
        let released_changes = changes.clone();
        [
            cx.subscribe(buffer, move |this, _, event, _| match event {
                BufferEvent::Edited { .. }
                | BufferEvent::DirtyChanged
                | BufferEvent::Saved
                | BufferEvent::Reloaded => this
                    .disk_sync
                    .editor_files
                    .file_changed_in_editor(path.clone(), &edited_changes),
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
                this.disk_sync
                    .editor_files
                    .file_changed_in_editor(released_path, &released_changes)
            }),
        ]
    }

    fn file_changed_in_editor(&self, path: PathBuf, changes: &ChangeCollector) {
        changes.add(|changes| {
            changes.files.insert(path);
        });
    }
}
