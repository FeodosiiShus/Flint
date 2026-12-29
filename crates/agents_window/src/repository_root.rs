use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::{Fs, linked_worktree_for_path};
use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeFormRepository};
use gpui::{AppContext as _, Context};
use util::ResultExt as _;

use crate::{
    AgentsWindow,
    checkout_watch::FolderCheckouts,
    folder_name,
    sidebar::SessionSummary,
    thread_store::{ThreadId, ThreadMetadata},
    worktree,
};

pub(crate) fn repository_of(checkouts: &FolderCheckouts, folder: &Path) -> PathBuf {
    if let Some(root) = cached_root(checkouts, folder) {
        return root;
    }
    if !checkouts.is_repository {
        return folder.to_path_buf();
    }
    let belongs = checkouts
        .worktrees
        .iter()
        .any(|worktree| folder.starts_with(&worktree.path))
        || checkouts
            .work_directory
            .as_ref()
            .is_some_and(|directory| folder.starts_with(directory))
        || checkouts
            .real_work_directory
            .as_ref()
            .is_some_and(|directory| folder.starts_with(directory));
    if !belongs {
        return folder.to_path_buf();
    }
    checkouts
        .worktrees
        .iter()
        .find(|worktree| worktree.is_main)
        .map(|worktree| worktree.path.clone())
        .or_else(|| checkouts.work_directory.clone())
        .unwrap_or_else(|| folder.to_path_buf())
}

pub(crate) fn project_root(checkouts: &FolderCheckouts, project: &Arc<Path>) -> Arc<Path> {
    match cached_root(checkouts, project) {
        Some(root) if root.as_path() != project.as_ref() => Arc::from(root),
        _ => project.clone(),
    }
}

pub(crate) fn stored_summary(
    checkouts: &FolderCheckouts,
    thread: &ThreadMetadata,
) -> SessionSummary {
    let mut summary = SessionSummary::stored(thread);
    summary.project = project_root(checkouts, &summary.project);
    summary
}

pub(crate) fn session_project(
    requested_worktree: Option<&NewWorktreeRequest>,
    checkouts: &FolderCheckouts,
    folder: &Path,
) -> PathBuf {
    match requested_worktree {
        Some(request) => request.repository.clone(),
        None => repository_of(checkouts, folder),
    }
}

pub(crate) async fn checkout_root(fs: &dyn Fs, work_directory: &Path) -> PathBuf {
    match linked_worktree_for_path(fs, work_directory).await {
        Some(linked) => linked.main_repository_root,
        None => work_directory.to_path_buf(),
    }
}

pub(crate) async fn resolve_roots(
    fs: &dyn Fs,
    git_binary: Option<&Path>,
    paths: Vec<PathBuf>,
) -> HashMap<PathBuf, PathBuf> {
    let mut roots = HashMap::with_capacity(paths.len());
    for path in paths {
        let Some(found) = worktree::repository_for_folder(fs, &path, git_binary)
            .await
            .log_err()
            .flatten()
        else {
            continue;
        };
        let root = checkout_root(fs, &found.work_directory).await;
        roots.insert(path, root);
    }
    roots
}

impl AgentsWindow {
    pub(crate) fn resolve_stored_projects(&mut self, cx: &mut Context<Self>) {
        let pending = {
            let store = self.store.read(cx);
            let mut pending = Vec::new();
            for thread in store.entries() {
                if cached_root(&self.checkouts, &thread.project).is_some() {
                    continue;
                }
                let project = thread.project.to_path_buf();
                if !pending.contains(&project) {
                    pending.push(project);
                }
            }
            pending
        };
        if pending.is_empty() {
            self.apply_stored_repository_roots(HashMap::new(), cx);
            return;
        }
        for project in &pending {
            self.checkouts
                .repository_roots
                .insert(project.clone(), project.clone());
        }
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        cx.spawn(async move |this, cx| {
            let roots = cx
                .background_spawn(async move {
                    resolve_roots(fs.as_ref(), git_binary.as_deref(), pending).await
                })
                .await;
            this.update(cx, |this, cx| {
                this.apply_stored_repository_roots(roots, cx);
            })
            .ok();
        })
        .detach();
    }

    fn apply_stored_repository_roots(
        &mut self,
        roots: HashMap<PathBuf, PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if !roots.is_empty() {
            self.checkouts.repository_roots.extend(roots);
        }
        let mut updates: Vec<(ThreadId, Arc<Path>)> = Vec::new();
        {
            let store = self.store.read(cx);
            for thread in store.entries() {
                if let Some(root) = cached_root(&self.checkouts, &thread.project)
                    && root.as_path() != thread.project.as_ref()
                {
                    let root: Arc<Path> = root.into();
                    updates.push((thread.id, root));
                }
            }
        }
        if updates.is_empty() {
            return;
        }
        let projects: HashMap<ThreadId, Arc<Path>> = updates.into_iter().collect();
        for session in &mut self.sessions {
            if let Some(project) = projects.get(&session.id) {
                session.project = project.clone();
            }
        }
        self.store.update(cx, |store, cx| {
            for (id, project) in projects {
                store.set_project(id, project, cx);
            }
        });
        self.sync_sidebar(cx);
        cx.notify();
    }
}

pub(crate) fn worktree_form_repositories(
    checkouts: &FolderCheckouts,
    recent: Vec<PathBuf>,
    folders: &[PathBuf],
) -> Vec<WorktreeFormRepository> {
    let mut paths = Vec::new();
    if let Some(directory) = &checkouts.work_directory {
        push_unique(&mut paths, repository_of(checkouts, directory));
    }
    for path in recent {
        push_unique(&mut paths, repository_of(checkouts, &path));
    }
    for folder in folders {
        let root = repository_of(checkouts, folder);
        if paths
            .iter()
            .any(|path| folder.starts_with(path) || root.starts_with(path))
        {
            continue;
        }
        push_unique(&mut paths, root);
    }
    paths
        .into_iter()
        .map(|path| WorktreeFormRepository {
            name: folder_name(&path),
            work_directory: path,
        })
        .collect()
}

fn cached_root(checkouts: &FolderCheckouts, folder: &Path) -> Option<PathBuf> {
    if checkouts
        .repository_roots
        .values()
        .any(|root| root == folder)
    {
        return Some(folder.to_path_buf());
    }
    let mut best: Option<(usize, PathBuf)> = None;
    for (path, root) in &checkouts.repository_roots {
        if !folder.starts_with(path) {
            continue;
        }
        let depth = path.components().count();
        if best
            .as_ref()
            .is_none_or(|(best_depth, _)| depth > *best_depth)
        {
            best = Some((depth, root.clone()));
        }
    }
    best.map(|(_, root)| root)
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}
