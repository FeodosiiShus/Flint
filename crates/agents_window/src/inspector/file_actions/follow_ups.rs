use super::helpers::{
    NameEditOutcome, ReadyNameEdit, multiple_files_message, removal_detail, show_error, trash_all,
    trash_failure_message,
};
use super::name_field::ConfirmedNameEdit;
use super::tree_menus::{BackgroundMenu, RowMenu};
use super::*;

/// The panel's part after a file action finished on disk: opening the new
/// file, following a renamed tab, closing trashed tabs, reading folders
/// again and selecting what was made. The actions themselves live on
/// `FileActions`; this only applies what they return.
pub(super) fn reload_directory(
    this: &mut Inspector,
    directory: &Path,
    cx: &mut Context<Inspector>,
) {
    let fs = this.disk_sync.fs.clone();
    let root = this.directory.clone();
    this.file_tree.reload_directory(fs, root, directory, cx);
}

pub(super) fn spawn_name_edit(
    this: &mut Inspector,
    ready: ReadyNameEdit,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let ReadyNameEdit {
        operation,
        failure_message,
        base_directory,
    } = ready;
    let fs = this.disk_sync.fs.clone();
    let mut parts = ActionParts {
        tree: &mut this.file_tree,
        fs: this.disk_sync.fs.clone(),
        root: this.directory.clone(),
        changes: this.changes.clone(),
    };
    this.file_actions.finish_name_edit(&mut parts, window, cx);
    let background = cx.background_spawn(async move { operation.run(fs.as_ref()).await });
    cx.spawn_in(window, async move |this, cx| {
        let result = background.await;
        this.update_in(cx, |this, window, cx| match result {
            Ok(NameEditOutcome::Created { path, is_directory }) => apply_created_name_edit(
                this,
                CreatedEdit {
                    base_directory,
                    path,
                    is_directory,
                },
                window,
                cx,
            ),
            Ok(NameEditOutcome::Renamed { from, to }) => apply_renamed_name_edit(
                this,
                RenamedEdit {
                    base_directory,
                    from,
                    to,
                },
                cx,
            ),
            Err(error) => {
                show_error(window, cx, &failure_message, Some(format!("{error:#}")));
                reload_directory(this, &base_directory, cx);
                cx.notify();
            }
        })
        .ok();
    })
    .detach();
}

struct CreatedEdit {
    base_directory: PathBuf,
    path: PathBuf,
    is_directory: bool,
}

struct RenamedEdit {
    base_directory: PathBuf,
    from: PathBuf,
    to: PathBuf,
}

fn apply_created_name_edit(
    this: &mut Inspector,
    created: CreatedEdit,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let CreatedEdit {
        base_directory,
        path,
        is_directory,
    } = created;
    reload_directory(this, &base_directory, cx);
    if let Some(parent) = path.parent()
        && parent != base_directory
    {
        reload_directory(this, parent, cx);
    }
    super::super::file_tree::reveal_and_select(this, &path, cx);
    if !is_directory {
        this.open_file(path, window, cx);
    }
    cx.notify();
}

fn apply_renamed_name_edit(
    this: &mut Inspector,
    renamed: RenamedEdit,
    cx: &mut Context<Inspector>,
) {
    let RenamedEdit {
        base_directory,
        from,
        to,
    } = renamed;
    rename_tabs(this, &from, &to, cx);
    this.file_tree
        .selection
        .forget_under(std::slice::from_ref(&from));
    rename_tree_state(this, &from, &to);
    let old_parent = from
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base_directory.clone());
    let new_parent = to
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base_directory.clone());
    reload_directory(this, &old_parent, cx);
    if new_parent != old_parent {
        reload_directory(this, &new_parent, cx);
    }
    if base_directory != old_parent && base_directory != new_parent {
        reload_directory(this, &base_directory, cx);
    }
    super::super::file_tree::reveal_and_select(this, &to, cx);
    {
        let folders = crate::inspector::file_tree::folders_to_watch(
            &mut this.file_tree,
            crate::inspector::file_tree::WatchArgs {
                changes: &this.changes,
                edit: this.file_actions.edit(),
                tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
            },
        );
        this.disk_sync.sync_watch(folders, &this.tabs, cx);
    }
    cx.notify();
}

fn rename_tree_state(this: &mut Inspector, from: &Path, to: &Path) {
    let moved = |path: &Path| -> Option<PathBuf> {
        let suffix = path.strip_prefix(from).ok()?;
        if suffix.as_os_str().is_empty() {
            Some(to.to_path_buf())
        } else {
            Some(to.join(suffix))
        }
    };
    this.file_tree.listings.rename_paths(&moved);
}

fn rename_tabs(this: &mut Inspector, from: &Path, to: &Path, cx: &mut Context<Inspector>) {
    let moves = tab_moves(this, from, to);
    for tab_move in moves {
        apply_tab_move(this, tab_move, cx);
    }
}

struct TabMove {
    index: usize,
    old_path: PathBuf,
    new_path: PathBuf,
    buffer: Option<Entity<Buffer>>,
}

fn tab_moves(this: &mut Inspector, from: &Path, to: &Path) -> Vec<TabMove> {
    let mut moves = Vec::new();
    for (index, tab) in this.tabs.iter().enumerate() {
        let Ok(suffix) = tab.path().strip_prefix(from) else {
            continue;
        };
        let new_path = if suffix.as_os_str().is_empty() {
            to.to_path_buf()
        } else {
            to.join(suffix)
        };
        if new_path == tab.path() {
            continue;
        }
        let buffer = match &tab.content {
            FileContent::Loaded { text_diff, .. } => Some(text_diff.buffer.clone()),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => None,
        };
        moves.push(TabMove {
            index,
            old_path: tab.path().to_path_buf(),
            new_path,
            buffer,
        });
    }
    moves
}

fn apply_tab_move(this: &mut Inspector, tab_move: TabMove, cx: &mut Context<Inspector>) {
    let TabMove {
        index,
        old_path,
        new_path,
        buffer,
    } = tab_move;
    if let Some(tab) = this.tabs.get_mut(index) {
        tab.rename_path(new_path.clone());
    }
    if old_path.extension() != new_path.extension()
        && let Some(buffer) = buffer
    {
        super::super::media::color_buffer(
            buffer,
            new_path.clone(),
            this.disk_sync.language_registry.clone(),
            cx,
        )
        .detach();
    }
    if this.active_file.as_deref() == Some(old_path.as_path()) {
        this.active_file = Some(new_path.clone());
    }
    if let Some(shown) = this.shown_before.as_mut()
        && shown.as_deref() == Some(old_path.as_path())
    {
        *shown = Some(new_path);
    }
}

pub(in crate::inspector) fn confirm_trash(
    this: &mut Inspector,
    paths: Vec<PathBuf>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let names = paths.iter().map(|path| file_name(path)).collect::<Vec<_>>();
    let message = multiple_files_message(&names);
    let detail = removal_detail(&names, cx);
    let answer = window.prompt(
        gpui::PromptLevel::Warning,
        &message,
        detail.as_deref(),
        &["Trash", "Cancel"],
        cx,
    );
    let fs = this.disk_sync.fs.clone();
    cx.spawn_in(window, async move |this, cx| {
        if answer.await != Ok(0) {
            return;
        }
        let (trashed, failures) = cx
            .background_spawn(async move { trash_all(fs, paths).await })
            .await;
        this.update_in(cx, |this, window, cx| {
            apply_trash_outcome(this, trashed, failures, window, cx)
        })
        .ok();
    })
    .detach();
}

fn apply_trash_outcome(
    this: &mut Inspector,
    trashed: Vec<PathBuf>,
    failures: Vec<(PathBuf, String)>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    this.file_tree.selection.forget_under(&trashed);
    if this.file_tree.filter.remove_paths(&trashed) {
        this.file_tree.display.invalidate_rows();
    }
    for path in &trashed {
        close_tabs_under(this, path, window, cx);
        if let Some(parent) = path.parent() {
            reload_directory(this, parent, cx);
        }
    }
    if !trashed.is_empty() {
        this.file_tree.check_deleted_files(
            &this.changes.clone(),
            this.disk_sync.fs.clone(),
            this.changes_view.clone(),
            window,
            cx,
        );
    }
    if !failures.is_empty() {
        let message = trash_failure_message(trashed.len(), failures.len());
        let detail = failures
            .into_iter()
            .map(|(path, error)| format!("{}: {error}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        show_error(window, cx, &message, Some(detail));
    }
    cx.notify();
}

fn close_tabs_under(
    this: &mut Inspector,
    path: &Path,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let to_close = this
        .tabs
        .iter()
        .map(|tab| tab.path().to_path_buf())
        .filter(|tab_path| tab_path.as_path() == path || tab_path.starts_with(path))
        .collect::<Vec<_>>();
    for tab_path in to_close {
        this.close_file(&tab_path, window, cx);
    }
}

pub(super) fn apply_duplicate_outcome(
    this: &mut Inspector,
    created: Vec<(PathBuf, PathBuf)>,
    failures: Vec<(PathBuf, String)>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    for (_, target) in &created {
        if let Some(parent) = target.parent() {
            reload_directory(this, parent, cx);
        }
    }
    if let Some((_, last)) = created.last() {
        let edit = this.file_actions.edit().cloned();
        let rows = this
            .file_tree
            .tree_rows(&this.changes.clone(), edit.as_ref());
        this.file_tree.selection.select_only(last);
        this.file_tree.display.scroll_to_path(&rows, last);
    }
    if !failures.is_empty() {
        let detail = failures
            .into_iter()
            .map(|(path, error)| format!("{}: {error}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        show_error(window, cx, "Could not duplicate", Some(detail));
    }
    cx.notify();
}

/// Confirming the name field from the tree's keys: run the edit it resolved
/// to, or end the field when it resolved to nothing.
pub(in crate::inspector) fn confirm_name_edit(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let fs = this.disk_sync.fs.clone();
    match this.file_actions.confirm_field(fs.as_ref(), cx) {
        ConfirmedNameEdit::Ready(ready) => spawn_name_edit(this, ready, window, cx),
        ConfirmedNameEdit::Cancelled => {
            let mut parts = ActionParts {
                tree: &mut this.file_tree,
                fs: this.disk_sync.fs.clone(),
                root: this.directory.clone(),
                changes: this.changes.clone(),
            };
            this.file_actions.cancel_name_edit(&mut parts, window, cx);
        }
        ConfirmedNameEdit::Rejected => {}
    }
}

pub(in crate::inspector) fn tree_background_menu(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> Entity<ContextMenu> {
    this.file_actions
        .menus
        .background(tree_background_args(this, cx), window, cx)
}

fn tree_background_args(this: &Inspector, cx: &mut Context<Inspector>) -> BackgroundMenu {
    BackgroundMenu::new(
        cx.weak_entity(),
        this.directory.clone(),
        this.disk_sync.fs.clone(),
    )
}

pub(in crate::inspector) fn tree_row_menu(
    this: &mut Inspector,
    path: &Path,
    is_directory: bool,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> Entity<ContextMenu> {
    let deleted = this.file_tree.deleted.contains(path) || !this.disk_sync.fs.path_exists(path);
    let targets = paths_for_target(this, path);
    let (copy_path_text, copy_relative_text) = copy_texts(&targets, &this.directory);
    let menu = RowMenu {
        path: path.to_path_buf(),
        is_directory,
        deleted,
        directory: this.directory.clone(),
        actions: path_menu_actions_for(cx.weak_entity(), this.disk_sync.fs.clone()),
        copy_path_text,
        copy_relative_text,
        targets,
    };
    this.file_actions.menus.row_menu(menu, window, cx)
}

fn paths_for_target(this: &Inspector, target: &Path) -> Vec<PathBuf> {
    let selected = this.file_tree.selection.selected_present(&|path: &Path| {
        this.file_tree
            .deleted
            .still_present(this.disk_sync.fs.as_ref(), path)
    });
    if selected.iter().any(|path| path == target) {
        selected
    } else {
        vec![target.to_path_buf()]
    }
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

pub(super) fn collapse_all_folders(this: &mut Inspector, cx: &mut Context<Inspector>) {
    this.file_tree.listings.collapse_all();
    this.file_tree.display.invalidate_rows();
    {
        let folders = crate::inspector::file_tree::folders_to_watch(
            &mut this.file_tree,
            crate::inspector::file_tree::WatchArgs {
                changes: &this.changes,
                edit: this.file_actions.edit(),
                tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
            },
        );
        this.disk_sync.sync_watch(folders, &this.tabs, cx);
    }
    cx.notify();
}

pub(super) fn path_menu_actions_for(
    inspector: WeakEntity<Inspector>,
    fs: Arc<dyn Fs>,
) -> super::menus::PathMenuActions {
    let open_inspector = inspector.clone();
    let open: super::menus::PathMenuAction = Rc::new(move |path, window, cx| {
        inspector
            .update(cx, |this, cx| this.open_file(path, window, cx))
            .ok();
    });
    let open_in_flint: super::menus::PathMenuAction = Rc::new(move |path, _window, cx| {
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
            super::menus::reveal_in_file_manager(fs.clone(), path, missing, window, cx);
        });
    super::menus::PathMenuActions {
        open,
        open_in_flint,
        reveal,
    }
}
