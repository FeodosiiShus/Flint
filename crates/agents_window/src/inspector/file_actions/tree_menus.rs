use super::menus::{PathMenuActions, reveal_in_file_manager};
use super::*;

pub(super) struct BackgroundMenu {
    inspector: WeakEntity<Inspector>,
    directory: PathBuf,
    fs: Arc<dyn Fs>,
}

impl BackgroundMenu {
    pub(super) fn new(
        inspector: WeakEntity<Inspector>,
        directory: PathBuf,
        fs: Arc<dyn Fs>,
    ) -> Self {
        Self {
            inspector,
            directory,
            fs,
        }
    }

    pub(super) fn inspector(&self) -> &WeakEntity<Inspector> {
        &self.inspector
    }

    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn fs(&self) -> &Arc<dyn Fs> {
        &self.fs
    }
}

pub(super) struct RowMenu {
    pub(super) path: PathBuf,
    pub(super) is_directory: bool,
    pub(super) deleted: bool,
    pub(super) directory: PathBuf,
    pub(super) actions: PathMenuActions,
    pub(super) copy_path_text: String,
    pub(super) copy_relative_text: String,
    pub(super) targets: Vec<PathBuf>,
}

/// The tree's background and row menus.
pub(in crate::inspector) struct TreeMenus;

impl TreeMenus {
    pub(super) fn background(
        &self,
        menu_args: BackgroundMenu,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Entity<ContextMenu> {
        let inspector = menu_args.inspector().clone();
        let new_file = inspector.clone();
        let new_folder = inspector.clone();
        let collapse = inspector;
        let fs = menu_args.fs().clone();
        let directory = menu_args.directory().to_path_buf();
        let new_file_directory = directory.clone();
        let new_folder_directory = directory.clone();
        let reveal_directory = directory;
        ContextMenu::build(window, cx, move |mut menu, _, _| {
            menu = menu
                .item(
                    ContextMenuEntry::new("New File…").handler(move |window, cx| {
                        let directory = new_file_directory.clone();
                        new_file
                            .update(cx, |this, cx| {
                                let parts = ActionParts {
                                    tree: &mut this.file_tree,
                                    fs: this.disk_sync.fs.clone(),
                                    root: this.directory.clone(),
                                    changes: this.changes.clone(),
                                };
                                this.file_actions.new_file_at(parts, directory, window, cx);
                            })
                            .ok();
                    }),
                )
                .item(
                    ContextMenuEntry::new("New Folder…").handler(move |window, cx| {
                        let directory = new_folder_directory.clone();
                        new_folder
                            .update(cx, |this, cx| {
                                let parts = ActionParts {
                                    tree: &mut this.file_tree,
                                    fs: this.disk_sync.fs.clone(),
                                    root: this.directory.clone(),
                                    changes: this.changes.clone(),
                                };
                                this.file_actions
                                    .new_folder_at(parts, directory, window, cx);
                            })
                            .ok();
                    }),
                )
                .separator()
                .item(
                    ContextMenuEntry::new("Collapse All").handler(move |_window, cx| {
                        collapse
                            .update(cx, |this, cx| {
                                super::follow_ups::collapse_all_folders(this, cx);
                            })
                            .ok();
                    }),
                )
                .separator();
            menu.item(
                ContextMenuEntry::new(ui::utils::reveal_in_file_manager_label(false)).handler(
                    move |window, cx| {
                        reveal_in_file_manager(
                            fs.clone(),
                            reveal_directory.clone(),
                            open_in_editor::FOLDER_IS_MISSING,
                            window,
                            cx,
                        );
                    },
                ),
            )
        })
    }

    pub(super) fn row_menu(
        &self,
        row: RowMenu,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Entity<ContextMenu> {
        let RowMenu {
            path,
            is_directory,
            deleted,
            directory,
            actions,
            copy_path_text,
            copy_relative_text,
            targets,
        } = row;
        let PathMenuActions {
            open,
            open_in_flint,
            reveal,
        } = actions;
        let open_path = path.clone();
        let open_in_flint_path = path.clone();
        let reveal_path = path.clone();
        let edit_inspector = cx.weak_entity();
        let edit_paths = targets;
        let new_directory = if is_directory {
            path.clone()
        } else {
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| directory.clone())
        };
        let terminal_directory = new_directory.clone();
        let edit_directory = new_directory;
        ContextMenu::build(window, cx, move |mut menu, _, _| {
            let mut has_group = false;
            if !is_directory && !deleted {
                menu = menu
                    .item(ContextMenuEntry::new("Open").handler(move |window, cx| {
                        open(open_path.clone(), window, cx);
                    }))
                    .item(
                        ContextMenuEntry::new("Open in Flint").handler(move |window, cx| {
                            open_in_flint(open_in_flint_path.clone(), window, cx);
                        }),
                    );
                has_group = true;
            }
            if !deleted {
                menu = add_row_edit_items(
                    menu,
                    RowEditItems {
                        inspector: edit_inspector,
                        paths: edit_paths,
                        path: path.clone(),
                        directory: edit_directory,
                        has_group,
                    },
                );
                has_group = true;
            }
            if has_group {
                menu = menu.separator();
            }
            menu = menu
                .entry("Copy Path", None, move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy_path_text.clone()))
                })
                .entry("Copy Relative Path", None, move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy_relative_text.clone()))
                });
            if !deleted {
                menu = menu
                    .item(
                        ContextMenuEntry::new(ui::utils::reveal_in_file_manager_label(false))
                            .handler(move |window, cx| {
                                reveal(reveal_path.clone(), is_directory, window, cx);
                            }),
                    )
                    .item(
                        ContextMenuEntry::new("Open in Terminal").handler(move |window, cx| {
                            open_terminal_at(terminal_directory.clone(), window, cx);
                        }),
                    );
            }
            menu
        })
    }
}

pub(super) struct RowEditItems {
    inspector: WeakEntity<Inspector>,
    paths: Vec<PathBuf>,
    path: PathBuf,
    directory: PathBuf,
    has_group: bool,
}

fn add_row_edit_items(mut menu: ContextMenu, items: RowEditItems) -> ContextMenu {
    let RowEditItems {
        inspector,
        paths,
        path,
        directory,
        has_group,
    } = items;
    if has_group {
        menu = menu.separator();
    }
    let add_inspector = inspector.clone();
    let add_paths = paths.clone();
    menu = menu.item(
        ContextMenuEntry::new("Add to Message").handler(move |_, cx| {
            add_inspector
                .update(cx, |_, cx| {
                    cx.emit(InspectorEvent::AddToMessage(add_paths.clone()));
                })
                .ok();
        }),
    );
    let new_file_inspector = inspector.clone();
    let new_folder_inspector = inspector.clone();
    let new_file_directory = directory.clone();
    let new_folder_directory = directory;
    menu = menu
        .separator()
        .item(
            ContextMenuEntry::new("New File\u{2026}").handler(move |window, cx| {
                let directory = new_file_directory.clone();
                new_file_inspector
                    .update(cx, |this, cx| {
                        let parts = ActionParts {
                            tree: &mut this.file_tree,
                            fs: this.disk_sync.fs.clone(),
                            root: this.directory.clone(),
                            changes: this.changes.clone(),
                        };
                        this.file_actions.new_file_at(parts, directory, window, cx);
                    })
                    .ok();
            }),
        )
        .item(
            ContextMenuEntry::new("New Folder\u{2026}").handler(move |window, cx| {
                let directory = new_folder_directory.clone();
                new_folder_inspector
                    .update(cx, |this, cx| {
                        let parts = ActionParts {
                            tree: &mut this.file_tree,
                            fs: this.disk_sync.fs.clone(),
                            root: this.directory.clone(),
                            changes: this.changes.clone(),
                        };
                        this.file_actions
                            .new_folder_at(parts, directory, window, cx);
                    })
                    .ok();
            }),
        );
    let rename_inspector = inspector.clone();
    let rename_path = path;
    let duplicate_inspector = inspector.clone();
    let duplicate_paths = paths.clone();
    let trash_inspector = inspector;
    menu.separator()
        .item(
            ContextMenuEntry::new("Rename\u{2026}").handler(move |window, cx| {
                let path = rename_path.clone();
                rename_inspector
                    .update(cx, |this, cx| {
                        let parts = ActionParts {
                            tree: &mut this.file_tree,
                            fs: this.disk_sync.fs.clone(),
                            root: this.directory.clone(),
                            changes: this.changes.clone(),
                        };
                        this.file_actions
                            .rename_paths(parts, vec![path], window, cx);
                    })
                    .ok();
            }),
        )
        .item(
            ContextMenuEntry::new("Duplicate").handler(move |window, cx| {
                let paths = duplicate_paths.clone();
                duplicate_inspector
                    .update(cx, |this, cx| {
                        let fs = this.disk_sync.fs.clone();
                        this.file_actions.duplicate_paths(fs, paths, window, cx);
                    })
                    .ok();
            }),
        )
        .item(
            ContextMenuEntry::new("Move to Trash").handler(move |window, cx| {
                let paths = paths.clone();
                trash_inspector
                    .update(cx, |this, cx| {
                        let mut parts = ActionParts {
                            tree: &mut this.file_tree,
                            fs: this.disk_sync.fs.clone(),
                            root: this.directory.clone(),
                            changes: this.changes.clone(),
                        };
                        if let Some(paths) =
                            this.file_actions.trash_paths(&mut parts, paths, window, cx)
                        {
                            super::follow_ups::confirm_trash(this, paths, window, cx);
                        }
                    })
                    .ok();
            }),
        )
}

fn open_terminal_at(directory: PathBuf, window: &Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = util::external_terminal::open_in_external_terminal(&directory).await
            {
                cx.update(|window, cx| {
                    super::helpers::show_error(
                        window,
                        cx,
                        "Could not open the terminal",
                        Some(format!("{error:#}")),
                    );
                })
                .ok();
            }
        })
        .detach();
}
