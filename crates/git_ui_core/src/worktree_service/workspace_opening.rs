use std::path::PathBuf;

use anyhow::anyhow;
use collections::HashSet;
use fs::Fs;
use gpui::{AsyncWindowContext, Context, Entity, TaskExt, WeakEntity};
use project::project_settings::ProjectSettings;
use project::trusted_worktrees::{PathTrust, TrustedWorktrees};
use settings::Settings;
use util::ResultExt as _;
use workspace::{MultiWorkspace, OpenMode, PreviousWorkspaceState, Workspace};

/// Whether a worktree operation is creating a new one or switching to an
/// existing one. Controls whether the source workspace's state (dock layout,
/// open files) is inherited by the destination.
pub(super) enum WorktreeOperation {
    Create,
    Switch,
}

/// Propagates worktree trust from the source workspace to the new workspace.
/// If the source project's worktrees are all trusted, the new worktree paths
/// will also be trusted automatically.
fn maybe_propagate_worktree_trust(
    source_workspace: &WeakEntity<Workspace>,
    new_workspace: &Entity<Workspace>,
    paths: &[PathBuf],
    cx: &mut AsyncWindowContext,
) {
    cx.update(|_, cx| {
        if ProjectSettings::get_global(cx).session.trust_all_worktrees {
            return;
        }
        let source_is_trusted = source_workspace
            .upgrade()
            .map(|workspace| {
                let source_worktree_store = workspace.read(cx).project().read(cx).worktree_store();
                !TrustedWorktrees::has_restricted_worktrees(&source_worktree_store, cx)
            })
            .unwrap_or(false);

        if !source_is_trusted {
            return;
        }

        let worktree_store = new_workspace.read(cx).project().read(cx).worktree_store();
        let paths_to_trust: HashSet<_> = paths
            .iter()
            .filter_map(|path| {
                let (worktree, _) = worktree_store.read(cx).find_worktree(path, cx)?;
                Some(PathTrust::Worktree(worktree.read(cx).id()))
            })
            .collect();

        if !paths_to_trust.is_empty() {
            if let Some(trusted_store) = TrustedWorktrees::try_get_global(cx) {
                trusted_store.update(cx, |store, cx| {
                    store.trust(&worktree_store, paths_to_trust, cx);
                });
            }
        }
    })
    .ok();

    // After trust propagation, refresh the security modal on the new workspace
    // so it dismisses itself if there are no more restricted worktrees.
    cx.update(|window, cx| {
        new_workspace.update(cx, |workspace, cx| {
            workspace.show_worktree_trust_security_modal(false, window, cx);
        });
    })
    .ok();
}

async fn remap_worktree_paths(
    fs: &dyn Fs,
    path_remapping: &[(PathBuf, PathBuf)],
    unchanged_paths: &[PathBuf],
    open_file_paths: Vec<PathBuf>,
    active_file_path: Option<PathBuf>,
) -> (Vec<PathBuf>, Vec<String>) {
    // Remap every previously-open file path into the new worktree.
    let remap_path = |original_path: PathBuf| -> Option<PathBuf> {
        let best_match = path_remapping
            .iter()
            .filter_map(|(old_root, new_root)| {
                original_path
                    .strip_prefix(old_root)
                    .ok()
                    .map(|relative| (old_root.components().count(), new_root.join(relative)))
            })
            .max_by_key(|(depth, _)| *depth);

        if let Some((_, remapped_path)) = best_match {
            return Some(remapped_path);
        }

        for unchanged_path in unchanged_paths {
            if original_path.starts_with(unchanged_path) {
                return Some(original_path);
            }
        }
        None
    };

    let remapped_active_path = active_file_path.and_then(|p| remap_path(p));

    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::default();
    for path in open_file_paths {
        if let Some(remapped) = remap_path(path) {
            if remapped_active_path.as_ref() != Some(&remapped) && seen.insert(remapped.clone()) {
                candidates.push(remapped);
            }
        }
    }

    if let Some(active) = &remapped_active_path {
        if seen.insert(active.clone()) {
            candidates.push(active.clone());
        }
    }

    let mut paths_to_open = Vec::new();
    let mut missing_names = Vec::new();
    for path in candidates {
        match fs.metadata(&path).await {
            Ok(Some(_)) => paths_to_open.push(path),
            Ok(None) => missing_names.push(
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string()),
            ),
            Err(_) => paths_to_open.push(path),
        }
    }
    (paths_to_open, missing_names)
}

fn show_missing_worktree_files_notice(
    workspace: &mut Workspace,
    missing_names: &[String],
    cx: &mut Context<Workspace>,
) {
    if missing_names.is_empty() {
        return;
    }
    struct WorktreeMissingFilesToast;
    let toast_id = workspace::notifications::NotificationId::unique::<WorktreeMissingFilesToast>();
    workspace.show_toast(
        workspace::Toast::new(
            toast_id,
            format!(
                "Not reopened, no longer on disk: {}",
                missing_names.join(", ")
            ),
        ),
        cx,
    );
}

/// Core workspace opening logic shared by both create and switch flows.
/// Returns the newly opened workspace entity.
#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub(super) async fn open_worktree_workspace(
    all_paths: Vec<PathBuf>,
    path_remapping: Vec<(PathBuf, PathBuf)>,
    unchanged_paths: Vec<PathBuf>,
    has_non_git: bool,
    previous_state: PreviousWorkspaceState,
    workspace: WeakEntity<Workspace>,
    window_handle: Option<gpui::WindowHandle<MultiWorkspace>>,
    operation: WorktreeOperation,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<Workspace>> {
    let window_handle = window_handle
        .ok_or_else(|| anyhow!("No window handle available for workspace creation"))?;

    let path_list = util::path_list::PathList::new(&all_paths);
    let open_in_another_window = cx.update(|_, cx| {
        MultiWorkspace::workspace_in_other_window(&path_list, window_handle.window_id(), cx)
    })?;
    if let Some((other_window, open_workspace)) = open_in_another_window {
        workspace
            .update(cx, |workspace, cx| {
                workspace.set_active_worktree_creation(None, false, cx);
            })
            .log_err();
        other_window.update(cx, |multi_workspace, window, cx| {
            window.activate_window();
            multi_workspace.activate(open_workspace.clone(), None, window, cx);
        })?;
        return Ok(open_workspace);
    }

    let focused_dock = previous_state.focused_dock;

    let is_creating_new_worktree = matches!(operation, WorktreeOperation::Create);

    let transfer_state = is_creating_new_worktree;

    let source_for_transfer = if transfer_state {
        Some(workspace.clone())
    } else {
        None
    };

    let workspace_task = window_handle.update(cx, |multi_workspace, window, cx| {
        let init: Option<
            Box<
                dyn FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>) + Send,
            >,
        > = if transfer_state {
            let dock_structure = previous_state.dock_structure;
            Some(Box::new(
                move |workspace: &mut Workspace,
                      window: &mut gpui::Window,
                      cx: &mut gpui::Context<Workspace>| {
                    workspace.set_dock_structure(dock_structure, window, cx);
                },
            ))
        } else {
            None
        };

        multi_workspace.find_or_create_workspace(
            path_list,
            None,
            init,
            OpenMode::Add,
            source_for_transfer.clone(),
            window,
            cx,
        )
    })?;

    let new_workspace = workspace_task.await?;

    let panels_task = new_workspace.update(cx, |workspace, _cx| workspace.take_panels_task());

    if let Some(task) = panels_task {
        task.await.log_err();
    }

    new_workspace
        .update(cx, |workspace, cx| {
            workspace.project().read(cx).wait_for_initial_scan(cx)
        })
        .await;

    new_workspace
        .update(cx, |workspace, cx| {
            let repos = workspace
                .project()
                .read(cx)
                .repositories(cx)
                .values()
                .cloned()
                .collect::<Vec<_>>();

            let tasks = repos
                .into_iter()
                .map(|repo| repo.update(cx, |repo, _| repo.barrier()));
            futures::future::join_all(tasks)
        })
        .await;

    maybe_propagate_worktree_trust(&workspace, &new_workspace, &all_paths, cx);

    let (paths_to_open, missing_names) = if transfer_state {
        let fs = new_workspace.read_with(cx, |workspace, cx| {
            workspace.project().read(cx).fs().clone()
        });
        remap_worktree_paths(
            fs.as_ref(),
            &path_remapping,
            &unchanged_paths,
            previous_state.open_file_paths,
            previous_state.active_file_path,
        )
        .await
    } else {
        (Vec::new(), Vec::new())
    };

    if transfer_state {
        window_handle.update(cx, |_multi_workspace, window, cx| {
            new_workspace.update(cx, |workspace, cx| {
                if has_non_git {
                    struct WorktreeCreationToast;
                    let toast_id =
                        workspace::notifications::NotificationId::unique::<WorktreeCreationToast>();
                    workspace.show_toast(
                        workspace::Toast::new(
                            toast_id,
                            "Some project folders are not git repositories. \
                             They were included as-is without creating a worktree.",
                        ),
                        cx,
                    );
                }

                show_missing_worktree_files_notice(workspace, &missing_names, cx);

                if !paths_to_open.is_empty() {
                    let should_focus_center = focused_dock.is_none();
                    let open_task = workspace.open_paths(
                        paths_to_open,
                        workspace::OpenOptions {
                            focus: Some(false),
                            ..Default::default()
                        },
                        None,
                        window,
                        cx,
                    );
                    cx.spawn_in(window, async move |workspace, cx| {
                        for item in open_task.await.into_iter().flatten() {
                            item.log_err();
                        }
                        if should_focus_center {
                            workspace.update_in(cx, |workspace, window, cx| {
                                workspace.focus_center_pane(window, cx);
                            })?;
                        }
                        anyhow::Ok(())
                    })
                    .detach_and_log_err(cx);
                }
            });
        })?;
    }

    // Clear the creation status on the SOURCE workspace so its title bar
    // stops showing the loading indicator immediately.
    workspace
        .update(cx, |ws, cx| {
            ws.set_active_worktree_creation(None, false, cx);
        })
        .ok();

    window_handle.update(cx, |multi_workspace, window, cx| {
        multi_workspace.activate(new_workspace.clone(), source_for_transfer, window, cx);

        if is_creating_new_worktree {
            new_workspace.update(cx, |workspace, cx| {
                if let Some(dock_position) = focused_dock {
                    let dock = workspace.dock_at_position(dock_position);
                    if let Some(panel) = dock.read(cx).active_panel() {
                        panel.activation_focus_handle(cx).focus(window, cx);
                    }
                }
            });
        }
    })?;

    Ok(new_workspace)
}
