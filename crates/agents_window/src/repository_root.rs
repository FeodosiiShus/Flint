use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::{Fs, linked_worktree_for_path};
use git_ui_core::worktree_dialog::WorktreeFormRepository;
use gpui::{AppContext as _, Context, SharedString};
use util::ResultExt as _;

#[cfg(test)]
use crate::AgentSession;
use crate::{
    AgentsWindow, checkout_watch::FolderCheckouts, sidebar::SessionSummary,
    thread_store::ThreadMetadata, worktree,
};

pub(crate) fn repository_of(checkouts: &FolderCheckouts, folder: &Path) -> PathBuf {
    if let Some(root) = cached_root(checkouts, folder) {
        return root;
    }
    if !checkouts.is_repository {
        return folder.to_path_buf();
    }
    let is_worktree_root = checkouts
        .worktrees
        .iter()
        .any(|worktree| worktree.path.as_path() == folder);
    let is_work_directory = checkouts.work_directory.as_deref() == Some(folder)
        || checkouts.real_work_directory.as_deref() == Some(folder);
    if !is_worktree_root && !is_work_directory {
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

pub(crate) async fn checkout_root(fs: &dyn Fs, work_directory: &Path) -> PathBuf {
    match linked_worktree_for_path(fs, work_directory).await {
        Some(linked) if fs.is_dir(&linked.main_repository_root.join(".git")).await => {
            linked.main_repository_root
        }
        _ => work_directory.to_path_buf(),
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
                let project = thread.project.as_ref();
                if cached_root(&self.checkouts, project).is_some()
                    || self.checkouts.repository_roots_pending.contains(project)
                {
                    continue;
                }
                let path = thread.project.to_path_buf();
                if !pending.contains(&path) {
                    pending.push(path);
                }
            }
            pending
        };
        if pending.is_empty() {
            return;
        }
        for project in &pending {
            self.checkouts
                .repository_roots_pending
                .insert(project.clone());
        }
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        cx.spawn(async move |this, cx| {
            let paths = pending.clone();
            let roots = cx
                .background_spawn(async move {
                    resolve_roots(fs.as_ref(), git_binary.as_deref(), paths).await
                })
                .await;
            this.update(cx, |this, cx| {
                this.apply_stored_repository_roots(roots, &pending, cx);
            })
            .ok();
        })
        .detach();
    }

    fn apply_stored_repository_roots(
        &mut self,
        roots: HashMap<PathBuf, PathBuf>,
        pending: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        for path in pending {
            if roots.contains_key(path) {
                self.checkouts.repository_roots_pending.remove(path);
            }
        }
        if roots.is_empty() {
            return;
        }
        self.checkouts.repository_roots.extend(roots);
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
        if paths.iter().any(|path| path.as_path() == root.as_path()) {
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
    if let Some(root) = checkouts.repository_roots.get(folder) {
        return Some(root.clone());
    }
    if checkouts
        .repository_roots
        .values()
        .any(|root| root.as_path() == folder)
    {
        return Some(folder.to_path_buf());
    }
    None
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}

#[cfg(test)]
pub(crate) fn session_subtitle(session: &AgentSession) -> String {
    let (folder, branch) = session.shown_checkout();
    folder_and_branch(folder, branch.as_ref())
}

pub(crate) fn folder_and_branch(project: &Path, branch: Option<&SharedString>) -> String {
    let mut parts = vec![folder_name(project).to_string()];
    if let Some(branch) = branch {
        parts.push(branch.to_string());
    }
    parts.join(" · ")
}

pub(crate) fn folder_name(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
        .into()
}
