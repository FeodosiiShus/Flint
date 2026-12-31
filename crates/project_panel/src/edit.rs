//! The name editor for creating and renaming entries in the tree: what
//! may be typed, and what happens when the name is confirmed.

use super::*;

impl ProjectPanel {
    pub(super) fn populate_validation_error(&mut self, cx: &mut Context<Self>) {
        let edit_state = match self.state.edit_state.as_mut() {
            Some(state) => state,
            None => return,
        };
        let filename = self.filename_editor.read(cx).text(cx);
        if !filename.is_empty() {
            if filename.is_empty() {
                edit_state.validation_state =
                    ValidationState::Error("File or directory name cannot be empty.".to_string());
                cx.notify();
                return;
            }

            let trimmed_filename = filename.trim();
            if trimmed_filename != filename {
                edit_state.validation_state = ValidationState::Warning(
                    "File or directory name contains leading or trailing whitespace.".to_string(),
                );
                cx.notify();
                return;
            }
            if let Some(message) = self
                .project
                .read(cx)
                .path_style(cx)
                .entry_name_error(trimmed_filename)
            {
                edit_state.validation_state = ValidationState::Error(message.to_string());
                cx.notify();
                return;
            }
            let Ok(filename) = RelPath::from_unix_str(trimmed_filename) else {
                edit_state.validation_state = ValidationState::Warning(
                    "File or directory name contains leading or trailing whitespace.".to_string(),
                );
                cx.notify();
                return;
            };

            let project = self.project.read(cx);
            if let Some(worktree) = project.worktree_for_id(edit_state.worktree_id, cx)
                && let Some(entry) = worktree.read(cx).entry_for_id(edit_state.entry_id)
            {
                let mut already_exists = false;
                if edit_state.is_new_entry() {
                    let new_path = entry.path.join(filename);
                    if worktree.read(cx).entry_for_path(&new_path).is_some() {
                        already_exists = true;
                    }
                } else {
                    let new_path = match entry.path.clone().parent() {
                        Some(parent) => parent.join(&filename),
                        None => filename.to_owned(),
                    };

                    // We skip the collision check for worktree roots as the
                    // lookup resolves paths relative to the root itself,
                    // whereas renaming the root should resolve it against its
                    // parent directory. Otherwise, renaming `bar/` to `foo/`
                    // would report a false collision with `bar/foo/`.
                    if !project.entry_is_worktree_root(entry.id, cx)
                        && let Some(existing) = worktree.read(cx).entry_for_path(&new_path)
                        && existing.id != entry.id
                    {
                        already_exists = true;
                    }
                };
                if already_exists {
                    edit_state.validation_state = ValidationState::Error(format!(
                        "File or directory '{}' already exists at location. Please choose a different name.",
                        filename.as_unix_str()
                    ));
                    cx.notify();
                    return;
                }
            }
        }
        edit_state.validation_state = ValidationState::None;
        cx.notify();
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(super) fn confirm_edit(
        &mut self,
        refocus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        let edit_state = self.state.edit_state.as_mut()?;
        let worktree_id = edit_state.worktree_id;
        let is_new_entry = edit_state.is_new_entry();
        let mut filename = self.filename_editor.read(cx).text(cx);
        let path_style = self.project.read(cx).path_style(cx);
        if path_style.is_windows() {
            // on windows, trailing dots are ignored in paths
            // this can cause project panel to create a new entry with a trailing dot
            // while the actual one without the dot gets populated by the file watcher
            while let Some(trimmed) = filename.strip_suffix('.') {
                filename = trimmed.to_string();
            }
        }
        if filename.trim().is_empty() {
            return None;
        }

        let filename_indicates_dir = if path_style.is_windows() {
            filename.ends_with('/') || filename.ends_with('\\')
        } else {
            filename.ends_with('/')
        };
        if path_style.entry_name_error(&filename).is_some() {
            self.populate_validation_error(cx);
            return None;
        }
        let filename = RelPath::new(filename.as_ref(), path_style).ok()?.into_arc();

        edit_state.is_dir =
            edit_state.is_dir || (edit_state.is_new_entry() && filename_indicates_dir);
        let is_dir = edit_state.is_dir;
        let worktree = self.project.read(cx).worktree_for_id(worktree_id, cx)?;
        let entry = worktree.read(cx).entry_for_id(edit_state.entry_id)?.clone();

        let edit_task;
        let edited_entry_id;
        let new_project_path: ProjectPath;
        let changes: Vec<Change>;

        if is_new_entry {
            self.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: NEW_ENTRY_ID,
            });
            let new_path = entry.path.join(&filename);
            if worktree.read(cx).entry_for_path(&new_path).is_some() {
                return None;
            }

            edited_entry_id = NEW_ENTRY_ID;
            new_project_path = (worktree_id, new_path).into();
            let created_dirs = crate::undo::missing_parent_dirs(
                worktree.read(cx),
                worktree_id,
                new_project_path.path.as_ref(),
            );
            edit_task = self.project.update(cx, |project, cx| {
                project.create_entry(new_project_path.clone(), is_dir, cx)
            });
            changes = created_dirs
                .into_iter()
                .rev()
                .map(Change::DirCreated)
                .chain(std::iter::once(Change::Created(new_project_path)))
                .collect();
        } else {
            let new_path = match entry.path.parent() {
                Some(parent) => parent.join(&filename).into(),
                None => filename.clone(),
            };

            // We skip the collision check for worktree roots as the lookup
            // resolves paths relative to the root itself, whereas renaming the
            // root should resolve it against its parent directory. Otherwise,
            // renaming `bar/` to `foo/` would report a false collision with
            // `bar/foo/`.
            if !self.project.read(cx).entry_is_worktree_root(entry.id, cx)
                && let Some(existing) = worktree.read(cx).entry_for_path(&new_path)
            {
                if existing.id == entry.id && refocus {
                    window.focus(&self.focus_handle, cx);
                }
                return None;
            }
            edited_entry_id = entry.id;
            new_project_path = (worktree_id, new_path).into();

            // Before renaming, keep track of which directories will need to be
            // created, so we can remove these when undoing.
            let created_dirs = crate::undo::missing_parent_dirs(
                worktree.read(cx),
                worktree_id,
                new_project_path.path.as_ref(),
            );

            edit_task = self.project.update(cx, |project, cx| {
                project.rename_entry(edited_entry_id, new_project_path.clone(), cx)
            });

            // Record the directory creations shallowest-first, then the rename,
            // so undoing reverses them in the right order.
            changes = created_dirs
                .into_iter()
                .rev()
                .map(Change::DirCreated)
                .chain(std::iter::once(Change::Renamed(
                    (worktree_id, entry.path).into(),
                    new_project_path,
                )))
                .collect();
        };

        if refocus {
            window.focus(&self.focus_handle, cx);
        }
        edit_state.processing_filename = Some(filename);
        cx.notify();

        Some(cx.spawn_in(window, async move |project_panel, cx| {
            let new_entry = edit_task.await;
            project_panel.update(cx, |project_panel, cx| {
                project_panel.state.edit_state = None;
                cx.notify();
            })?;

            match new_entry {
                Err(e) => {
                    project_panel
                        .update_in(cx, |project_panel, window, cx| {
                            project_panel.clear_marks();
                            project_panel.update_visible_entries(None, false, false, window, cx);
                        })
                        .ok();
                    Err(e)?;
                }
                Ok(CreatedEntry::Included(new_entry)) => {
                    project_panel.update_in(cx, |project_panel, window, cx| {
                        // Only recording changes in included files as otherwise
                        // undoing some operations would fail, as
                        // `Worktree::entry_for_path` would return `None` for
                        // excluded paths.
                        // In the future we can look into adding support for recording
                        // changes in excluded paths, but that would mean updating
                        // methods that rely on `EntryId` to now rely on the actual
                        // paths.
                        project_panel.undo_manager.record(changes).log_err();

                        if let Some(selection) = &mut project_panel.selection
                            && selection.entry_id == edited_entry_id
                        {
                            selection.worktree_id = worktree_id;
                            selection.entry_id = new_entry.id;
                            project_panel.clear_marks();
                            project_panel.expand_to_selection(cx);
                        }
                        project_panel.update_visible_entries(None, false, false, window, cx);
                        if is_new_entry && !is_dir {
                            let settings = ProjectPanelSettings::get_global(cx);
                            if settings.auto_open.should_open_on_create() {
                                project_panel.open_entry(new_entry.id, true, false, cx);
                            }
                        }
                        cx.notify();
                    })?;
                }
                Ok(CreatedEntry::Excluded { abs_path }) => {
                    if let Some(open_task) = project_panel
                        .update_in(cx, |project_panel, window, cx| {
                            project_panel.clear_marks();
                            project_panel.update_visible_entries(None, false, false, window, cx);

                            if is_dir {
                                let directory_name = abs_path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| abs_path.to_string_lossy().into_owned());
                                project_panel.project.update(cx, |_, cx| {
                                    cx.emit(project::Event::Toast {
                                        notification_id: "excluded-directory".into(),
                                        message: format!(
                                            "Created an excluded directory at “{directory_name}”.\n\
                                            Alter file_scan_exclusions in the settings \
                                            to show it in the panel"
                                        ),
                                        link: None,
                                    })
                                });
                                None
                            } else {
                                project_panel
                                    .workspace
                                    .update(cx, |workspace, cx| {
                                        workspace.open_abs_path(
                                            abs_path,
                                            OpenOptions {
                                                visible: Some(OpenVisible::All),
                                                ..Default::default()
                                            },
                                            window,
                                            cx,
                                        )
                                    })
                                    .ok()
                            }
                        })
                        .ok()
                        .flatten()
                    {
                        open_task.await?;
                    }
                }
            }
            Ok(())
        }))
    }
}
