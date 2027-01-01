use super::*;

/// Staging and unstaging, one file or the whole repository. Errors are shown
/// and counts refreshed through the panel that owns the changes list.
pub(crate) struct StagingActions;

pub(crate) struct FileStageRequest {
    pub repository: Entity<Repository>,
    pub stage: bool,
    pub entries: Vec<GitStatusEntry>,
}

impl StagingActions {
    pub(crate) fn stage_all(
        &self,
        panel: &mut GitPanel,
        _action: &StageAll,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if let Some(repository) = panel.active_repository.clone() {
            self.change_repository_stage(panel, repository, true, cx);
        }
    }

    pub(crate) fn unstage_all(
        &self,
        panel: &mut GitPanel,
        _action: &UnstageAll,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if let Some(repository) = panel.active_repository.clone() {
            self.change_repository_stage(panel, repository, false, cx);
        }
    }

    pub(crate) fn change_repository_stage(
        &self,
        _panel: &mut GitPanel,
        repository: Entity<Repository>,
        stage: bool,
        cx: &mut Context<GitPanel>,
    ) {
        cx.spawn({
            async move |this, cx| {
                let result = this
                    .update(cx, |_this, cx| {
                        repository.update(cx, |repo, cx| {
                            if stage {
                                repo.stage_all(cx)
                            } else {
                                repo.unstage_all(cx)
                            }
                        })
                    })?
                    .await;

                this.update(cx, |this, cx| {
                    if let Err(err) = result {
                        panel_show_error_toast(this, if stage { "add" } else { "reset" }, err, cx);
                    }
                    if let Some(repository) = this.active_repository.clone() {
                        this.changes.update_counts(repository.read(cx));
                    }
                    cx.notify()
                })
            }
        })
        .detach();
    }

    pub(crate) fn toggle_staged_for_entry(
        &self,
        panel: &mut GitPanel,
        repository: Entity<Repository>,
        entry: &GitStatusEntry,
        cx: &mut Context<GitPanel>,
    ) {
        let stage = match entry.stage_status(repository.read(cx)) {
            StageStatus::Staged => false,
            StageStatus::Unstaged | StageStatus::PartiallyStaged => true,
        };
        self.change_file_stage(
            panel,
            FileStageRequest {
                repository,
                stage,
                entries: vec![entry.clone()],
            },
            cx,
        );
    }

    fn change_file_stage(
        &self,
        _panel: &mut GitPanel,
        request: FileStageRequest,
        cx: &mut Context<GitPanel>,
    ) {
        let FileStageRequest {
            repository,
            stage,
            entries,
        } = request;
        cx.spawn({
            async move |this, cx| {
                let result = this
                    .update(cx, |this, cx| {
                        let task = repository.update(cx, |repo, cx| {
                            let repo_paths = entries
                                .iter()
                                .map(|entry| entry.repo_path.clone())
                                .unique()
                                .collect();
                            if stage {
                                repo.stage_entries(repo_paths, cx)
                            } else {
                                repo.unstage_entries(repo_paths, cx)
                            }
                        });
                        if let Some(repository) = this.active_repository.clone() {
                            this.changes.update_counts(repository.read(cx));
                        }
                        cx.notify();
                        task
                    })?
                    .await;

                this.update(cx, |this, cx| {
                    if let Err(err) = result {
                        panel_show_error_toast(this, if stage { "add" } else { "reset" }, err, cx);
                        if let Some(repository) = this.active_repository.clone() {
                            this.changes.update_counts(repository.read(cx));
                        }
                    }
                    cx.notify();
                })
            }
        })
        .detach();
    }

    pub(crate) fn render_buffer_header_controls(
        &self,
        panel: &GitPanel,
        entity: &Entity<GitPanel>,
        file: &Arc<dyn File>,
        _: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let project_path = (file.worktree_id(cx), file.path().clone()).into();
        let (repository, repo_path) = panel
            .project
            .read(cx)
            .git_store()
            .read(cx)
            .repository_and_path_for_project_path(&project_path, cx)?;
        let repo = repository.read(cx);
        let status = repo.status_for_path(&repo_path)?;
        let staging = status.status.staging();
        let is_staging_or_staged = repo
            .pending_ops_for_path(&repo_path)
            .map(|ops| !ops.last_op_errored() && (ops.staging() || ops.staged()))
            .or_else(|| staging.as_bool());

        let entry = GitStatusEntry {
            repo_path,
            status: status.status,
            staging,
        };
        let checkbox = Checkbox::new("stage-file", is_staging_or_staged.into())
            .disabled(panel.project.read(cx).is_read_only(cx))
            .on_click({
                let git_panel = entity.downgrade();
                move |_, _, cx| {
                    git_panel
                        .update(cx, |this, cx| {
                            StagingActions.toggle_staged_for_entry(
                                this,
                                repository.clone(),
                                &entry,
                                cx,
                            );
                            cx.stop_propagation();
                        })
                        .ok();
                }
            });
        Some(
            h_flex()
                .id("start-slot")
                .debug_selector(|| "stage-file".into())
                .text_ui_lg(cx)
                .child(checkbox)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .into_any_element(),
        )
    }
}
