//! What the editor windows have of the open files, which may not be saved yet.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{App, Context, Entity, EntityId, Subscription, WeakEntity};
use language::{Buffer, BufferEvent, Rope};
use project::{Project, buffer_store::BufferStoreEvent};
use workspace::{AppState, Workspace};

use super::Inspector;
use super::disk_sync::DiskSync;
use super::disk_watch::ChangeCollector;
use super::file_tab::FileTab;

/// Tells when the files of the panel change in an editor.
#[derive(Default)]
pub(super) struct EditorFiles {
    workspaces: HashMap<EntityId, Subscription>,
    projects: HashMap<EntityId, Subscription>,
    buffers: HashMap<(PathBuf, EntityId), [Subscription; 2]>,
}

pub(super) fn editor_workspaces(cx: &App) -> Vec<Entity<Workspace>> {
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

pub(super) fn buffer_of(
    project: &Entity<Project>,
    path: &Path,
    cx: &App,
) -> Option<Entity<Buffer>> {
    let project = project.read(cx);
    let project_path = project.project_path_for_absolute_path(path, cx)?;
    project.get_open_buffer(&project_path, cx)
}

pub(super) fn has_unsaved_changes(path: &Path, cx: &App) -> bool {
    editor_workspaces(cx).iter().any(|workspace| {
        let project = workspace.read(cx).project().clone();
        let project = project.read(cx);
        project
            .dirty_buffers(cx)
            .filter_map(|project_path| {
                let worktree = project.worktree_for_id(project_path.worktree_id, cx)?;
                Some(worktree.read(cx).absolutize(&project_path.path))
            })
            .any(|dirty_path| dirty_path == path || dirty_path.starts_with(path))
    })
}

/// The text of a file with changes that an editor has not saved. Every other file is on disk as
/// the editor has it.
pub(super) fn unsaved_text(path: &Path, cx: &App) -> Option<Rope> {
    editor_workspaces(cx)
        .iter()
        .filter_map(|workspace| buffer_of(workspace.read(cx).project(), path, cx))
        .map(|buffer| buffer.read(cx))
        .find(|buffer| buffer.is_dirty() && buffer.len() as u64 <= super::MAX_FILE_BYTES)
        .map(|buffer| buffer.as_rope().clone())
}

impl EditorFiles {
    /// An editor window can open while the panel is on screen, and its files count as well.
    pub(super) fn follow_new_editors(
        changes: ChangeCollector,
        cx: &mut Context<Inspector>,
    ) -> Subscription {
        // It is among the editors only once it is made, which is when the change is taken.
        cx.observe_new(move |_: &mut Workspace, _, _| {
            changes.add(|changes| changes.editor_files = true)
        })
    }

    pub(super) fn sync(
        &mut self,
        changes: &ChangeCollector,
        tabs: &[FileTab],
        cx: &mut Context<Inspector>,
    ) {
        let mut previous = std::mem::take(self);
        let mut current = EditorFiles::default();
        let tab_paths: Vec<PathBuf> = tabs.iter().map(|tab| tab.path().to_path_buf()).collect();
        for workspace_entity in editor_workspaces(cx) {
            let project = workspace_entity.read(cx).project().clone();
            let id = workspace_entity.entity_id();
            let workspace_paths = tab_paths.clone();
            let workspace_changes = changes.clone();
            let closing = previous.workspaces.remove(&id).unwrap_or_else(|| {
                cx.observe_release(&workspace_entity, move |this, _, _| {
                    for path in &workspace_paths {
                        DiskSync::file_changed_path(&this.disk_sync.changes, path.clone());
                    }
                    let _ = &workspace_changes;
                })
            });
            current.workspaces.insert(id, closing);
            let store = project.read(cx).buffer_store().clone();
            let store_changes = changes.clone();
            let subscription = previous
                .projects
                .remove(&store.entity_id())
                .unwrap_or_else(|| {
                    cx.subscribe(&store, move |_, _, event, _| match event {
                        BufferStoreEvent::BufferAdded(_)
                        | BufferStoreEvent::BufferChangedFilePath { .. } => {
                            store_changes.add(|changes| changes.editor_files = true)
                        }
                        BufferStoreEvent::SharedBufferClosed(..)
                        | BufferStoreEvent::BufferDropped(_) => {}
                    })
                });
            current.projects.insert(store.entity_id(), subscription);
            for path in &tab_paths {
                let Some(buffer) = buffer_of(&project, path, cx) else {
                    continue;
                };
                let key = (path.clone(), buffer.entity_id());
                let subscriptions = previous.buffers.remove(&key).unwrap_or_else(|| {
                    if buffer.read(cx).is_dirty() {
                        DiskSync::file_changed_path(changes, path.clone());
                    }
                    Self::follow_buffer(changes, path.clone(), &buffer, cx)
                });
                current.buffers.insert(key, subscriptions);
            }
        }
        *self = current;
    }

    fn follow_buffer(
        changes: &ChangeCollector,
        path: PathBuf,
        buffer: &Entity<Buffer>,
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
                | BufferEvent::Reloaded => edited_changes.add(|changes| {
                    changes.files.insert(path.clone());
                }),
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
            cx.observe_release(buffer, move |_, _, _| {
                released_changes.add(|changes| {
                    changes.files.insert(released_path.clone());
                })
            }),
        ]
    }
}

impl DiskSync {
    pub(super) fn file_changed_path(changes: &ChangeCollector, path: PathBuf) {
        changes.add(|changes| {
            changes.files.insert(path);
        });
    }
}
