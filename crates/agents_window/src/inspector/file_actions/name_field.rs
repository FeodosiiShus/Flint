use super::helpers::{
    NameEditTarget, case_only_change, name_edit_selection_end, resolve_edit_name,
    resolve_name_target,
};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::inspector) enum ValidationState {
    None,
    Error(String),
    Warning(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NameEdit {
    pub(in crate::inspector) directory: PathBuf,
    pub(in crate::inspector) replaces: Option<PathBuf>,
    pub(in crate::inspector) is_directory: bool,
}

pub(super) struct NameEditRequest {
    pub(super) edit: NameEdit,
    pub(super) selection: Option<Range<usize>>,
}

/// What confirming the name field came to.
pub(in crate::inspector) enum ConfirmedNameEdit {
    Ready(super::helpers::ReadyNameEdit),
    Cancelled,
    Rejected,
}

/// What leaving the field came to.
pub(in crate::inspector) enum BlurOutcome {
    Ready(super::helpers::ReadyNameEdit),
    Cancel,
    Nothing,
}

/// The field in which a file or folder name is typed: its editor, the edit in
/// progress and whether the typed name is usable.
pub(super) struct NameField {
    edit: Option<NameEdit>,
    editor: Entity<Editor>,
    validation: ValidationState,
    _subscription: Subscription,
}

impl NameField {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        let editor = cx.new(|cx| Editor::single_line(window, cx));
        let subscription = cx.subscribe_in(
            &editor,
            window,
            |this: &mut Inspector, _, event: &EditorEvent, window, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    let fs = this.disk_sync.fs.clone();
                    this.file_actions.validate_name_edit(fs.as_ref(), cx);
                }
                if matches!(event, EditorEvent::Blurred) && window.is_window_active() {
                    let fs = this.disk_sync.fs.clone();
                    match this.file_actions.confirm_name_edit_on_blur(fs.as_ref(), cx) {
                        BlurOutcome::Ready(ready) => {
                            super::follow_ups::spawn_name_edit(this, ready, window, cx);
                        }
                        BlurOutcome::Cancel => {
                            let mut parts = ActionParts {
                                tree: &mut this.file_tree,
                                fs: this.disk_sync.fs.clone(),
                                root: this.directory.clone(),
                                changes: this.changes.clone(),
                            };
                            this.file_actions.cancel_name_edit(&mut parts, window, cx);
                        }
                        BlurOutcome::Nothing => {}
                    }
                }
            },
        );
        Self {
            edit: None,
            editor,
            validation: ValidationState::None,
            _subscription: subscription,
        }
    }

    pub(super) fn edit(&self) -> Option<&NameEdit> {
        self.edit.as_ref()
    }

    pub(super) fn is_editing(&self) -> bool {
        self.edit.is_some()
    }

    pub(super) fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub(super) fn validation(&self) -> &ValidationState {
        &self.validation
    }

    pub(super) fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text(cx)
    }

    pub(super) fn begin(
        &mut self,
        request: NameEditRequest,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let NameEditRequest { edit, selection } = request;
        let name = edit
            .replaces
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let selection_end =
            name_edit_selection_end(edit.replaces.is_none(), edit.is_directory, &name);
        let selection = selection.unwrap_or(0..selection_end);
        self.editor.update(cx, |editor, cx| {
            editor.set_text(name, window, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([
                    MultiBufferOffset(selection.start)..MultiBufferOffset(selection.end)
                ]);
            });
        });
        self.edit = Some(edit);
        self.validation = ValidationState::None;
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Inspector>) {
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// Ends the edit without running it, and gives the focus back to the tree.
    pub(super) fn finish(
        &mut self,
        tree: &mut FileTree,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.edit = None;
        self.validation = ValidationState::None;
        tree.display.invalidate_rows();
        if self.editor.focus_handle(cx).is_focused(window) {
            window.focus(&tree.focus_handle, cx);
        }
        cx.notify();
    }

    pub(super) fn validate(&mut self, fs: &dyn Fs, cx: &mut Context<Inspector>) {
        let Some(edit) = self.edit.clone() else {
            return;
        };
        let filename = self.text(cx);
        let validation = self.validation_for(fs, &edit, &filename);
        if validation != self.validation {
            self.validation = validation;
            cx.notify();
        }
    }

    pub(super) fn validation_for(
        &self,
        fs: &dyn Fs,
        edit: &NameEdit,
        filename: &str,
    ) -> ValidationState {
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
        if fs.path_exists(&target) && !self.is_same_target(fs, edit, &target) {
            return ValidationState::Error(format!(
                "File or directory '{}' already exists at location. Please choose a different name.",
                relative.as_unix_str()
            ));
        }
        ValidationState::None
    }

    fn is_same_target(&self, fs: &dyn Fs, edit: &NameEdit, target: &Path) -> bool {
        edit.replaces
            .as_ref()
            .is_some_and(|replaces| replaces == target || case_only_change(fs, replaces, target))
    }

    /// Validates the typed name and resolves it to the edit to run when it is
    /// usable. Ending the field is the caller's step.
    pub(super) fn confirm(
        &mut self,
        fs: &dyn Fs,
        cx: &mut Context<Inspector>,
    ) -> ConfirmedNameEdit {
        let Some(edit) = self.edit.clone() else {
            return ConfirmedNameEdit::Cancelled;
        };
        let filename = self.text(cx);
        let validation = self.validation_for(fs, &edit, &filename);
        if validation != self.validation {
            self.validation = validation;
            cx.notify();
        }
        if matches!(self.validation, ValidationState::Error(_)) {
            return ConfirmedNameEdit::Rejected;
        }
        match resolve_name_target(fs, &edit, &filename) {
            NameEditTarget::Ready(ready) => ConfirmedNameEdit::Ready(ready),
            NameEditTarget::Cancel => ConfirmedNameEdit::Cancelled,
            NameEditTarget::Taken(relative) => {
                self.validation = ValidationState::Error(format!(
                    "File or directory '{}' already exists at location. Please choose a different name.",
                    relative.display()
                ));
                cx.notify();
                ConfirmedNameEdit::Rejected
            }
            NameEditTarget::Unresolvable => {
                self.validation = ValidationState::Warning(
                    "File or directory name contains leading or trailing whitespace.".to_string(),
                );
                cx.notify();
                ConfirmedNameEdit::Rejected
            }
        }
    }

    pub(super) fn confirm_on_blur(
        &mut self,
        fs: &dyn Fs,
        cx: &mut Context<Inspector>,
    ) -> BlurOutcome {
        let Some(edit) = self.edit.clone() else {
            return BlurOutcome::Nothing;
        };
        let filename = self.text(cx);
        let validation = self.validation_for(fs, &edit, &filename);
        if matches!(validation, ValidationState::Error(_)) || resolve_edit_name(&filename).is_none()
        {
            return BlurOutcome::Cancel;
        }
        match self.confirm(fs, cx) {
            ConfirmedNameEdit::Ready(ready) => BlurOutcome::Ready(ready),
            ConfirmedNameEdit::Cancelled | ConfirmedNameEdit::Rejected => BlurOutcome::Cancel,
        }
    }
}
