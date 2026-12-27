//! Watches a checkout's Git directory, so that a session follows what is done to it from outside.

use std::{ffi::OsStr, path::PathBuf, time::Duration};

use futures::StreamExt as _;
use gpui::{AppContext as _, AsyncApp, Context, SharedString, Task, WeakEntity};
use util::ResultExt as _;

use crate::{
    AgentsWindow, CHECKOUT_MAX_AGE, CheckoutMode,
    thread_store::ThreadId,
    worktree::{self, WorktreeEntry},
};

const WATCH_LATENCY: Duration = Duration::from_millis(100);

/// Git writes the index for a stash, its pop, a checkout of files, a reset or a commit, and
/// `HEAD` for a switch to another branch. Our own reads pass `--no-optional-locks`, so they
/// write neither.
fn is_checkout_change(name: &OsStr) -> bool {
    name == "HEAD" || name == "index"
}

#[derive(Default)]
pub(crate) struct FolderCheckouts {
    pub(crate) is_repository: bool,
    /// The work directory of the repository the folder is in.
    pub(crate) work_directory: Option<PathBuf>,
    /// The same without symlinks, as Git lists it.
    pub(crate) real_work_directory: Option<PathBuf>,
    pub(crate) worktrees: Vec<WorktreeEntry>,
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
}

impl AgentsWindow {
    /// Reads the checkout again when Git changes it, whoever runs Git: a subagent, the user in a
    /// terminal or an editor.
    pub(crate) fn watch_checkout(
        &self,
        id: ThreadId,
        directory: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn({
                    let fs = fs.clone();
                    async move {
                        worktree::repository_for_folder(
                            fs.as_ref(),
                            &directory,
                            git_binary.as_deref(),
                        )
                        .await
                    }
                })
                .await;
            let Some(found) = found.log_err().flatten() else {
                return;
            };
            // The system reports events under resolved paths only.
            let git_directory = found.repository.path();
            let git_directory = fs
                .canonicalize(&git_directory)
                .await
                .log_err()
                .unwrap_or(git_directory);
            let (mut events, _watcher) = fs.watch(&git_directory, WATCH_LATENCY).await;
            while let Some(events) = events.next().await {
                // The watch is recursive on macOS, where the directory of a main checkout also
                // holds those of other worktrees and of submodules.
                let is_changed = events.iter().any(|event| {
                    event.path.parent() == Some(git_directory.as_path())
                        && event.path.file_name().is_some_and(is_checkout_change)
                });
                if is_changed
                    && this
                        .update(cx, |this, cx| this.read_checkout(id, CHECKOUT_MAX_AGE, cx))
                        .is_err()
                {
                    break;
                }
            }
        })
    }

    /// Reads which worktrees the folder's repository has, for the start page, and reads them
    /// again when its `HEAD` changes.
    pub(crate) fn read_checkouts(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        self._refresh_checkouts = cx.spawn(async move |this, cx| {
            let repository = cx
                .background_spawn({
                    let (fs, folder) = (fs.clone(), folder.clone());
                    async move {
                        worktree::repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref())
                            .await
                            .log_err()
                            .flatten()
                    }
                })
                .await;
            // Watched before the first reading, so that no checkout falls between the two.
            let mut watch = None;
            if let Some(found) = &repository {
                let git_directory = found.repository.path();
                let git_directory = fs
                    .canonicalize(&git_directory)
                    .await
                    .log_err()
                    .unwrap_or(git_directory);
                let (events, watcher) = fs.watch(&git_directory, WATCH_LATENCY).await;
                watch = Some((git_directory, events, watcher));
            }
            loop {
                let checkouts = cx
                    .background_spawn({
                        let fs = fs.clone();
                        let repository = repository
                            .as_ref()
                            .map(|found| (found.repository.clone(), found.work_directory.clone()));
                        async move {
                            let Some((repository, work_directory)) = repository else {
                                return FolderCheckouts::default();
                            };
                            FolderCheckouts {
                                is_repository: true,
                                worktrees: worktree::list_present_worktrees(
                                    fs.as_ref(),
                                    repository.as_ref(),
                                )
                                .await
                                .log_err()
                                .unwrap_or_default(),
                                real_work_directory: fs
                                    .canonicalize(&work_directory)
                                    .await
                                    .log_err(),
                                work_directory: Some(work_directory),
                            }
                        }
                    })
                    .await;
                Self::show_checkouts(&this, &folder, checkouts, cx);
                let Some((git_directory, events, _watcher)) = &mut watch else {
                    break;
                };
                loop {
                    let Some(events) = events.next().await else {
                        return;
                    };
                    if events.iter().any(|event| {
                        event.path.parent() == Some(git_directory.as_path())
                            && event.path.file_name() == Some(OsStr::new("HEAD"))
                    }) {
                        break;
                    }
                }
            }
        });
        cx.notify();
    }

    fn show_checkouts(
        this: &WeakEntity<Self>,
        folder: &PathBuf,
        checkouts: FolderCheckouts,
        cx: &mut AsyncApp,
    ) {
        let window_handle = this
            .update(cx, |this, cx| {
                if this.selected_folder.as_ref() != Some(folder) {
                    return None;
                }
                let worktrees_changed = this.checkouts_folder.as_ref() == Some(folder)
                    && this.checkouts.worktrees != checkouts.worktrees;
                if !checkouts.is_repository {
                    this.checkout_mode = CheckoutMode::Local;
                }
                if this.selected_worktree.as_ref().is_some_and(|selected| {
                    !checkouts
                        .worktrees
                        .iter()
                        .any(|worktree| &worktree.path == selected)
                }) {
                    this.selected_worktree = None;
                }
                this.checkouts = checkouts;
                this.checkouts_folder = Some(folder.clone());
                cx.notify();
                Some((this.window_handle, worktrees_changed))
            })
            .ok()
            .flatten();
        let Some((window_handle, worktrees_changed)) = window_handle else {
            return;
        };
        cx.update_window(window_handle, |_, window, cx| {
            this.update(cx, |this, cx| {
                this.sync_worktree_form(window, cx);
                // The form says which worktree holds a branch or a folder.
                if worktrees_changed && let Some(form) = this.worktree_form.clone() {
                    form.update(cx, |form, cx| {
                        if let Some(repository) = form.repository().cloned() {
                            form.select_repository(repository, window, cx);
                        }
                    });
                }
            })
        })
        .log_err();
    }
}
