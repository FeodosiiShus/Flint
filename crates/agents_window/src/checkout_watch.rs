//! Watches a checkout's Git directory, so that a session follows what is done to it from outside.

pub(crate) mod git_dir_watch;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use git::repository::Branch;
use gpui::{AppContext as _, AsyncApp, Context, SharedString, WeakEntity};
use util::ResultExt as _;

use self::git_dir_watch::GitDirWatch;
use crate::{
    AgentsWindow, CheckoutMode,
    worktree::{self, WorktreeEntry},
};

#[derive(Default)]
pub(crate) struct FolderCheckouts {
    pub(crate) is_repository: bool,
    /// The work directory of the repository the folder is in.
    pub(crate) work_directory: Option<PathBuf>,
    /// The same without symlinks, as Git lists it.
    pub(crate) real_work_directory: Option<PathBuf>,
    pub(crate) worktrees: Vec<WorktreeEntry>,
    pub(crate) missing_worktrees: Vec<WorktreeEntry>,
    pub(crate) branches: Vec<Branch>,
    pub(crate) branches_error: Option<SharedString>,
    pub(crate) repository_roots: HashMap<PathBuf, PathBuf>,
    pub(crate) repository_roots_pending: HashSet<PathBuf>,
}

impl FolderCheckouts {
    pub(crate) fn current_branch(&self) -> Option<SharedString> {
        self.worktrees
            .iter()
            .find(|worktree| self.is_current(worktree))
            .and_then(|worktree| worktree.branch.clone())
            .map(Into::into)
    }

    /// Whether the folder is in this worktree.
    pub(crate) fn is_current(&self, worktree: &WorktreeEntry) -> bool {
        [&self.work_directory, &self.real_work_directory]
            .into_iter()
            .flatten()
            .any(|work_directory| *work_directory == worktree.path)
    }

    pub(crate) fn is_linked_worktree_root(&self, folder: &Path) -> bool {
        self.worktrees
            .iter()
            .any(|worktree| !worktree.is_main && worktree.path.as_path() == folder)
    }
}

impl AgentsWindow {
    /// Reads which worktrees the folder's repository has, for the start page, and reads them
    /// again when its worktrees or branches change.
    pub(crate) fn read_checkouts(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let fs = self.app_state.fs.clone();
        let folders = self.folders.clone();
        let known_roots = self.checkouts.repository_roots.clone();
        let git_binary = self.services.git_binary.clone();
        self._refresh_checkouts = cx.spawn(async move |this, cx| {
            let repository = cx
                .background_spawn({
                    let (fs, folder) = (fs.clone(), folder.clone());
                    let git_binary = git_binary.clone();
                    async move {
                        worktree::repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref())
                            .await
                            .log_err()
                            .flatten()
                    }
                })
                .await;
            let selected_root = match &repository {
                Some(found) => Some(
                    crate::repository_root::checkout_root(fs.as_ref(), &found.work_directory).await,
                ),
                None => None,
            };
            let repository_roots = {
                let fs = fs.clone();
                let selected_folder = folder.clone();
                cx.background_spawn(async move {
                    let mut roots = known_roots;
                    if let Some(root) = selected_root {
                        roots.insert(selected_folder, root);
                    }
                    let pending: Vec<PathBuf> = folders
                        .iter()
                        .filter(|folder| !roots.contains_key(*folder))
                        .cloned()
                        .collect();
                    roots.extend(
                        crate::repository_root::resolve_roots(
                            fs.as_ref(),
                            git_binary.as_deref(),
                            pending,
                        )
                        .await,
                    );
                    roots
                })
                .await
            };
            // Watched before the first reading, so that no checkout falls between the two.
            let mut watch = match &repository {
                Some(found) => Some(GitDirWatch::open(fs.clone(), found.repository.as_ref()).await),
                None => None,
            };
            let mut refs_changed = false;
            loop {
                let checkouts = cx
                    .background_spawn({
                        let fs = fs.clone();
                        let repository_roots = repository_roots.clone();
                        let repository = repository
                            .as_ref()
                            .map(|found| (found.repository.clone(), found.work_directory.clone()));
                        async move {
                            let Some((repository, work_directory)) = repository else {
                                return FolderCheckouts {
                                    repository_roots,
                                    ..Default::default()
                                };
                            };
                            let loaded =
                                worktree::load_checkouts(fs.as_ref(), repository.as_ref()).await;
                            FolderCheckouts {
                                is_repository: true,
                                branches: loaded.branches,
                                branches_error: loaded.branches_error,
                                worktrees: loaded.worktrees,
                                missing_worktrees: loaded.missing_worktrees,
                                real_work_directory: fs
                                    .canonicalize(&work_directory)
                                    .await
                                    .log_err(),
                                work_directory: Some(work_directory),
                                repository_roots,
                                repository_roots_pending: Default::default(),
                            }
                        }
                    })
                    .await;
                Self::show_checkouts(&this, &folder, checkouts, refs_changed, cx);
                let Some(watch) = &mut watch else {
                    break;
                };
                loop {
                    match watch.next().await {
                        Some(changes) if changes.refs => break,
                        Some(_) => {}
                        None => return,
                    }
                }
                refs_changed = true;
            }
        });
        cx.notify();
    }

    fn show_checkouts(
        this: &WeakEntity<Self>,
        folder: &PathBuf,
        mut checkouts: FolderCheckouts,
        refs_changed: bool,
        cx: &mut AsyncApp,
    ) {
        let window_handle = this
            .update(cx, |this, cx| {
                if this.selected_folder.as_ref() != Some(folder) {
                    return None;
                }
                let form_is_stale = refs_changed
                    || this.checkouts_folder.as_ref() == Some(folder)
                        && this.checkouts.worktrees != checkouts.worktrees;
                if !checkouts.is_repository {
                    this.checkout_mode = CheckoutMode::Local;
                    this.selected_branch_worktree = None;
                }
                if this.selected_worktree.as_ref().is_some_and(|selected| {
                    !checkouts
                        .worktrees
                        .iter()
                        .any(|worktree| &worktree.path == selected)
                }) {
                    this.selected_worktree = None;
                }
                if this.checkout_mode == CheckoutMode::BranchWorktree {
                    let created_path = this
                        .selected_branch_worktree
                        .as_ref()
                        .and_then(|request| {
                            checkouts.worktrees.iter().find(|worktree| {
                                worktree.branch.as_deref() == Some(request.branch_name())
                            })
                        })
                        .map(|worktree| worktree.path.clone());
                    if let Some(path) = created_path {
                        this.selected_branch_worktree = None;
                        this.checkout_mode = CheckoutMode::ExistingWorktree;
                        this.selected_worktree = Some(path);
                    }
                }
                let mut roots = std::mem::take(&mut this.checkouts.repository_roots);
                roots.extend(std::mem::take(&mut checkouts.repository_roots));
                checkouts.repository_roots = roots;
                let mut pending = std::mem::take(&mut this.checkouts.repository_roots_pending);
                pending.extend(std::mem::take(&mut checkouts.repository_roots_pending));
                checkouts.repository_roots_pending = pending;
                this.checkouts = checkouts;
                this.checkouts_folder = Some(folder.clone());
                #[cfg(test)]
                {
                    this.checkout_shows += 1;
                }
                this.sync_sidebar(cx);
                cx.notify();
                Some((this.window_handle, form_is_stale))
            })
            .ok()
            .flatten();
        let Some((window_handle, form_is_stale)) = window_handle else {
            return;
        };
        cx.update_window(window_handle, |_, window, cx| {
            this.update(cx, |this, cx| {
                this.sync_worktree_form(window, cx);
                this.refresh_open_checkout_menu(window, cx);
                // The form lists the branches and says which worktree holds a branch or a folder.
                if form_is_stale && let Some(form) = &this.worktree_form {
                    form.update(cx, |form, cx| form.refresh_refs(window, cx));
                }
            })
        })
        .log_err();
    }
}
