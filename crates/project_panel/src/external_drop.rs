use super::*;

struct ExternalDrop {
    paths: Vec<Arc<Path>>,
    open_file_path: Option<Arc<Path>>,
    target_directory: Arc<RelPath>,
    worktree: Entity<Worktree>,
    fs: Arc<dyn Fs>,
    workspace: WeakEntity<Workspace>,
}

struct OpenedDrop {
    opened_entries: Vec<ProjectEntryId>,
    worktree: Entity<Worktree>,
    open_file_after_drop: bool,
}

pub(super) fn drop_external_files(
    panel: &mut ProjectPanel,
    paths: &[PathBuf],
    entry_id: ProjectEntryId,
    window: &mut Window,
    cx: &mut Context<ProjectPanel>,
) {
    let paths: Vec<Arc<Path>> = paths.iter().map(|path| Arc::from(path.clone())).collect();
    let open_file_path = match paths.as_slice() {
        [path] => Some(path.clone()),
        _ => None,
    };

    let Some((target_directory, worktree, fs)) = external_drop_target(panel, entry_id, cx) else {
        return;
    };

    let drop = ExternalDrop {
        paths,
        open_file_path,
        target_directory,
        worktree,
        fs,
        workspace: panel.workspace.clone(),
    };
    let workspace = drop.workspace.clone();

    cx.spawn_in(window, async move |this, cx| {
        let result = run_external_drop(drop, this, cx).await;
        result
            .map_err(|error| format!("{error:#}"))
            .notify_workspace_async_err(workspace, cx);
    })
    .detach();
}

fn external_drop_target(
    panel: &ProjectPanel,
    entry_id: ProjectEntryId,
    cx: &App,
) -> Option<(Arc<RelPath>, Entity<Worktree>, Arc<dyn Fs>)> {
    let project = panel.project.read(cx);
    let fs = project.fs().clone();
    let worktree = project.worktree_for_entry(entry_id, cx)?;
    let entry = worktree.read(cx).entry_for_id(entry_id)?;
    let path = entry.path.clone();
    let target_directory = if entry.is_dir() {
        path
    } else {
        path.parent()?.into()
    };
    Some((target_directory, worktree, fs))
}

async fn run_external_drop(
    mut drop: ExternalDrop,
    this: WeakEntity<ProjectPanel>,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let open_file_after_drop = match drop.open_file_path.clone() {
        Some(path) => cx.background_spawn(async move { path.is_file() }).await,
        None => false,
    };
    let paths_to_replace = find_existing_drop_paths(&drop, cx).await?;
    let paths_to_overwrite = confirm_overwrite_paths(&mut drop, &paths_to_replace, cx).await?;

    if drop.paths.is_empty() {
        return Ok(());
    }

    let ExternalDrop {
        paths,
        target_directory,
        worktree,
        fs,
        ..
    } = drop;
    let (worktree_id, task) = worktree.update(cx, |worktree, cx| {
        (
            worktree.id(),
            worktree.copy_external_entries(target_directory, paths, paths_to_overwrite, fs, cx),
        )
    });
    let opened_entries: Vec<_> = task.await?;
    this.update_in(cx, move |this, window, cx| {
        finish_external_drop(
            this,
            worktree_id,
            OpenedDrop {
                opened_entries,
                worktree,
                open_file_after_drop,
            },
            window,
            cx,
        );
    })
}

async fn find_existing_drop_paths(
    drop: &ExternalDrop,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<(String, Arc<Path>)>> {
    let local_target_directory = drop.worktree.read_with(cx, |worktree, _| {
        worktree
            .is_local()
            .then(|| worktree.absolutize(&drop.target_directory))
    });

    let mut paths_to_replace = Vec::new();
    for path in &drop.paths {
        let Some(file_name) = path.file_name() else {
            continue;
        };
        let destination_exists = match &local_target_directory {
            Some(local_target_directory) => {
                let destination = local_target_directory.join(file_name);
                exists_on_disk(drop.fs.as_ref(), &destination)
                    .await
                    .with_context(|| format!("failed to check {destination:?}"))?
            }
            None => file_name
                .to_str()
                .and_then(|name| RelPath::from_unix_str(name).log_err())
                .is_some_and(|name| {
                    drop.worktree.read_with(cx, |worktree, _| {
                        worktree
                            .entry_for_path(&drop.target_directory.join(name))
                            .is_some()
                    })
                }),
        };
        if destination_exists {
            paths_to_replace.push((file_name.to_string_lossy().into_owned(), path.clone()));
        }
    }
    Ok(paths_to_replace)
}

async fn confirm_overwrite_paths(
    drop: &mut ExternalDrop,
    paths_to_replace: &[(String, Arc<Path>)],
    cx: &mut AsyncWindowContext,
) -> Result<collections::HashSet<Arc<Path>>> {
    let mut paths_to_overwrite = collections::HashSet::default();
    for (filename, original_path) in paths_to_replace {
        let prompt_detail = format!(
            "A file or folder with name “{filename}” already exists in the \
             destination folder."
        );
        let answer = cx
            .update(|window, cx| {
                window.prompt(
                    PromptLevel::Warning,
                    "Do you want to replace it?",
                    Some(&prompt_detail),
                    &["Replace", "Cancel"],
                    cx,
                )
            })?
            .await?;

        if answer == 0 {
            paths_to_overwrite.insert(original_path.clone());
        } else if let Some(item_index) = drop.paths.iter().position(|path| path == original_path) {
            drop.paths.remove(item_index);
        }
    }
    Ok(paths_to_overwrite)
}

fn finish_external_drop(
    panel: &mut ProjectPanel,
    worktree_id: WorktreeId,
    opened: OpenedDrop,
    window: &mut Window,
    cx: &mut Context<ProjectPanel>,
) {
    let OpenedDrop {
        opened_entries,
        worktree,
        open_file_after_drop,
    } = opened;
    let mut did_open = false;
    if open_file_after_drop && let Some(&entry_id) = opened_entries.first() {
        let settings = *ProjectPanelSettings::get_global(cx);
        if settings.auto_open.should_open_on_drop() {
            panel.open_entry(entry_id, true, false, cx);
            did_open = true;
        }
    }

    if !did_open {
        let new_selection = opened_entries
            .last()
            .map(|&entry_id| (worktree_id, entry_id));
        for &entry_id in &opened_entries {
            panel.expand_entry(worktree_id, entry_id, cx);
        }
        panel.clear_marks();
        panel.update_visible_entries(new_selection, false, false, window, cx);
    }

    let changes: Vec<Change> = opened_entries
        .iter()
        .filter_map(|entry_id| {
            worktree.read(cx).entry_for_id(*entry_id).map(|entry| {
                Change::Created(ProjectPath {
                    worktree_id,
                    path: entry.path.clone(),
                })
            })
        })
        .collect();

    panel.undo_manager.record(changes).log_err();
}
