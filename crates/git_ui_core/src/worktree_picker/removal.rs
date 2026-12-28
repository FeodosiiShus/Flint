use super::*;
use crate::notifications::show_error_toast;
use gpui::AsyncApp;

pub(super) fn remove_worktree_command(path: &Path, force: bool) -> String {
    if force {
        format!("worktree remove --force {}", path.display())
    } else {
        format!("worktree remove {}", path.display())
    }
}

struct WorktreeRemoveForceDeletePrompt {
    required_error_substrings: &'static [&'static str],
    title: fn(&str) -> String,
    detail: &'static str,
}

impl WorktreeRemoveForceDeletePrompt {
    fn matches(&self, normalized_error_message: &str) -> bool {
        self.required_error_substrings
            .iter()
            .all(|substring| normalized_error_message.contains(substring))
    }
}

const WORKTREE_REMOVE_FORCE_DELETE_PROMPTS: &[WorktreeRemoveForceDeletePrompt] =
    &[WorktreeRemoveForceDeletePrompt {
        required_error_substrings: &[
            "contains modified or untracked files",
            "use --force to delete it",
        ],
        title: dirty_worktree_force_delete_title,
        detail: "Force delete it?",
    }];

fn dirty_worktree_force_delete_title(display_name: &str) -> String {
    format!("Worktree \"{display_name}\" contains modified or untracked files")
}

pub(super) fn force_delete_prompt_for_worktree_remove_error(
    error: &anyhow::Error,
    display_name: &str,
) -> Option<(String, &'static str)> {
    let normalized_error_message = error.to_string().to_lowercase();
    WORKTREE_REMOVE_FORCE_DELETE_PROMPTS
        .iter()
        .find(|prompt| prompt.matches(&normalized_error_message))
        .map(|prompt| ((prompt.title)(display_name), prompt.detail))
}

/// What to tell the user when git refuses to remove a worktree because it is locked.
fn locked_worktree_detail(error: &anyhow::Error, path: &Path) -> Option<String> {
    let message = error.to_string();
    let (_, after) = message.split_once("cannot remove a locked working tree")?;
    let reason = after
        .split_once("lock reason: ")
        .and_then(|(_, reason)| reason.lines().next())
        .map(|reason| format!("Lock reason: {reason}\n"))
        .unwrap_or_default();
    Some(format!(
        "{reason}Unlock it with `git worktree unlock {}`, then delete it again.",
        path.display()
    ))
}

fn report_failed_removal(
    workspace: Entity<Workspace>,
    error: anyhow::Error,
    path: &Path,
    display_name: &str,
    command: String,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(detail) = locked_worktree_detail(&error, path) else {
        show_error_toast(workspace, command, error, cx);
        return;
    };
    let message = format!("Worktree \"{display_name}\" is locked and was not deleted.");
    // Nothing depends on the answer, so it is not awaited.
    drop(window.prompt(PromptLevel::Warning, &message, Some(&detail), &["OK"], cx));
}

struct OpenProject {
    window: gpui::WindowHandle<MultiWorkspace>,
    workspace: Entity<Workspace>,
    worktree_id: project::WorktreeId,
}

/// The projects of every window that show the folder `path`. Read before it is removed, since a
/// symlink to it cannot be resolved afterwards.
async fn projects_open_on(path: &Path, fs: &dyn Fs, cx: &mut AsyncApp) -> Vec<OpenProject> {
    let roots = cx.update(|cx| {
        let mut roots = Vec::new();
        for window in cx.windows() {
            let Some(window) = window.downcast::<MultiWorkspace>() else {
                continue;
            };
            let Some(multi_workspace) = window.read(cx).log_err() else {
                continue;
            };
            for workspace in multi_workspace.workspaces() {
                for worktree in workspace.read(cx).project().read(cx).visible_worktrees(cx) {
                    let worktree = worktree.read(cx);
                    roots.push((
                        worktree.abs_path(),
                        OpenProject {
                            window,
                            workspace: workspace.clone(),
                            worktree_id: worktree.id(),
                        },
                    ));
                }
            }
        }
        roots
    });

    let mut open_projects = Vec::new();
    for (root, open_project) in roots {
        let is_removed = root.as_ref() == path
            || fs
                .canonicalize(&root)
                .await
                .log_err()
                .is_some_and(|resolved| resolved == path);
        if is_removed {
            open_projects.push(open_project);
        }
    }
    open_projects
}

/// Closes what showed a removed worktree: the whole project when it showed nothing else, after
/// asking about unsaved changes, and otherwise only the folder.
fn close_projects(open_projects: Vec<OpenProject>, cx: &mut AsyncApp) {
    for open_project in open_projects {
        let OpenProject {
            window,
            workspace,
            worktree_id,
        } = open_project;
        window
            .update(cx, |multi_workspace, window, cx| {
                let project = workspace.read(cx).project().clone();
                if project.read(cx).visible_worktrees(cx).count() > 1 {
                    project.update(cx, |project, cx| project.remove_worktree(worktree_id, cx));
                } else {
                    multi_workspace
                        .close_workspace(&workspace, window, cx)
                        .detach_and_log_err(cx);
                }
            })
            .log_err();
    }
}

impl WorktreePickerDelegate {
    pub(super) fn delete_worktree(
        &mut self,
        ix: usize,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(entry) = self.matches.get(ix) else {
            return;
        };
        let WorktreeEntry::Worktree { worktree, .. } = entry else {
            return;
        };
        if !self.can_delete_worktree(worktree)
            || self.deleting_worktree_paths.contains(&worktree.path)
        {
            return;
        }

        let repo = self.project.read(cx).active_repository(cx);
        let Some(repo) = repo else {
            return;
        };
        let path = worktree.path.clone();
        let display_name = worktree.directory_name(self.worktree_name_anchor());
        let workspace = self.workspace.clone();

        self.deleting_worktree_paths.insert(path.clone());
        if self.hovered_delete_index == Some(ix) {
            self.hovered_delete_index = None;
        }
        cx.notify();

        let fs = self.project.read(cx).fs().clone();

        cx.spawn_in(window, async move |picker, cx| {
            let open_projects = projects_open_on(&path, fs.as_ref(), cx).await;
            let initial_result = match repo
                .update(cx, |repo, _| repo.remove_worktree(path.clone(), force))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    picker.update_in(cx, |picker, _window, cx| {
                        if picker.delegate.deleting_worktree_paths.remove(&path) {
                            cx.notify();
                        }
                    })?;
                    return Err(error.into());
                }
            };

            let (result, attempted_force) = match initial_result {
                Ok(()) => (Ok(()), force),
                Err(error) => {
                    log::error!("Failed to remove worktree: {}", error);

                    let force_delete_prompt = (!force)
                        .then(|| {
                            force_delete_prompt_for_worktree_remove_error(&error, &display_name)
                        })
                        .flatten();

                    if let Some((title, detail)) = force_delete_prompt {
                        picker.update_in(cx, |picker, _window, cx| {
                            if picker.delegate.deleting_worktree_paths.remove(&path) {
                                cx.notify();
                            }
                        })?;

                        let answer = cx.update(|window, cx| {
                            window.prompt(
                                PromptLevel::Warning,
                                &title,
                                Some(detail),
                                &[
                                    gpui::PromptButton::cancel("Cancel"),
                                    gpui::PromptButton::new("Force Delete"),
                                ],
                                cx,
                            )
                        })?;

                        if answer.await != Ok(1) {
                            return Ok(());
                        }

                        let should_retry = picker.update_in(cx, |picker, _window, cx| {
                            let worktree_still_exists = picker
                                .delegate
                                .all_worktrees
                                .iter()
                                .any(|worktree| worktree.path == path);
                            if !worktree_still_exists
                                || !picker.delegate.deleting_worktree_paths.insert(path.clone())
                            {
                                return false;
                            }
                            cx.notify();
                            true
                        })?;

                        if !should_retry {
                            return Ok(());
                        }

                        let retry = match repo
                            .update(cx, |repo, _| repo.remove_worktree(path.clone(), true))
                            .await
                        {
                            Ok(result) => result,
                            Err(error) => {
                                picker.update_in(cx, |picker, _window, cx| {
                                    if picker.delegate.deleting_worktree_paths.remove(&path) {
                                        cx.notify();
                                    }
                                })?;
                                return Err(error.into());
                            }
                        };

                        if let Err(error) = &retry {
                            log::error!("Failed to force remove worktree: {error}");
                        }

                        (retry, true)
                    } else {
                        (Err(error), force)
                    }
                }
            };

            if let Err(error) = result {
                picker.update_in(cx, |picker, _window, cx| {
                    if picker.delegate.deleting_worktree_paths.remove(&path) {
                        cx.notify();
                    }
                })?;

                if let Some(workspace) = workspace.upgrade() {
                    cx.update(|window, cx| {
                        let command = remove_worktree_command(&path, attempted_force);
                        report_failed_removal(
                            workspace,
                            error,
                            &path,
                            &display_name,
                            command,
                            window,
                            cx,
                        );
                    })?;
                }

                return Ok(());
            }

            close_projects(open_projects, cx);

            picker.update_in(cx, |picker, _window, cx| {
                picker.delegate.deleting_worktree_paths.remove(&path);
                picker.delegate.matches.retain(|e| {
                    !matches!(e, WorktreeEntry::Worktree { worktree, .. } if worktree.path == path)
                });
                picker.delegate.all_worktrees.retain(|w| w.path != path);
                if picker.delegate.matches.is_empty() {
                    picker.delegate.selected_index = 0;
                } else if picker.delegate.selected_index >= picker.delegate.matches.len() {
                    picker.delegate.selected_index = picker.delegate.matches.len() - 1;
                }
                picker.delegate.hovered_delete_index = None;
                cx.notify();
            })?;

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Finds the workspace in this window (other than the picker's own
    /// workspace) that has `worktree_path` open as a visible worktree.
    pub(super) fn workspace_for_open_worktree(
        &self,
        worktree_path: &Path,
        window: &Window,
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        if self.active_worktree_paths.contains(worktree_path) {
            return None;
        }
        let multi_workspace = window.root::<MultiWorkspace>().flatten()?;
        let workspace = self.workspace.upgrade()?;
        let group_key = workspace.read(cx).project_group_key(cx);
        multi_workspace
            .read(cx)
            .workspaces_for_project_group(&group_key, cx)
            .into_iter()
            .find(|group_workspace| {
                *group_workspace != workspace
                    && group_workspace
                        .read(cx)
                        .project()
                        .read(cx)
                        .visible_worktrees(cx)
                        .any(|worktree| {
                            let abs_path = worktree.read(cx).abs_path();
                            abs_path.as_ref() == worktree_path
                                || self
                                    .resolved_paths
                                    .get(abs_path.as_ref())
                                    .is_some_and(|resolved| resolved == worktree_path)
                        })
            })
    }

    pub(super) fn remove_worktree_from_window(
        &mut self,
        worktree_path: &Path,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if self.deleting_worktree_paths.contains(worktree_path) {
            return;
        }
        let Some(workspace_to_remove) = self.workspace_for_open_worktree(worktree_path, window, cx)
        else {
            return;
        };
        let Some(window_handle) = window.window_handle().downcast::<MultiWorkspace>() else {
            return;
        };

        cx.spawn_in(window, async move |picker, cx| {
            let removed = window_handle
                .update(cx, |multi_workspace, window, cx| {
                    multi_workspace.remove(
                        [workspace_to_remove.clone()],
                        RemovalIntent::CloseProject,
                        window,
                        cx,
                    )
                })?
                .await?;

            if removed {
                picker.update_in(cx, |picker, window, cx| {
                    picker.delegate.refresh_project_worktree_paths(window, cx);
                    picker.refresh(window, cx);
                })?;
            }

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }
}
