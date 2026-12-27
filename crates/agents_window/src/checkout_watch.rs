//! Watches a checkout's Git directory, so that a session follows what is done to it from outside.

use std::{ffi::OsStr, path::PathBuf, time::Duration};

use futures::StreamExt as _;
use gpui::{AppContext as _, Context, Task};
use util::ResultExt as _;

use crate::{AgentsWindow, CHECKOUT_MAX_AGE, thread_store::ThreadId, worktree};

const WATCH_LATENCY: Duration = Duration::from_millis(100);

/// Git writes the index for a stash, its pop, a checkout of files, a reset or a commit, and
/// `HEAD` for a switch to another branch. Our own reads pass `--no-optional-locks`, so they
/// write neither.
fn is_checkout_change(name: &OsStr) -> bool {
    name == "HEAD" || name == "index"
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
}
