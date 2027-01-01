use super::*;
use editor::{EditorEvent, MultiBufferOffset};
use gpui::ScrollStrategy;
use util::{paths::PathStyle, rel_path::RelPath};

use super::file_tree::TreeRow;

pub(super) mod follow_ups;
pub(super) mod helpers;
pub(super) mod menus;
pub(super) mod name_field;
pub(super) mod tree_menus;

use helpers::{disjoint_paths, duplicate_one, partition_existing_paths, refuse_unsaved_changes};
pub(crate) use menus::{
    PathMenuAction, PathMenuActions, extend_path_menu, path_menu, reveal_in_file_manager,
};
use name_field::{BlurOutcome, ConfirmedNameEdit, NameEditRequest};
pub(super) use name_field::{NameEdit, ValidationState};

/// The parts of the panel a file action works on: the tree, the filesystem,
/// the session folder and the changes its rows are built from. Callers build
/// it from the panel's fields; what the panel itself has to do afterwards
/// comes back from the operations in `follow_ups`.
pub(in crate::inspector) struct ActionParts<'a> {
    pub(in crate::inspector) tree: &'a mut FileTree,
    pub(in crate::inspector) fs: Arc<dyn Fs>,
    pub(in crate::inspector) root: PathBuf,
    pub(in crate::inspector) changes: Vec<ChangedFile>,
}

impl<'a> ActionParts<'a> {
    pub(super) fn reload(&mut self, directory: &Path, cx: &mut Context<Inspector>) {
        self.tree
            .reload_directory(self.fs.clone(), self.root.clone(), directory, cx);
    }

    pub(super) fn rows(&mut self, edit: Option<&NameEdit>) -> Rc<[TreeRow]> {
        let changes = self.changes.clone();
        self.tree.tree_rows(&changes, edit)
    }
}

/// Creating, renaming, duplicating, moving and trashing files of the folder
/// tree, with the field in which a name is typed and the tree's menus.
pub(crate) struct FileActions {
    pub(super) menus: tree_menus::TreeMenus,
    name_field: name_field::NameField,
}

impl FileActions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        Self {
            menus: tree_menus::TreeMenus,
            name_field: name_field::NameField::new(window, cx),
        }
    }

    pub(crate) fn edit(&self) -> Option<&NameEdit> {
        self.name_field.edit()
    }

    pub(super) fn name_editor(&self) -> &Entity<Editor> {
        self.name_field.editor()
    }

    pub(super) fn validation(&self) -> &ValidationState {
        self.name_field.validation()
    }

    pub(super) fn is_editing(&self) -> bool {
        self.name_field.is_editing()
    }

    pub(super) fn validate_name_edit(&mut self, fs: &dyn Fs, cx: &mut Context<Inspector>) {
        self.name_field.validate(fs, cx);
    }

    pub(super) fn new_file_at(
        &mut self,
        mut parts: ActionParts<'_>,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.begin_name_edit(
            &mut parts,
            NameEditRequest {
                edit: NameEdit {
                    directory,
                    replaces: None,
                    is_directory: false,
                },
                selection: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn new_folder_at(
        &mut self,
        mut parts: ActionParts<'_>,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.begin_name_edit(
            &mut parts,
            NameEditRequest {
                edit: NameEdit {
                    directory,
                    replaces: None,
                    is_directory: true,
                },
                selection: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn rename_paths(
        &mut self,
        mut parts: ActionParts<'_>,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        if editor_files::has_unsaved_changes(&path, cx) {
            refuse_unsaved_changes(&path, "renaming it", window, cx);
            return;
        }
        let is_directory = parts.tree.listings.contains_directory_entry(&path);
        let directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| parts.root.clone());
        self.begin_name_edit(
            &mut parts,
            NameEditRequest {
                edit: NameEdit {
                    directory,
                    replaces: Some(path),
                    is_directory,
                },
                selection: None,
            },
            window,
            cx,
        );
    }

    /// Returns the paths to ask about, or nothing when there is nothing to
    /// trash or a file with unsaved changes stopped it.
    pub(super) fn trash_paths(
        &mut self,
        parts: &mut ActionParts<'_>,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Option<Vec<PathBuf>> {
        let (vanished, paths) = partition_existing_paths(parts.fs.as_ref(), paths);
        if !vanished.is_empty() {
            parts.tree.selection.forget_under(&vanished);
            if parts.tree.filter.remove_paths(&vanished) {
                parts.tree.display.invalidate_rows();
            }
            cx.notify();
        }
        if paths.is_empty() {
            return None;
        }
        if let Some(path) = paths
            .iter()
            .find(|path| editor_files::has_unsaved_changes(path, cx))
        {
            refuse_unsaved_changes(path, "moving it to Trash", window, cx);
            return None;
        }
        Some(paths)
    }

    pub(super) fn duplicate_paths(
        &mut self,
        fs: Arc<dyn Fs>,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let paths = disjoint_paths(paths);
        if paths.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let (created, failures) = cx
                .background_spawn(async move {
                    let mut created = Vec::new();
                    let mut failures = Vec::new();
                    for source in paths {
                        match duplicate_one(fs.as_ref(), &source).await {
                            Ok(target) => created.push((source, target)),
                            Err(error) => failures.push((source, format!("{error:#}"))),
                        }
                    }
                    (created, failures)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                follow_ups::apply_duplicate_outcome(this, created, failures, window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn copy_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Inspector>) {
        let text = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn copy_relative_paths(
        &mut self,
        root: &Path,
        paths: Vec<PathBuf>,
        cx: &mut Context<Inspector>,
    ) {
        let text = paths
            .iter()
            .map(|path| relative_path(path, root))
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn begin_name_edit(
        &mut self,
        parts: &mut ActionParts<'_>,
        request: NameEditRequest,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let NameEditRequest { edit, selection } = request;
        let NameEdit {
            directory,
            replaces,
            is_directory,
        } = edit;
        let searching =
            parts.tree.filter.has_query() || !parts.tree.filter.editor.read(cx).text(cx).is_empty();
        if searching {
            parts.tree.filter.editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            let context = parts
                .tree
                .search_context_for(parts.fs.clone(), parts.root.clone());
            parts.tree.set_filter(String::new(), context, cx);
        }
        for ancestor in
            super::file_tree::folder_listings::ancestors_to_expand(&parts.root.clone(), &directory)
        {
            parts.tree.listings.expand(&ancestor);
            parts.tree.listings.load(parts.fs.clone(), ancestor, cx);
        }
        let reloads = replaces.is_none();
        let edit_directory = directory.clone();
        self.name_field.begin(
            NameEditRequest {
                edit: NameEdit {
                    directory,
                    replaces,
                    is_directory,
                },
                selection,
            },
            window,
            cx,
        );
        parts.tree.display.invalidate_rows();
        if reloads {
            parts.reload(&edit_directory, cx);
        }
        let edit = self.edit().cloned();
        let rows = parts.rows(edit.as_ref());
        let shows_name_edit = rows
            .iter()
            .any(|row| matches!(row, TreeRow::NameEdit { .. }));
        if parts
            .tree
            .settings
            .clear_changed_only_unless(shows_name_edit)
        {
            parts.tree.display.invalidate_rows();
        }
        let rows = parts.rows(edit.as_ref());
        if let Some(index) = rows
            .iter()
            .position(|row| matches!(row, TreeRow::NameEdit { .. }))
        {
            parts
                .tree
                .display
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        self.name_field.focus(window, cx);
        cx.notify();
    }

    pub(super) fn confirm_field(
        &mut self,
        fs: &dyn Fs,
        cx: &mut Context<Inspector>,
    ) -> ConfirmedNameEdit {
        self.name_field.confirm(fs, cx)
    }

    pub(super) fn confirm_name_edit_on_blur(
        &mut self,
        fs: &dyn Fs,
        cx: &mut Context<Inspector>,
    ) -> BlurOutcome {
        self.name_field.confirm_on_blur(fs, cx)
    }

    pub(super) fn finish_name_edit(
        &mut self,
        parts: &mut ActionParts<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.name_field.finish(parts.tree, window, cx);
    }

    pub(super) fn cancel_name_edit(
        &mut self,
        parts: &mut ActionParts<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if !self.is_editing() {
            return;
        }
        self.finish_name_edit(parts, window, cx);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DraggedFiles {
    pub(crate) paths: Vec<PathBuf>,
}

impl Render for DraggedFiles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}
