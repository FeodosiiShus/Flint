use super::*;
use menu::{Cancel, Confirm};

pub(crate) type PathMenuAction = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

pub(crate) struct PathMenuActions {
    pub open: PathMenuAction,
    pub open_in_flint: PathMenuAction,
    pub reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)>,
}

pub(crate) fn extend_path_menu(
    mut menu: ContextMenu,
    path: &Path,
    is_directory: bool,
    deleted: bool,
    directory: &Path,
    actions: PathMenuActions,
    include_copy_path: bool,
) -> ContextMenu {
    let PathMenuActions {
        open,
        open_in_flint,
        reveal,
    } = actions;
    let full_path = path.to_string_lossy().into_owned();
    let relative_path = relative_path(path, directory);
    let path = path.to_path_buf();
    let entry = |label: &'static str, action: PathMenuAction| {
        let path = path.clone();
        ContextMenuEntry::new(label)
            .disabled(deleted)
            .handler(move |window, cx| action(path.clone(), window, cx))
    };
    if !is_directory {
        menu = menu
            .item(entry("Open", open))
            .item(entry("Open in Flint", open_in_flint))
            .separator();
    }
    let reveal_action: PathMenuAction = {
        let reveal = reveal.clone();
        Rc::new(move |path, window, cx| reveal(path, is_directory, window, cx))
    };
    menu = menu
        .item(entry(
            ui::utils::reveal_in_file_manager_label(false),
            reveal_action,
        ))
        .separator();
    if include_copy_path {
        menu = menu.entry("Copy Path", None, move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(full_path.clone()))
        });
    }
    menu.entry("Copy Relative Path", None, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(relative_path.clone()))
    })
}

pub(crate) fn path_menu(
    path: &Path,
    is_directory: bool,
    deleted: bool,
    directory: &Path,
    window: &mut Window,
    cx: &mut App,
    actions: PathMenuActions,
) -> Entity<ContextMenu> {
    let path = path.to_path_buf();
    let directory = directory.to_path_buf();
    ContextMenu::build(window, cx, move |menu, _, _| {
        extend_path_menu(
            menu,
            &path,
            is_directory,
            deleted,
            &directory,
            actions,
            true,
        )
    })
}

pub(crate) fn reveal_in_file_manager(
    fs: Arc<dyn Fs>,
    path: PathBuf,
    missing: &'static str,
    window: &Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            if open_in_editor::is_on_disk(fs.as_ref(), &path, missing, cx).await {
                cx.update(|_, cx| cx.reveal_path(&path)).ok();
            }
        })
        .detach();
}

impl Inspector {
    pub(crate) fn with_file_actions(&self, tree: Div, cx: &mut Context<Self>) -> Div {
        let inspector = cx.weak_entity();
        let background = right_click_menu("inspector-tree-background")
            .full_height()
            .trigger(|_, _, _| div().size_full())
            .maybe_menu(move |window, cx| {
                inspector
                    .update(cx, |this, cx| this.tree_background_menu(window, cx))
                    .ok()
            });
        div()
            .relative()
            .flex_none()
            .h_full()
            .min_h_0()
            .capture_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.file_actions.name_edit.is_some() {
                    this.confirm_name_edit(window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.file_actions.name_edit.is_some() {
                    this.cancel_name_edit(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(div().absolute().inset_0().child(background))
            .child(tree)
    }

    pub(crate) fn tree_background_menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let inspector = cx.weak_entity();
        let new_file_inspector = inspector.clone();
        let new_folder_inspector = inspector.clone();
        let collapse_inspector = inspector;
        let directory = self.directory.clone();
        let new_file_directory = directory.clone();
        let new_folder_directory = directory.clone();
        let reveal_directory = directory;
        let fs = self.fs.clone();
        ContextMenu::build(window, cx, move |mut menu, _, _| {
            menu = menu
                .item(
                    ContextMenuEntry::new("New File…").handler(move |window, cx| {
                        let directory = new_file_directory.clone();
                        new_file_inspector
                            .update(cx, |this, cx| {
                                this.new_file_at(directory, window, cx);
                            })
                            .ok();
                    }),
                )
                .item(
                    ContextMenuEntry::new("New Folder…").handler(move |window, cx| {
                        let directory = new_folder_directory.clone();
                        new_folder_inspector
                            .update(cx, |this, cx| {
                                this.new_folder_at(directory, window, cx);
                            })
                            .ok();
                    }),
                )
                .separator()
                .item(
                    ContextMenuEntry::new("Collapse All").handler(move |_window, cx| {
                        collapse_inspector
                            .update(cx, |this, cx| {
                                this.file_tree.listings.collapse_all();
                                this.file_tree.display.invalidate_rows();
                                this.sync_disk_watch(cx);
                                cx.notify();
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

    pub(crate) fn tree_row_menu(
        &self,
        path: &Path,
        is_directory: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let deleted = self.file_tree.deleted.contains(path) || !self.fs.path_exists(path);
        let target_paths = self.paths_for_target(path);
        let (copy_path_text, copy_relative_text) = copy_texts(&target_paths, &self.directory);
        let PathMenuActions {
            open,
            open_in_flint,
            reveal,
        } = path_menu_actions_for(cx.weak_entity(), self.fs.clone());
        let open_path = path.to_path_buf();
        let open_in_flint_path = path.to_path_buf();
        let reveal_path = path.to_path_buf();
        let edit_inspector = cx.weak_entity();
        let edit_paths = target_paths;
        let edit_path = path.to_path_buf();
        let new_directory = if is_directory {
            path.to_path_buf()
        } else {
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.directory.clone())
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
                    edit_inspector,
                    edit_paths,
                    edit_path,
                    edit_directory,
                    has_group,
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

    fn paths_for_target(&self, target: &Path) -> Vec<PathBuf> {
        let selected = self.file_tree.selection.selected_present(&|path: &Path| {
            self.file_tree.deleted.still_present(self.fs.as_ref(), path)
        });
        if selected.iter().any(|path| path == target) {
            selected
        } else {
            vec![target.to_path_buf()]
        }
    }
}

fn add_row_edit_items(
    mut menu: ContextMenu,
    inspector: gpui::WeakEntity<Inspector>,
    paths: Vec<PathBuf>,
    path: PathBuf,
    directory: PathBuf,
    has_group: bool,
) -> ContextMenu {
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
            ContextMenuEntry::new("New File…").handler(move |window, cx| {
                let directory = new_file_directory.clone();
                new_file_inspector
                    .update(cx, |this, cx| {
                        this.new_file_at(directory, window, cx);
                    })
                    .ok();
            }),
        )
        .item(
            ContextMenuEntry::new("New Folder…").handler(move |window, cx| {
                let directory = new_folder_directory.clone();
                new_folder_inspector
                    .update(cx, |this, cx| {
                        this.new_folder_at(directory, window, cx);
                    })
                    .ok();
            }),
        );
    let rename_inspector = inspector.clone();
    let duplicate_inspector = inspector.clone();
    let duplicate_paths = paths.clone();
    let trash_inspector = inspector;
    menu.separator()
        .item(ContextMenuEntry::new("Rename…").handler(move |window, cx| {
            let path = path.clone();
            rename_inspector
                .update(cx, |this, cx| {
                    this.rename_paths(vec![path], window, cx);
                })
                .ok();
        }))
        .item(
            ContextMenuEntry::new("Duplicate").handler(move |window, cx| {
                let paths = duplicate_paths.clone();
                duplicate_inspector
                    .update(cx, |this, cx| {
                        this.duplicate_paths(paths, window, cx);
                    })
                    .ok();
            }),
        )
        .item(
            ContextMenuEntry::new("Move to Trash").handler(move |window, cx| {
                let paths = paths.clone();
                trash_inspector
                    .update(cx, |this, cx| {
                        this.trash_paths(paths, window, cx);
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
                    show_error(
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

fn copy_texts(paths: &[PathBuf], directory: &Path) -> (String, String) {
    let copy_path_text = paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    let copy_relative_text = paths
        .iter()
        .map(|path| relative_path(path, directory))
        .collect::<Vec<_>>()
        .join("\n");
    (copy_path_text, copy_relative_text)
}

fn path_menu_actions_for(
    inspector: gpui::WeakEntity<Inspector>,
    fs: std::sync::Arc<dyn fs::Fs>,
) -> PathMenuActions {
    let open_inspector = inspector.clone();
    let open: PathMenuAction = Rc::new(move |path, window, cx| {
        inspector
            .update(cx, |this, cx| this.open_file(path, window, cx))
            .ok();
    });
    let open_in_flint: PathMenuAction = Rc::new(move |path, _window, cx| {
        open_inspector
            .update(cx, |_, cx| cx.emit(InspectorEvent::OpenInFlint(path, None)))
            .ok();
    });
    let reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)> =
        Rc::new(move |path, is_directory, window, cx| {
            let missing = if is_directory {
                open_in_editor::FOLDER_IS_MISSING
            } else {
                open_in_editor::FILE_IS_MISSING
            };
            reveal_in_file_manager(fs.clone(), path, missing, window, cx);
        });
    PathMenuActions {
        open,
        open_in_flint,
        reveal,
    }
}
