use super::*;
use crate::text_style::{AgentText, text_field};
use editor::{EditorEvent, MultiBufferOffset};
use fs::copy_recursive;
use gpui::ScrollStrategy;
use util::{paths::PathStyle, rel_path::RelPath};

use super::file_tree::TreeRow;

pub(super) mod helpers;
mod menus;
use helpers::{
    NameEditTarget, case_only_change, disjoint_paths, duplicate_one, name_edit_selection_end,
    partition_existing_paths, refuse_unsaved_changes, resolve_edit_name, resolve_name_target,
    show_error, spawn_name_edit, spawn_trash_confirmation,
};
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

pub(super) struct NameEditRequest {
    pub(super) edit: NameEdit,
    pub(super) selection: Option<Range<usize>>,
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
        self.begin_name_edit(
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
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_name_edit(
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
        self.begin_name_edit(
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

    pub(super) fn trash_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (vanished, paths) = partition_existing_paths(self.fs.as_ref(), paths);
        if !vanished.is_empty() {
            self.file_tree.selection.forget_under(&vanished);
            if self.file_tree.filter.remove_paths(&vanished) {
                self.file_tree.display.invalidate_rows();
            }
            cx.notify();
        }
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
        spawn_trash_confirmation(self, window, cx, paths);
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
                        super::file_tree::reload_directory(this, parent, cx);
                    }
                }
                if let Some((_, last)) = created.last() {
                    let __edit = this.name_edit().cloned();
                    let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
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
        request: NameEditRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NameEditRequest { edit, selection } = request;
        let NameEdit {
            directory,
            replaces,
            is_directory,
        } = edit;
        let name = replaces
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let selection_end = name_edit_selection_end(replaces.is_none(), is_directory, &name);
        let selection = selection.unwrap_or(0..selection_end);
        let searching = self.file_tree.filter.has_query()
            || !self.file_tree.filter.editor.read(cx).text(cx).is_empty();
        if searching {
            self.file_tree.filter.editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.file_tree.set_filter(
                String::new(),
                self.file_tree
                    .search_context_for(self.fs.clone(), self.directory.clone()),
                cx,
            );
        }
        for ancestor in
            super::file_tree::folder_listings::ancestors_to_expand(&self.directory, &directory)
        {
            self.file_tree.listings.expand(&ancestor);
            self.file_tree.listings.load(self.fs.clone(), ancestor, cx);
        }
        let reloads = replaces.is_none();
        let edit_directory = directory.clone();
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
        self.file_tree.display.invalidate_rows();
        if reloads {
            super::file_tree::reload_directory(self, &edit_directory, cx);
        }
        let shows_name_edit = self
            .file_tree
            .tree_rows(&self.changes.clone(), self.name_edit().cloned().as_ref())
            .iter()
            .any(|row| matches!(row, TreeRow::NameEdit { .. }));
        if self
            .file_tree
            .settings
            .clear_changed_only_unless(shows_name_edit)
        {
            self.file_tree.display.invalidate_rows();
        }
        let __edit = self.name_edit().cloned();
        let rows = self.file_tree.tree_rows(&self.changes, __edit.as_ref());
        if let Some(index) = rows
            .iter()
            .position(|row| matches!(row, TreeRow::NameEdit { .. }))
        {
            self.file_tree
                .display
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
        if let Some(message) = PathStyle::local().entry_name_error(filename) {
            return ValidationState::Error(message.to_string());
        }
        let Ok(relative) = RelPath::from_unix_str(filename) else {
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
        match resolve_name_target(self.fs.as_ref(), &edit, &filename) {
            NameEditTarget::Ready(ready) => spawn_name_edit(self, window, cx, ready),
            NameEditTarget::Cancel => self.cancel_name_edit(window, cx),
            NameEditTarget::Taken(relative) => self.taken_name_error(&relative, cx),
            NameEditTarget::Unresolvable => {
                self.file_actions.validation = ValidationState::Warning(
                    "File or directory name contains leading or trailing whitespace.".to_string(),
                );
                cx.notify();
            }
        }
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
        self.file_tree.display.invalidate_rows();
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
        self.file_tree.listings.rename_paths(&moved);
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
        case_only_change(self.fs.as_ref(), old, new)
    }

    fn is_directory_in_listings(&self, path: &Path) -> bool {
        self.file_tree.listings.contains_directory_entry(path)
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
