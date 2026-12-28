use super::*;
use crate::text_style::{AgentText, text_field};
use editor::{EditorEvent, MultiBufferOffset};
use fs::{CopyOptions, CreateOptions, RemoveOptions, RenameOptions, copy_recursive};
use gpui::{PromptLevel, ScrollStrategy};
use util::{paths::PathStyle, rel_path::RelPath};

use super::file_tree::TreeRow;

mod menus;
pub(crate) use menus::{
    PathMenuAction, PathMenuActions, extend_path_menu, path_menu, reveal_in_file_manager,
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
        self.file_actions.name_edit.as_ref()
    }

    pub(super) fn render_name_edit(&self, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = self.file_actions.name_edit.as_ref() else {
            return gpui::Empty.into_any_element();
        };
        let filename = self.file_actions.name_editor.read(cx).text(cx);
        let icon = if edit.is_directory {
            Icon::new(IconName::Folder)
        } else if filename.is_empty() {
            Icon::new(IconName::File)
        } else {
            file_icon(Path::new(&filename), cx)
        };
        let validation = match &self.file_actions.validation {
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
                        &self.file_actions.name_editor,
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
        self.begin_name_edit(directory, None, false, None, window, cx);
    }

    pub(super) fn new_folder_at(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_name_edit(directory, None, true, None, window, cx);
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
            .unwrap_or_else(|| self.directory.clone());
        self.begin_name_edit(directory, Some(path), is_directory, None, window, cx);
    }

    pub(super) fn trash_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vanished = paths
            .iter()
            .filter(|path| !self.fs.path_exists(path))
            .cloned()
            .collect::<Vec<_>>();
        if !vanished.is_empty() {
            self.forget_selection_under(&vanished);
            self.remove_paths_from_filter(&vanished);
            cx.notify();
        }
        let existing = paths
            .into_iter()
            .filter(|path| self.fs.path_exists(path))
            .collect();
        let paths = disjoint_paths(existing);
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
        let fs = self.fs.clone();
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
                this.forget_selection_under(&trashed);
                this.remove_paths_from_filter(&trashed);
                for path in &trashed {
                    this.close_tabs_under(path, window, cx);
                    if let Some(parent) = path.parent() {
                        this.reload_directory(parent, cx);
                    }
                }
                if !trashed.is_empty() {
                    this.check_deleted_files(window, cx);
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
            })
            .ok();
        })
        .detach();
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
        let fs = self.fs.clone();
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
            .map(|path| relative_path(path, &self.directory))
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn begin_name_edit(
        &mut self,
        directory: PathBuf,
        replaces: Option<PathBuf>,
        is_directory: bool,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = replaces
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let selection_end = if replaces.is_none() {
            0
        } else if is_directory {
            name.len()
        } else {
            Path::new(&name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().len())
                .unwrap_or(name.len())
        };
        let selection = selection.unwrap_or(0..selection_end);
        let searching = !self.file_tree.filter_query.trim().is_empty()
            || !self.file_tree.filter_editor.read(cx).text(cx).is_empty();
        if searching {
            self.file_tree.filter_editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.set_filter(String::new(), cx);
        }
        let mut ancestor = directory.parent();
        while let Some(folder) = ancestor {
            if folder == self.directory || !folder.starts_with(&self.directory) {
                break;
            }
            self.file_tree.expanded.insert(folder.to_path_buf());
            self.load_directory(folder.to_path_buf(), cx);
            ancestor = folder.parent();
        }
        if replaces.is_none() {
            self.reload_directory(&directory, cx);
        }
        self.file_actions.name_editor.update(cx, |editor, cx| {
            editor.set_text(name, window, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([
                    MultiBufferOffset(selection.start)..MultiBufferOffset(selection.end)
                ]);
            });
        });
        self.file_actions.name_edit = Some(NameEdit {
            directory,
            replaces,
            is_directory,
        });
        self.file_actions.validation = ValidationState::None;
        self.file_tree.tree_rows = None;
        let shows_name_edit = self
            .tree_rows()
            .iter()
            .any(|row| matches!(row, TreeRow::NameEdit { .. }));
        if self.file_tree.changed_only && !shows_name_edit {
            self.file_tree.changed_only = false;
            self.file_tree.tree_rows = None;
        }
        let rows = self.tree_rows();
        if let Some(index) = rows
            .iter()
            .position(|row| matches!(row, TreeRow::NameEdit { .. }))
        {
            self.file_tree
                .tree_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        window.focus(&self.file_actions.name_editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn validate_name_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.file_actions.name_edit.clone() else {
            return;
        };
        let filename = self.file_actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if validation != self.file_actions.validation {
            self.file_actions.validation = validation;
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
        let stripped = strip_leading_separators(filename);
        let Ok(relative) = RelPath::from_unix_str(stripped) else {
            return ValidationState::Warning(
                "File or directory name contains leading or trailing whitespace.".to_string(),
            );
        };
        let target = edit.directory.join(relative.as_std_path());
        if self.fs.path_exists(&target) && !self.is_same_target(edit, &target) {
            return ValidationState::Error(format!(
                "File or directory '{}' already exists at location. Please choose a different name.",
                relative.as_unix_str()
            ));
        }
        ValidationState::None
    }

    fn confirm_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.file_actions.name_edit.clone() else {
            return;
        };
        let filename = self.file_actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if validation != self.file_actions.validation {
            self.file_actions.validation = validation;
            cx.notify();
        }
        if matches!(self.file_actions.validation, ValidationState::Error(_)) {
            return;
        }
        let Some((relative, ends_with_separator)) = resolve_edit_name(&filename) else {
            self.file_actions.validation = ValidationState::Warning(
                "File or directory name contains leading or trailing whitespace.".to_string(),
            );
            cx.notify();
            return;
        };
        let is_directory = edit.is_directory || (edit.replaces.is_none() && ends_with_separator);
        let target = edit.directory.join(&relative);
        if let Some(replaces) = &edit.replaces {
            if *replaces == target {
                self.cancel_name_edit(window, cx);
                return;
            }
            if self.fs.path_exists(&target) && !self.is_case_only_change(replaces, &target) {
                self.taken_name_error(&relative, cx);
                return;
            }
        } else if self.fs.path_exists(&target) {
            self.taken_name_error(&relative, cx);
            return;
        }
        let case_only = edit
            .replaces
            .as_ref()
            .is_some_and(|replaces| self.is_case_only_change(replaces, &target));
        let old_name = edit.replaces.as_deref().map(file_name).unwrap_or_default();
        let failure_message = match (&edit.replaces, is_directory) {
            (Some(_), _) => format!("Could not rename “{old_name}”"),
            (None, true) => "Could not create the folder".to_string(),
            (None, false) => "Could not create the file".to_string(),
        };
        let base_directory = edit.directory;
        let replaces = edit.replaces;
        self.finish_name_edit(window, cx);
        let fs = self.fs.clone();
        let operation = cx.background_spawn(async move {
            if let Some(from) = replaces {
                if case_only {
                    rename_case_only(fs.as_ref(), &from, &target).await?;
                } else {
                    if fs.metadata(&target).await?.is_some() {
                        anyhow::bail!("“{}” already exists.", target.display());
                    }
                    fs.rename(
                        &from,
                        &target,
                        RenameOptions {
                            overwrite: false,
                            ignore_if_exists: false,
                            create_parents: true,
                        },
                    )
                    .await?;
                }
                Ok::<_, anyhow::Error>(NameEditOutcome::Renamed { from, to: target })
            } else {
                if is_directory {
                    if fs.metadata(&target).await?.is_some() {
                        anyhow::bail!("“{}” already exists.", target.display());
                    }
                    fs.create_dir(&target).await?;
                } else {
                    if let Some(parent) = target.parent() {
                        fs.create_dir(parent).await?;
                    }
                    fs.create_file(
                        &target,
                        CreateOptions {
                            overwrite: false,
                            ignore_if_exists: false,
                        },
                    )
                    .await?;
                }
                Ok(NameEditOutcome::Created {
                    path: target,
                    is_directory,
                })
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = operation.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(NameEditOutcome::Created { path, is_directory }) => {
                    this.reload_directory(&base_directory, cx);
                    if let Some(parent) = path.parent()
                        && parent != base_directory
                    {
                        this.reload_directory(parent, cx);
                    }
                    this.reveal_in_tree(&path, cx);
                    this.select_path(&path, cx);
                    if !is_directory {
                        this.open_file(path, window, cx);
                    }
                    cx.notify();
                }
                Ok(NameEditOutcome::Renamed { from, to }) => {
                    this.rename_tabs(&from, &to, cx);
                    this.forget_selection_under(std::slice::from_ref(&from));
                    this.rename_tree_state(&from, &to);
                    let old_parent = from
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| base_directory.clone());
                    let new_parent = to
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| base_directory.clone());
                    this.reload_directory(&old_parent, cx);
                    if new_parent != old_parent {
                        this.reload_directory(&new_parent, cx);
                    }
                    if base_directory != old_parent && base_directory != new_parent {
                        this.reload_directory(&base_directory, cx);
                    }
                    this.reveal_in_tree(&to, cx);
                    this.select_path(&to, cx);
                    this.sync_disk_watch(cx);
                    cx.notify();
                }
                Err(error) => {
                    show_error(window, cx, &failure_message, Some(format!("{error:#}")));
                    this.reload_directory(&base_directory, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn taken_name_error(&mut self, relative: &Path, cx: &mut Context<Self>) {
        self.file_actions.validation = ValidationState::Error(format!(
            "File or directory '{}' already exists at location. Please choose a different name.",
            relative.display()
        ));
        cx.notify();
    }

    fn finish_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_actions.name_edit = None;
        self.file_actions.validation = ValidationState::None;
        self.file_tree.tree_rows = None;
        let name_focused = self
            .file_actions
            .name_editor
            .focus_handle(cx)
            .is_focused(window);
        if name_focused {
            window.focus(&self.file_tree.focus_handle, cx);
        }
        cx.notify();
    }

    fn confirm_name_edit_on_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.file_actions.name_edit.clone() else {
            return;
        };
        let filename = self.file_actions.name_editor.read(cx).text(cx);
        let validation = self.validation_for_name(&edit, &filename);
        if matches!(validation, ValidationState::Error(_)) || resolve_edit_name(&filename).is_none()
        {
            self.cancel_name_edit(window, cx);
            return;
        }
        self.confirm_name_edit(window, cx);
        if self.file_actions.name_edit.is_some() {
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
        let old_expanded = self
            .file_tree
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
            self.file_tree.expanded.remove(&path);
        }
        self.file_tree.expanded.extend(new_expanded);
        let old_listings = self
            .file_tree
            .listings
            .keys()
            .filter(|path| moved(path.as_path()).is_some())
            .cloned()
            .collect::<Vec<_>>();
        for old in old_listings {
            if let Some(mut listing) = self.file_tree.listings.remove(&old)
                && let Some(new) = moved(&old)
            {
                if let Listing::Loaded(entries) = &mut listing {
                    for entry in entries {
                        if let Some(path) = moved(&entry.path) {
                            entry.path = path;
                        }
                    }
                }
                self.file_tree.listings.insert(new, listing);
            }
        }
    }

    fn cancel_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_actions.name_edit.is_none() {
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
        old != new && !self.fs.is_path_case_sensitive(new) && same_path_ignoring_case(old, new)
    }

    fn is_directory_in_listings(&self, path: &Path) -> bool {
        self.file_tree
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
        let mut changes = Vec::new();
        for index in 0..self.tabs.len() {
            let old_path = self.tabs[index].path.clone();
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
            let buffer = match &self.tabs[index].content {
                FileContent::Loaded { text_diff, .. } => Some(text_diff.buffer.clone()),
                FileContent::Loading
                | FileContent::Image(_)
                | FileContent::Video(_)
                | FileContent::Failed(_) => None,
            };
            changes.push((index, old_path, new_path, buffer));
        }
        for (index, old_path, new_path, buffer) in changes {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.path = new_path.clone();
            }
            if old_path.extension() != new_path.extension()
                && let Some(buffer) = buffer
            {
                self.color(buffer, new_path.clone(), cx).detach();
            }
            if self.active_file.as_deref() == Some(old_path.as_path()) {
                self.active_file = Some(new_path.clone());
            }
            if let Some(shown) = self.shown_before.as_mut()
                && shown.as_deref() == Some(old_path.as_path())
            {
                *shown = Some(new_path);
            }
        }
    }

    fn close_tabs_under(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let to_close = self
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

fn strip_leading_separators(filename: &str) -> &str {
    match PathStyle::local() {
        PathStyle::Unix => filename.trim_start_matches('/'),
        PathStyle::Windows => filename.trim_start_matches(['/', '\\']),
    }
}

fn resolve_edit_name(filename: &str) -> Option<(PathBuf, bool)> {
    if filename.trim().is_empty() {
        return None;
    }
    let ends_with_separator = match PathStyle::local() {
        PathStyle::Unix => filename.ends_with('/'),
        PathStyle::Windows => filename.ends_with('/') || filename.ends_with('\\'),
    };
    let stripped = strip_leading_separators(filename);
    let relative = RelPath::new(Path::new(stripped), PathStyle::local()).ok()?;
    if relative.is_empty() {
        return None;
    }
    Some((PathBuf::from(relative.as_std_path()), ends_with_separator))
}

pub(super) fn same_path_ignoring_case(first: &Path, second: &Path) -> bool {
    let mut first_components = first.components();
    let mut second_components = second.components();
    loop {
        match (first_components.next(), second_components.next()) {
            (None, None) => return true,
            (Some(first), Some(second)) => {
                let first = first.as_os_str().to_string_lossy();
                let second = second.as_os_str().to_string_lossy();
                if first.to_lowercase() != second.to_lowercase() {
                    return false;
                }
            }
            (Some(_), None) | (None, Some(_)) => return false,
        }
    }
}

fn disjoint_paths(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths.dedup();
    let mut kept = Vec::new();
    for path in paths {
        if kept.iter().any(|kept: &PathBuf| path.starts_with(kept)) {
            continue;
        }
        kept.push(path);
    }
    kept
}

fn removal_detail(names: &[String], cx: &App) -> Option<String> {
    if names.len() <= 1 {
        return None;
    }
    const CUTOFF_POINT: usize = 10;
    let mut listed = names.iter().take(CUTOFF_POINT).cloned().collect::<Vec<_>>();
    let omitted = names.len().saturating_sub(CUTOFF_POINT);
    if omitted == 1 {
        listed.push(".. 1 file not shown".to_string());
    } else if omitted > 1 {
        listed.push(format!(".. {omitted} files not shown"));
    }
    Some(workspace::prompt_detail::code_block(
        "text",
        &listed.join("\n"),
        None,
        cx,
    ))
}

async fn rename_case_only(fs: &dyn Fs, from: &Path, to: &Path) -> Result<()> {
    let parent = from.parent().context("the file has no folder")?;
    let name = from.file_name().context("the file has no name")?;
    let mut index = 0usize;
    let temporary = loop {
        let candidate = parent.join(format!(".{}.flint-rename-{index}", name.to_string_lossy()));
        if !fs.path_exists(&candidate) {
            break candidate;
        }
        index += 1;
    };
    fs.rename(from, &temporary, RenameOptions::default())
        .await?;
    match fs.rename(&temporary, to, RenameOptions::default()).await {
        Ok(()) => Ok(()),
        Err(error) => {
            fs.rename(&temporary, from, RenameOptions::default())
                .await
                .log_err();
            Err(error)
        }
    }
}

async fn duplicate_one(fs: &dyn Fs, source: &Path) -> Result<PathBuf> {
    let metadata = fs
        .metadata(source)
        .await?
        .context("the file no longer exists")?;
    let target = duplicate_target(fs, source, metadata.is_dir)?;
    if let Err(error) = copy_recursive(
        fs,
        source,
        &target,
        CopyOptions {
            overwrite: false,
            ignore_if_exists: false,
        },
    )
    .await
    {
        if metadata.is_dir
            && let Err(cleanup_error) = fs
                .remove_dir(
                    &target,
                    RemoveOptions {
                        recursive: true,
                        ignore_if_not_exists: true,
                    },
                )
                .await
        {
            return Err(error.context(format!(
                "the partial copy at {} could not be removed: {cleanup_error:#}",
                target.display()
            )));
        }
        return Err(error);
    }
    Ok(target)
}

fn duplicate_target(fs: &dyn Fs, source: &Path, is_directory: bool) -> Result<PathBuf> {
    let parent = source.parent().context("the file has no folder")?;
    let file_name = source.file_name().context("the file has no name")?;
    let file_name = file_name.to_string_lossy().into_owned();
    let (stem, extension) = if is_directory {
        (file_name, None)
    } else {
        let path = Path::new(&file_name);
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_name.clone());
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned());
        (stem, extension)
    };
    let mut index = 0usize;
    loop {
        let suffix = if index == 0 {
            " copy".to_string()
        } else {
            format!(" copy {index}")
        };
        let name = match &extension {
            Some(extension) => format!("{stem}{suffix}.{extension}"),
            None => format!("{stem}{suffix}"),
        };
        let candidate = parent.join(name);
        if !fs.path_exists(&candidate) {
            return Ok(candidate);
        }
        index += 1;
    }
}

fn refuse_unsaved_changes(path: &Path, action: &str, window: &mut Window, cx: &mut App) {
    let name = file_name(path);
    let message = format!("“{name}” has unsaved changes in the editor");
    let detail = format!("Save or discard the changes before {action}.");
    show_error(window, cx, &message, Some(detail));
}

fn show_error(window: &mut Window, cx: &mut App, message: &str, detail: Option<String>) {
    drop(window.prompt(
        PromptLevel::Warning,
        message,
        detail.as_deref(),
        &["OK"],
        cx,
    ));
}
