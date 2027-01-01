use super::*;
use crate::git_panel::CommitButton;

/// Launching a commit: preparing its message and options, saving edited
/// files, running it, and reporting the result.
pub(crate) struct CommitLauncher;

impl CommitLauncher {
    pub(crate) fn commit(
        &self,
        panel: &mut GitPanel,
        commit_editor_focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> bool {
        if commit_editor_focus_handle.contains_focused(window, cx) {
            if panel
                .commit_message
                .is_loading(panel.active_repository.is_some())
                || !CommitTextSuggester.has_commit_message(panel, cx)
            {
                return false;
            }
            let options = panel.commit_toggles.commit_options();
            self.commit_changes(panel, options, window, cx);
            true
        } else {
            cx.propagate();
            false
        }
    }

    /// Commits staged changes with the current commit message and, once the commit succeeds,
    /// pushes the branch, like IntelliJ's "Commit and Push…".
    pub(crate) fn commit_and_push(
        &self,
        panel: &mut GitPanel,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(repository) = panel.active_repository.clone() else {
            return;
        };
        let options = panel.commit_toggles.commit_options();
        let Some(completion) =
            self.commit_changes_with_completion(panel, options, false, window, cx)
        else {
            return;
        };
        panel.pending.start_commit_and_push();
        cx.spawn_in(window, async move |this, cx| {
            let _clear_commit_and_push = cx.on_drop(&this, |this, cx| {
                this.pending.clear_commit_and_push();
                cx.notify();
            });
            if let Ok(Ok(())) = completion.await {
                let pushed = this.update_in(cx, |this, window, cx| {
                    if repository.read(cx).branch.is_some() {
                        RemoteOperations.push_repository(
                            this,
                            remote_operations::PushRepositoryRequest {
                                repo: repository.clone(),
                                force_push: false,
                                select_remote: false,
                            },
                            window,
                            cx,
                        )
                    } else {
                        BranchContext::new(this.workspace.clone(), repository.clone()).notify(
                            BranchNotice::warning("There is no checked-out branch to push.")
                                .title("Cannot Push"),
                            cx,
                        );
                        None
                    }
                })?;
                // The commit-and-push marker must outlive the push itself:
                // `push_repository` runs detached, so awaiting its task here
                // keeps the marker (and any window waiting on it) in place
                // until the push — including a rejected-push prompt answered
                // from it — has finished.
                if let Some(pushed) = pushed {
                    let result = pushed.await;
                    result?;
                }
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    /// Enters the amend state on first invocation, loading the last commit
    /// message for editing. On second invocation, performs the amend commit
    /// by delegating to [`Self::commit`]. Returns `true` if a commit was
    /// executed.
    pub(crate) fn amend(
        &self,
        panel: &mut GitPanel,
        commit_editor_focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> bool {
        if commit_editor_focus_handle.contains_focused(window, cx) {
            // The last commit's message would land in the stand-in and be merged with the draft.
            if CommitTextSuggester.head_commit(panel, cx).is_some()
                && !panel
                    .commit_message
                    .is_loading(panel.active_repository.is_some())
            {
                if !panel.commit_toggles.amend_pending() {
                    AmendAndToggles::toggle_amend_pending(panel, cx);
                } else {
                    return self.commit(panel, commit_editor_focus_handle, window, cx);
                }
            }
            false
        } else {
            cx.propagate();
            false
        }
    }

    pub(crate) fn commit_changes(
        &self,
        panel: &mut GitPanel,
        options: CommitOptions,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        drop(self.commit_changes_with_completion(panel, options, false, window, cx));
    }

    pub(crate) fn commit_changes_with_completion(
        &self,
        panel: &mut GitPanel,
        options: CommitOptions,
        staged_only: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Option<futures::channel::oneshot::Receiver<anyhow::Result<()>>> {
        if panel.pending.commit_running()
            || panel
                .commit_message
                .is_loading(panel.active_repository.is_some())
        {
            return None;
        }
        let Some(active_repository) = panel.active_repository.clone() else {
            return None;
        };
        let Some(prepared) = self.prepare_commit(panel, options, staged_only, window, cx) else {
            return None;
        };
        let (message, options, include_tracked_changes) = (
            prepared.message,
            prepared.options,
            prepared.include_tracked_changes,
        );

        let Some((save_task, saved_tracked_paths)) = self.save_edited_files(
            panel,
            SaveRequest {
                repository: &active_repository,
                include_tracked_changes,
                amend: options.amend,
            },
            window,
            cx,
        ) else {
            return None;
        };
        let notice_repository = active_repository.clone();
        let askpass = prepared.askpass;
        let commit = CommitLaunch {
            repository: active_repository,
            message,
            options,
            saved_tracked_paths,
            askpass,
            save_task,
            notice_repository,
            staged_only,
        };
        let (task, receiver) = self.start_commit(panel, commit, window, cx);

        panel.pending.set_commit_task(task);
        Some(receiver)
    }

    fn save_edited_files(
        &self,
        panel: &mut GitPanel,
        request: SaveRequest<'_>,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Option<(Task<anyhow::Result<()>>, Vec<RepoPath>)> {
        // Like IntelliJ's `saveAllDocuments` before a commit: the commit must contain what the
        // editors show, or the committed files would still look changed afterwards.
        let edited_files = self.edited_files_in_repository(panel, request.repository, cx);
        let save_task = panel.project.update(cx, |project, cx| {
            project.save_buffers(
                edited_files
                    .iter()
                    .map(|(buffer, _)| buffer.clone())
                    .collect(),
                cx,
            )
        });
        let mut saved_tracked_paths = Vec::new();
        if request.include_tracked_changes
            && !self.collect_saved_tracked_paths(panel, &edited_files, &mut saved_tracked_paths)
            && !request.amend
            && !CommitButton.has_merge_to_conclude(panel, cx)
        {
            commit_error_prompt("No changes to commit", None, window, cx);
            return None;
        }
        Some((save_task, saved_tracked_paths))
    }

    fn start_commit(
        &self,
        panel: &mut GitPanel,
        launch: CommitLaunch,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> (
        Task<()>,
        futures::channel::oneshot::Receiver<anyhow::Result<()>>,
    ) {
        let (completion, receiver) = futures::channel::oneshot::channel();
        let message_buffer = panel.commit_message.buffer().clone();
        let notice_repository = launch.notice_repository.clone();
        let amend = launch.options.amend;
        let staged_only = launch.staged_only;
        let task = cx.spawn(async move |_, cx| {
            launch.save_task.await?;
            let commit_task = launch.repository.update(cx, |repo, cx| {
                repo.commit_with_saved_paths(
                    launch.message.into(),
                    None,
                    launch.options,
                    launch.saved_tracked_paths,
                    launch.askpass,
                    cx,
                )
            });
            commit_task.await?
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                CommitLauncher.apply_commit_result(
                    this,
                    &CommitCompletion {
                        result: &result,
                        message_buffer: &message_buffer,
                        notice_repository: &notice_repository,
                        amend,
                        staged_only,
                    },
                    window,
                    cx,
                );
            })
            .log_err();
            if completion.send(result).is_err() {
                log::debug!("commit completion receiver was dropped");
            }
        });
        (task, receiver)
    }

    fn prepare_commit(
        &self,
        panel: &mut GitPanel,
        options: CommitOptions,
        staged_only: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Option<PreparedCommit> {
        if panel.changes.has_unstaged_conflicts() {
            commit_error_prompt(
                "There are still conflicts",
                Some("You must stage these before committing"),
                window,
                cx,
            );
            return None;
        }
        let askpass = RemoteOperations.askpass_delegate(panel, "git commit", window, cx);
        let message = CommitTextSuggester.custom_or_suggested_commit_message(panel, window, cx)?;
        let include_tracked_changes = !staged_only && !panel.changes.has_staged_changes();
        let options = CommitOptions {
            include_tracked_changes,
            strip_comments: !options.amend
                && CommitTextSuggester.message_keeps_git_comment_lines(panel, cx),
            ..options
        };
        Some(PreparedCommit {
            message,
            options,
            include_tracked_changes,
            askpass,
        })
    }

    fn apply_commit_result(
        &self,
        panel: &mut GitPanel,
        completion: &CommitCompletion<'_>,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        panel.pending.clear_commit_task();
        // Observers of the panel (the standalone commit window) re-check
        // settledness when notified; without this a failed commit that
        // reports nothing would leave them waiting forever.
        cx.notify();
        match completion.result {
            Ok(()) if panel.commit_message.buffer().clone() == *completion.message_buffer => {
                self.finish_successful_commit(panel, completion.amend, window, cx);
            }
            Ok(()) if !completion.amend => {
                completion
                    .message_buffer
                    .update(cx, |buffer, cx| buffer.set_text("", cx));
                CommitTextSuggester.refresh_commit_message_language(panel, cx);
                panel_lifecycle::serialize(panel, cx);
            }
            Ok(()) => {}
            // The batch caller reports failures with its accumulated commit results.
            Err(_) if completion.staged_only => {}
            Err(error) => {
                self.report_commit_failure(panel, error, completion.notice_repository, cx)
            }
        }
    }

    fn report_commit_failure(
        &self,
        panel: &GitPanel,

        error: &anyhow::Error,
        notice_repository: &Entity<Repository>,
        cx: &mut App,
    ) {
        if let Some(notice) = commit_failed_notice(error, panel.workspace.clone()) {
            BranchContext::new(panel.workspace.clone(), notice_repository.clone())
                .notify(notice, cx);
        }
    }

    fn finish_successful_commit(
        &self,
        panel: &mut GitPanel,
        amend: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if panel.commit_toggles.set_skip_hooks_enabled(false) {
            cx.notify();
        }
        if amend {
            AmendAndToggles::set_amend_pending(panel, false, cx);
        } else {
            panel
                .commit_message
                .editor()
                .update(cx, |editor, cx| editor.clear(window, cx));
            panel.commit_toggles.clear_original_message();
            CommitTextSuggester.refresh_commit_message_language(panel, cx);
            panel_lifecycle::serialize(panel, cx);
        }
    }

    /// Paths of saved edited files that become tracked changes, and whether there is
    /// anything to commit once they are in: a file with no changes on disk becomes a
    /// tracked change, a new file stays out of the commit as it would without the save.
    fn collect_saved_tracked_paths(
        &self,
        panel: &GitPanel,

        edited_files: &[(Entity<Buffer>, RepoPath)],
        saved_tracked_paths: &mut Vec<RepoPath>,
    ) -> bool {
        for (_, repo_path) in edited_files {
            let is_new_file = panel.changes.entries().iter().any(|status_entry| {
                &status_entry.repo_path == repo_path && status_entry.status.is_created()
            });
            if !is_new_file {
                saved_tracked_paths.push(repo_path.clone());
            }
        }
        !saved_tracked_paths.is_empty()
            || panel
                .changes
                .entries()
                .iter()
                .any(|status_entry| !status_entry.status.is_created())
    }

    pub(crate) fn edited_files_in_repository(
        &self,
        panel: &GitPanel,

        repository: &Entity<Repository>,
        cx: &App,
    ) -> Vec<(Entity<Buffer>, RepoPath)> {
        let project = panel.project.read(cx);
        let git_store = project.git_store().read(cx);
        project
            .opened_buffers(cx)
            .into_iter()
            .filter_map(|buffer| {
                let buffer_state = buffer.read(cx);
                let can_be_saved = buffer_state.has_unsaved_edits()
                    && !buffer_state.has_conflict()
                    && buffer_state
                        .file()
                        .is_some_and(|file| file.disk_state().exists());
                if !can_be_saved {
                    return None;
                }
                let project_path = buffer_state.project_path(cx)?;
                if project
                    .entry_for_path(&project_path, cx)
                    .is_some_and(|entry| entry.is_ignored)
                {
                    return None;
                }
                let (buffer_repository, repo_path) =
                    git_store.repository_and_path_for_project_path(&project_path, cx)?;
                (&buffer_repository == repository).then_some((buffer, repo_path))
            })
            .collect()
    }
}
