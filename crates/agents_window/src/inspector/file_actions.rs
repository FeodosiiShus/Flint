use super::*;
use crate::text_style::{AgentText, text_field};
use editor::{EditorEvent, MultiBufferOffset};
use fs::{CopyOptions, CreateOptions, RemoveOptions, RenameOptions, copy_recursive};
use gpui::{PromptLevel, ScrollStrategy};
use util::{paths::PathStyle, rel_path::RelPath};

use super::file_tree::TreeRow;

mod menus;
mod names;

pub(crate) use names::same_path_ignoring_case;

pub(crate) use menus::{
    PathMenuAction, PathMenuActions, extend_path_menu, path_menu, reveal_in_file_manager,
};
use names::{
    disjoint_paths, duplicate_one, refuse_unsaved_changes, removal_detail, resolve_edit_name,
    run_name_edit, show_error,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ValidationState {
    None,
    Error(String),
    Warning(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NameEdit {
    pub(super) directory: PathBuf,
    pub(super) replaces: Option<PathBuf>,
    pub(super) is_directory: bool,
}

/// Starting a name edit in a folder, replacing a file there.
pub(super) struct NameEditRequest {
    pub(super) directory: PathBuf,
    pub(super) replaces: Option<PathBuf>,
    pub(super) is_directory: bool,
    pub(super) selection: Option<Range<usize>>,
}

impl NameEditRequest {
    fn selection_end(replaces: Option<&Path>, is_directory: bool, name: &str) -> usize {
        if replaces.is_none() {
            0
        } else if is_directory {
            name.len()
        } else {
            Path::new(name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().len())
                .unwrap_or(name.len())
        }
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

pub(super) struct FileActions {
    name_edit: Option<NameEdit>,
    name_editor: Entity<Editor>,
    validation: ValidationState,
    _name_subscription: Subscription,
}

enum NameEditOutcome {
    Created { path: PathBuf, is_directory: bool },
    Renamed { from: PathBuf, to: PathBuf },
}

impl FileActions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        let name_editor = cx.new(|cx| Editor::single_line(window, cx));
        let name_subscription = cx.subscribe_in(
            &name_editor,
            window,
            |this: &mut Inspector, _, event: &EditorEvent, window, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.validate_name_edit(cx);
                }
                if matches!(event, EditorEvent::Blurred) && window.is_window_active() {
                    this.confirm_name_edit_on_blur(window, cx);
                }
            },
        );
        Self {
            name_edit: None,
            name_editor,
            validation: ValidationState::None,
            _name_subscription: name_subscription,
        }
    }
}

impl Inspector {
    pub(super) fn name_edit(&self) -> Option<&NameEdit> {
        self.files.actions.name_edit.as_ref()
    }

    pub(super) fn render_name_edit(&self, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = self.files.actions.name_edit.as_ref() else {
            return gpui::Empty.into_any_element();
        };
        let filename = self.files.actions.name_editor.read(cx).text(cx);
        let icon = if edit.is_directory {
            Icon::new(IconName::Folder)
        } else if filename.is_empty() {
            Icon::new(IconName::File)
        } else {
            file_icon(Path::new(&filename), cx)
        };
        let validation = match &self.files.actions.validation {
            ValidationState::None => None,
            ValidationState::Error(message) => Some((
                message,
                Color::Custom(ui::danger_color(cx)),
                ui::danger_color(cx),
            )),
            ValidationState::Warning(message) => {
                Some((message, ui::waiting_color(cx), ui::amber()))
            }
        };
        let field = h_flex()
            .debug_selector(|| "inspector-name-editor".into())
            .w_full()
            .min_w_0()
            .h(ui::DENSE_ROW_HEIGHT)
            .items_center()
            .pl(messages::tree_indent(depth))
            .pr(px(8.))
            .gap(px(8.))
            .child(icon.size(IconSize::Medium))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded(ui::GLASS_RADIUS_SMALL)
                    .bg(ui::raised_fill(cx))
                    .px(px(4.))
                    .child(text_field(
                        &self.files.actions.name_editor,
                        AgentText::Body,
                        cx,
                    )),
            );
        let mut row = div().relative().w_full().min_w_0().flex_none().child(field);
        if let Some((message, color, border)) = validation {
            row = row.child(gpui::deferred(
                div()
                    .debug_selector(|| "inspector-name-error".into())
                    .occlude()
                    .absolute()
                    .top_full()
                    .mt(px(4.))
                    .left(messages::tree_indent(depth))
                    .right(px(8.))
                    .p(ui::POPOVER_CONTENT_PADDING)
                    .popup_surface(cx)
                    .border_color(border)
                    .child(
                        Label::new(message.clone())
                            .size(LabelSize::Small)
                            .color(color),
                    ),
            ));
        }
        row.into_any_element()
    }

    pub(super) fn new_file_at(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_name_edit(
            NameEditRequest {
                directory,
                replaces: None,
                is_directory: false,
                selection: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn new_folder_at(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_name_edit(
            NameEditRequest {
                directory,
                replaces: None,
                is_directory: true,
                selection: None,
            },
            window,
            cx,
        );
    }

    pub(super) fn rename_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        if editor_files::has_unsaved_changes(&path, cx) {
            refuse_unsaved_changes(&path, "renaming it", window, cx);
            return;
        }
        let is_directory = self.is_directory_in_listings(&path);
        let directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.session.directory.clone());
        self.begin_name_edit(
            NameEditRequest {
                directory,
                replaces: Some(path),
                is_directory,
                selection: None,
            },
            window,
            cx,
        );
    }

    fn existing_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let vanished = paths
            .iter()
            .filter(|path| !self.session.fs.path_exists(path))
            .cloned()
            .collect::<Vec<_>>();
        if !vanished.is_empty() {
            self.forget_selection_under(&vanished);
            self.remove_paths_from_filter(&vanished);
            cx.notify();
        }
        let existing = paths
            .into_iter()
            .filter(|path| self.session.fs.path_exists(path))
            .collect();
        disjoint_paths(existing)
    }

    pub(super) fn trash_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.existing_paths(paths, cx);
        if paths.is_empty() {
            return;
        }
        if let Some(path) = paths
            .iter()
            .find(|path| editor_files::has_unsaved_changes(path, cx))
        {
            refuse_unsaved_changes(path, "moving it to Trash", window, cx);
            return;
        }
        let names = paths.iter().map(|path| file_name(path)).collect::<Vec<_>>();
        let message = match names.as_slice() {
            [name] => format!("Do you want to trash “{name}”?"),
            _ => format!("Do you want to trash the following {} files?", names.len()),
        };
        let detail = removal_detail(&names, cx);
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            detail.as_deref(),
            &["Trash", "Cancel"],
            cx,
        );
        let fs = self.session.fs.clone();
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let (trashed, failures) = cx
                .background_spawn(async move {
                    let mut trashed = Vec::new();
                    let mut failures = Vec::new();
                    for path in paths {
                        match fs
                            .trash(
                                &path,
                                RemoveOptions {
                                    recursive: true,
                                    ignore_if_not_exists: false,
                                },
                            )
                            .await
                        {
                            Ok(_) => trashed.push(path),
                            Err(error) => failures.push((path, format!("{error:#}"))),
                        }
                    }
                    (trashed, failures)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.after_trash(trashed, failures, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn after_trash(
        &mut self,
        trashed: Vec<PathBuf>,
        failures: Vec<(PathBuf, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget_selection_under(&trashed);
        self.remove_paths_from_filter(&trashed);
        for path in &trashed {
            self.close_tabs_under(path, window, cx);
            if let Some(parent) = path.parent() {
                self.reload_directory(parent, cx);
            }
        }
        if !trashed.is_empty() {
            self.check_deleted_files(window, cx);
        }
        if !failures.is_empty() {
            let total = trashed.len() + failures.len();
            let message = if failures.len() == 1 && total == 1 {
                "Could not move the file to Trash".to_string()
            } else {
                format!(
                    "Could not move {} of {} files to Trash",
                    failures.len(),
                    total
                )
            };
            let detail = failures
                .into_iter()
                .map(|(path, error)| format!("{}: {error}", path.display()))
                .collect::<Vec<_>>()
                .join("\n");
            show_error(window, cx, &message, Some(detail));
        }
        cx.notify();
    }

    pub(super) fn duplicate_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = disjoint_paths(paths);
        if paths.is_empty() {
            return;
        }
        let fs = self.session.fs.clone();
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
                for (_, target) in &created {
                    if let Some(parent) = target.parent() {
                        this.reload_directory(parent, cx);
                    }
                }
                if let Some((_, last)) = created.last() {
                    this.select_path(last, cx);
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
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn copy_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let text = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn copy_relative_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let text = paths
            .iter()
            .map(|path| relative_path(path, &self.session.directory))
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn clear_filter_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let searching = !self.files.tree.filter_query.trim().is_empty()
            || !self.files.tree.filter_editor.read(cx).text(cx).is_empty();
        if searching {
            self.files.tree.filter_editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.set_filter(String::new(), cx);
        }
    }

    fn expand_ancestors_of(&mut self, directory: &Path, cx: &mut Context<Self>) {
        let mut ancestor = directory.parent();
        while let Some(folder) = ancestor {
            if folder == self.session.directory || !folder.starts_with(&self.session.directory) {
                break;
            }
            self.files.tree.expanded.insert(folder.to_path_buf());
            self.load_directory(folder.to_path_buf(), cx);
            ancestor = folder.parent();
        }
    }

    fn begin_name_edit(
        &mut self,
        request: NameEditRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NameEditRequest {
            directory,
            replaces,
            is_directory,
            selection,
        } = request;
        let name = replaces
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let selection = selection.unwrap_or_else(|| {
            0..NameEditRequest::selection_end(replaces.as_deref(), is_directory, &name)
        });
        self.clear_filter_search(window, cx);
        self.expand_ancestors_of(&directory, cx);
        if replaces.is_none() {
            self.reload_directory(&directory, cx);
        }
        self.files.actions.name_editor.update(cx, |editor, cx| {
            editor.set_text(name, window, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([
                    MultiBufferOffset(selection.start)..MultiBufferOffset(selection.end)
                ]);
            });
        });
        self.files.actions.name_edit = Some(NameEdit {
            directory,
            replaces,
            is_directory,
        });
        self.files.actions.validation = ValidationState::None;
        self.files.tree.tree_rows = None;
        let shows_name_edit = self
            .tree_rows()
            .iter()
            .any(|row| matches!(row, TreeRow::NameEdit { .. }));
        if self.files.tree.changed_only && !shows_name_edit {
            self.files.tree.changed_only = false;
            self.files.tree.tree_rows = None;
        }
        let rows = self.tree_rows();
        if let Some(index) = rows
            .iter()
            .position(|row| matches!(row, TreeRow::NameEdit { .. }))
        {
            self.files
                .tree
                .tree_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        window.focus(&self.files.actions.name_editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn validate_name_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.files.actions.name_edit.clone() else {
            return;
        };
        let filename = self.files.actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if validation != self.files.actions.validation {
            self.files.actions.validation = validation;
            cx.notify();
        }
    }

    fn validation_for_name(&self, edit: &NameEdit, filename: &str) -> ValidationState {
        if filename.trim().is_empty() {
            return ValidationState::Error("File or directory name cannot be empty.".to_string());
        }
        if filename.trim() != filename {
            return ValidationState::Warning(
                "File or directory name contains leading or trailing whitespace.".to_string(),
            );
        }
        if let Some(message) = PathStyle::local().entry_name_error(filename) {
            return ValidationState::Error(message.to_string());
        }
        let Ok(relative) = RelPath::from_unix_str(filename) else {
            return ValidationState::Warning(
                "File or directory name contains leading or trailing whitespace.".to_string(),
            );
        };
        let target = edit.directory.join(relative.as_std_path());
        if self.session.fs.path_exists(&target) && !self.is_same_target(edit, &target) {
            return ValidationState::Error(format!(
                "File or directory '{}' already exists at location. Please choose a different name.",
                relative.as_unix_str()
            ));
        }
        ValidationState::None
    }

    fn confirm_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.files.actions.name_edit.clone() else {
            return;
        };
        let filename = self.files.actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if validation != self.files.actions.validation {
            self.files.actions.validation = validation;
            cx.notify();
        }
        if matches!(self.files.actions.validation, ValidationState::Error(_)) {
            return;
        }
        let Some((relative, ends_with_separator)) = resolve_edit_name(&filename) else {
            self.files.actions.validation = ValidationState::Warning(
                "File or directory name contains leading or trailing whitespace.".to_string(),
            );
            cx.notify();
            return;
        };
        let Some((target, is_directory, case_only)) =
            self.name_edit_target(&edit, &relative, ends_with_separator, window, cx)
        else {
            return;
        };
        let old_name = edit.replaces.as_deref().map(file_name).unwrap_or_default();
        let failure_message = match (&edit.replaces, is_directory) {
            (Some(_), _) => format!("Could not rename “{old_name}”"),
            (None, true) => "Could not create the folder".to_string(),
            (None, false) => "Could not create the file".to_string(),
        };
        let base_directory = edit.directory;
        let replaces = edit.replaces;
        self.finish_name_edit(window, cx);
        let fs = self.session.fs.clone();
        let request = NameEditRequest {
            directory: base_directory.clone(),
            replaces,
            is_directory,
            selection: None,
        };
        let operation = cx.background_spawn(run_name_edit(
            fs,
            names::NameEditWork {
                request,
                target,
                case_only,
            },
        ));
        cx.spawn_in(window, async move |this, cx| {
            let result = operation.await;
            this.update_in(cx, |this, window, cx| {
                this.after_name_edit(result, &base_directory, &failure_message, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn name_edit_target(
        &mut self,
        edit: &NameEdit,
        relative: &Path,
        ends_with_separator: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(PathBuf, bool, bool)> {
        let is_directory = edit.is_directory || (edit.replaces.is_none() && ends_with_separator);
        let target = edit.directory.join(relative);
        if let Some(replaces) = &edit.replaces {
            if *replaces == target {
                self.cancel_name_edit(window, cx);
                return None;
            }
            if self.session.fs.path_exists(&target) && !self.is_case_only_change(replaces, &target)
            {
                self.taken_name_error(relative, cx);
                return None;
            }
        } else if self.session.fs.path_exists(&target) {
            self.taken_name_error(relative, cx);
            return None;
        }
        let case_only = edit
            .replaces
            .as_ref()
            .is_some_and(|replaces| self.is_case_only_change(replaces, &target));
        Some((target, is_directory, case_only))
    }

    fn after_name_edit(
        &mut self,
        result: Result<NameEditOutcome>,
        base_directory: &Path,
        failure_message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(NameEditOutcome::Created { path, is_directory }) => {
                self.reload_directory(base_directory, cx);
                if let Some(parent) = path.parent()
                    && parent != base_directory
                {
                    self.reload_directory(parent, cx);
                }
                self.reveal_in_tree(&path, cx);
                self.select_path(&path, cx);
                if !is_directory {
                    self.open_file(path, window, cx);
                }
                cx.notify();
            }
            Ok(NameEditOutcome::Renamed { from, to }) => {
                self.after_rename(&from, &to, base_directory, cx);
            }
            Err(error) => {
                show_error(window, cx, failure_message, Some(format!("{error:#}")));
                self.reload_directory(base_directory, cx);
                cx.notify();
            }
        }
    }

    fn after_rename(
        &mut self,
        from: &Path,
        to: &Path,
        base_directory: &Path,
        cx: &mut Context<Self>,
    ) {
        self.rename_tabs(from, to, cx);
        self.forget_selection_under(&[from.to_path_buf()]);
        self.rename_tree_state(from, to);
        let old_parent = from
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| base_directory.to_path_buf());
        let new_parent = to
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| base_directory.to_path_buf());
        self.reload_directory(&old_parent, cx);
        if new_parent != old_parent {
            self.reload_directory(&new_parent, cx);
        }
        if base_directory != old_parent && base_directory != new_parent {
            self.reload_directory(base_directory, cx);
        }
        self.reveal_in_tree(to, cx);
        self.select_path(to, cx);
        self.sync_disk_watch(cx);
        cx.notify();
    }

    fn taken_name_error(&mut self, relative: &Path, cx: &mut Context<Self>) {
        self.files.actions.validation = ValidationState::Error(format!(
            "File or directory '{}' already exists at location. Please choose a different name.",
            relative.display()
        ));
        cx.notify();
    }

    fn finish_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files.actions.name_edit = None;
        self.files.actions.validation = ValidationState::None;
        self.files.tree.tree_rows = None;
        let name_focused = self
            .files
            .actions
            .name_editor
            .focus_handle(cx)
            .is_focused(window);
        if name_focused {
            window.focus(&self.files.tree.focus_handle, cx);
        }
        cx.notify();
    }

    fn confirm_name_edit_on_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.files.actions.name_edit.clone() else {
            return;
        };
        let filename = self.files.actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if matches!(validation, ValidationState::Error(_)) || resolve_edit_name(&filename).is_none()
        {
            self.cancel_name_edit(window, cx);
            return;
        }
        self.confirm_name_edit(window, cx);
        if self.files.actions.name_edit.is_some() {
            self.cancel_name_edit(window, cx);
        }
    }

    fn rename_tree_state(&mut self, from: &Path, to: &Path) {
        let moved = |path: &Path| -> Option<PathBuf> {
            let suffix = path.strip_prefix(from).ok()?;
            if suffix.as_os_str().is_empty() {
                Some(to.to_path_buf())
            } else {
                Some(to.join(suffix))
            }
        };
        self.rename_expanded(&moved);
        self.rename_listings(&moved);
    }

    fn rename_expanded(&mut self, moved: &impl Fn(&Path) -> Option<PathBuf>) {
        let old_expanded = self
            .files
            .tree
            .expanded
            .iter()
            .filter(|path| moved(path.as_path()).is_some())
            .cloned()
            .collect::<Vec<_>>();
        let new_expanded = old_expanded
            .iter()
            .filter_map(|path| moved(path.as_path()))
            .collect::<Vec<_>>();
        for path in old_expanded {
            self.files.tree.expanded.remove(&path);
        }
        self.files.tree.expanded.extend(new_expanded);
    }

    fn rename_listings(&mut self, moved: &impl Fn(&Path) -> Option<PathBuf>) {
        let old_listings = self
            .files
            .tree
            .listings
            .keys()
            .filter(|path| moved(path.as_path()).is_some())
            .cloned()
            .collect::<Vec<_>>();
        for old in old_listings {
            if let Some(mut listing) = self.files.tree.listings.remove(&old)
                && let Some(new) = moved(&old)
            {
                if let Listing::Loaded(entries) = &mut listing {
                    for entry in entries {
                        if let Some(path) = moved(&entry.path) {
                            entry.path = path;
                        }
                    }
                }
                self.files.tree.listings.insert(new, listing);
            }
        }
    }

    fn cancel_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.files.actions.name_edit.is_none() {
            return;
        }
        self.finish_name_edit(window, cx);
    }

    fn is_same_target(&self, edit: &NameEdit, target: &Path) -> bool {
        edit.replaces.as_ref().is_some_and(|replaces| {
            replaces == target || self.is_case_only_change(replaces, target)
        })
    }

    fn is_case_only_change(&self, old: &Path, new: &Path) -> bool {
        old != new
            && !self.session.fs.is_path_case_sensitive(new)
            && same_path_ignoring_case(old, new)
    }

    fn is_directory_in_listings(&self, path: &Path) -> bool {
        self.files
            .tree
            .listings
            .values()
            .any(|listing| match listing {
                Listing::Loaded(entries) => entries
                    .iter()
                    .any(|entry| entry.path == path && entry.is_dir),
                Listing::Loading | Listing::Failed(_) => false,
            })
    }

    fn rename_tabs(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let changes = self.tab_renames(from, to);
        self.apply_tab_renames(changes, cx);
    }

    fn tab_renames(
        &self,
        from: &Path,
        to: &Path,
    ) -> Vec<(usize, PathBuf, PathBuf, Option<Entity<Buffer>>)> {
        let mut changes = Vec::new();
        for index in 0..self.open_tabs.tabs.len() {
            let Some(tab) = self.open_tabs.tabs.get(index) else {
                continue;
            };
            let old_path = tab.path.clone();
            let Ok(suffix) = old_path.strip_prefix(from) else {
                continue;
            };
            let new_path = if suffix.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(suffix)
            };
            if new_path == old_path {
                continue;
            }
            let buffer = match &tab.content {
                FileContent::Loaded { text_diff, .. } => Some(text_diff.buffer.clone()),
                FileContent::Loading
                | FileContent::Image(_)
                | FileContent::Video(_)
                | FileContent::Failed(_) => None,
            };
            changes.push((index, old_path, new_path, buffer));
        }
        changes
    }

    fn apply_tab_renames(
        &mut self,
        changes: Vec<(usize, PathBuf, PathBuf, Option<Entity<Buffer>>)>,
        cx: &mut Context<Self>,
    ) {
        for (index, old_path, new_path, buffer) in changes {
            if let Some(tab) = self.open_tabs.tabs.get_mut(index) {
                tab.path = new_path.clone();
            }
            if old_path.extension() != new_path.extension()
                && let Some(buffer) = buffer
            {
                self.color(buffer, new_path.clone(), cx).detach();
            }
            self.open_tabs.rename_shown(old_path.as_path(), &new_path);
        }
    }

    fn close_tabs_under(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let to_close = self
            .open_tabs
            .tabs
            .iter()
            .map(|tab| tab.path.clone())
            .filter(|tab_path| tab_path.as_path() == path || tab_path.starts_with(path))
            .collect::<Vec<_>>();
        for tab_path in to_close {
            self.close_file(&tab_path, window, cx);
        }
    }
}
