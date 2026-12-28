use editor::{Editor, EditorEvent};
use futures::channel::oneshot;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render,
    SharedString, Subscription, Window,
};
use menu::{Cancel, Confirm};
use ui::{
    Button, ButtonSize, ButtonStyle, Checkbox, DIALOG_METRICS, DialogWidth, Modal, ModalFooter,
    ModalHeader, prelude::*,
};
use ui_input::InputField;
use workspace::ModalView;

use super::BranchContext;
use super::input_helpers::input_field_editor;
use super::manage::perform_rename_with_completion;
use super::new_branch_dialog::{
    BranchNameProblem, branch_name_input, clean_up_branch_name_on_apply,
    clean_up_typed_name_in_editor, has_lock_suffix,
};

#[derive(Debug, PartialEq, Eq)]
pub enum RenameValidation {
    Valid(String),
    Invalid(String),
}

pub fn validate_rename(
    old_name: &str,
    input: &str,
    local_branches: &[SharedString],
    remote_branches: &[SharedString],
) -> RenameValidation {
    let name = clean_up_branch_name_on_apply(input);
    if name.is_empty() {
        return RenameValidation::Invalid("Specify name for the new branch".to_string());
    }
    if name.eq_ignore_ascii_case("HEAD") {
        return RenameValidation::Invalid("HEAD is a reserved keyword".to_string());
    }
    if has_lock_suffix(&name) {
        return RenameValidation::Invalid(BranchNameProblem::LockSuffix.message(&name));
    }
    if remote_branches.iter().any(|remote| remote.as_ref() == name) {
        return RenameValidation::Invalid(format!(
            "Branch name {name} conflicts with remote branch with the same name"
        ));
    }
    let directory_prefix = format!("{name}/");
    if local_branches
        .iter()
        .any(|local| &**local != old_name && local.starts_with(&directory_prefix))
    {
        return RenameValidation::Invalid(format!(
            "Branch name {name} conflicts with local branch directory with the same name"
        ));
    }
    if let Some(branch) = name
        .match_indices('/')
        .map(|(index, _)| &name[..index])
        .find(|ancestor| {
            *ancestor != old_name
                && local_branches
                    .iter()
                    .any(|local| local.as_ref() == *ancestor)
        })
    {
        return RenameValidation::Invalid(format!(
            "Branch name {name} conflicts with local branch {branch}"
        ));
    }
    // IntelliJ validates a rename like a new branch, so the unchanged name is
    // reported as the existing branch it is.
    if name == old_name || local_branches.iter().any(|local| local.as_ref() == name) {
        return RenameValidation::Invalid(format!("Branch name {name} already exists"));
    }
    RenameValidation::Valid(name)
}

pub struct RenameBranchDialog {
    context: BranchContext,
    old_name: SharedString,
    input: Entity<InputField>,
    editor: Entity<Editor>,
    has_upstream: bool,
    unset_upstream: bool,
    local_branches: Vec<SharedString>,
    remote_branches: Vec<SharedString>,
    working: bool,
    git_error: Option<SharedString>,
    _editor_subscription: Subscription,
}

impl RenameBranchDialog {
    pub fn new(
        context: BranchContext,
        old_name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let snapshot = context.snapshot(cx);
        let has_upstream = snapshot.branch_list.iter().any(|branch| {
            !branch.is_remote() && branch.name() == &*old_name && branch.upstream.is_some()
        });
        let local_branches: Vec<SharedString> = snapshot
            .branch_list
            .iter()
            .filter(|branch| !branch.is_remote())
            .map(|branch| SharedString::from(branch.name().to_string()))
            .collect();
        let remote_branches: Vec<SharedString> = snapshot
            .branch_list
            .iter()
            .filter(|branch| branch.is_remote())
            .map(|branch| SharedString::from(branch.name().to_string()))
            .collect();

        let input = cx.new(|cx| branch_name_input(&old_name, window, cx));
        let editor = input_field_editor(input.read(cx));
        let editor_subscription = cx.subscribe_in(
            &editor,
            window,
            |this, editor, event: &EditorEvent, window, cx| {
                if !matches!(event, EditorEvent::BufferEdited) {
                    return;
                }
                this.git_error = None;
                editor.update(cx, |editor, cx| {
                    clean_up_typed_name_in_editor(editor, window, cx)
                });
                this.refresh_error(cx);
                cx.notify();
            },
        );

        let mut dialog = Self {
            context,
            old_name,
            input,
            editor,
            has_upstream,
            unset_upstream: false,
            local_branches,
            remote_branches,
            working: false,
            git_error: None,
            _editor_subscription: editor_subscription,
        };
        dialog.refresh_error(cx);
        dialog
    }

    fn refresh_error(&mut self, cx: &mut Context<Self>) {
        let raw = self.editor.read(cx).text(cx);
        let name = clean_up_branch_name_on_apply(&raw);
        let message: Option<SharedString> = match self.validation(cx) {
            RenameValidation::Invalid(message) if name != self.old_name.as_ref() => {
                Some(message.into())
            }
            RenameValidation::Invalid(_) | RenameValidation::Valid(_) => None,
        };
        let message = message.or_else(|| self.git_error.clone());
        self.input
            .update(cx, |input, cx| input.set_error(message, cx));
    }

    fn validation(&self, cx: &App) -> RenameValidation {
        validate_rename(
            &self.old_name,
            &self.editor.read(cx).text(cx),
            &self.local_branches,
            &self.remote_branches,
        )
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        match self.validation(cx) {
            RenameValidation::Valid(new_name) => {
                self.working = true;
                self.git_error = None;
                self.input.update(cx, |input, cx| {
                    input.set_error(None::<SharedString>, cx);
                    input.set_disabled(true, cx);
                });
                let (sender, receiver) = oneshot::channel();
                {
                    let app: &mut App = cx;
                    perform_rename_with_completion(
                        self.context.clone(),
                        self.old_name.clone(),
                        new_name.into(),
                        self.has_upstream && self.unset_upstream,
                        window,
                        app,
                        Some(sender),
                    );
                }
                cx.spawn(async move |this, cx| {
                    let result = receiver.await.unwrap_or_else(|_| {
                        Err(anyhow::anyhow!("The git operation was cancelled"))
                    });
                    this.update(cx, |this, cx| {
                        this.working = false;
                        match result {
                            Ok(()) => cx.emit(DismissEvent),
                            Err(error) => {
                                this.git_error = Some(format!("{error:#}").into());
                                this.input.update(cx, |input, cx| {
                                    input.set_disabled(false, cx);
                                });
                                this.refresh_error(cx);
                                cx.notify();
                            }
                        }
                    })
                    .ok();
                })
                .detach();
                cx.notify();
            }
            RenameValidation::Invalid(_) => {}
        }
    }
}

impl EventEmitter<DismissEvent> for RenameBranchDialog {}

impl ModalView for RenameBranchDialog {}

impl Focusable for RenameBranchDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for RenameBranchDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let validation = self.validation(cx);
        let can_rename = !self.working && matches!(validation, RenameValidation::Valid(_));

        v_flex()
            .key_context("RenameBranchDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("rename-branch-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(format!("Rename Branch {}", self.old_name))
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(self.input.clone())
                            .when(self.has_upstream, |this| {
                                this.child(
                                    h_flex()
                                        .debug_selector(|| "RENAME_UNSET_UPSTREAM".into())
                                        .self_start()
                                        .h(px(28.))
                                        .items_center()
                                        .child(
                                            Checkbox::new(
                                                "rename-unset-upstream",
                                                self.unset_upstream.into(),
                                            )
                                            .label("Unset upstream branch")
                                            .disabled(self.working)
                                            .on_click(
                                                cx.listener(
                                                    |this, state: &ToggleState, _window, cx| {
                                                        this.unset_upstream = state.selected();
                                                        cx.notify();
                                                    },
                                                ),
                                            ),
                                        ),
                                )
                            }),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("rename-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(DismissEvent);
                                    })),
                            )
                            .end_button(
                                Button::new("rename-confirm", "Rename")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .disabled(!can_rename)
                                    .loading(self.working)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm(&Confirm, window, cx);
                                    })),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use editor::MultiBufferOffset;
    use git::repository::{UpstreamTracking, UpstreamTrackingStatus};
    use gpui::{DismissEvent, Focusable, Modifiers, TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use settings::SettingsStore;
    use util::path;
    use workspace::MultiWorkspace;

    use super::*;

    fn names(values: &[&str]) -> Vec<SharedString> {
        values
            .iter()
            .map(|value| SharedString::from(value.to_string()))
            .collect()
    }

    async fn open_rename_dialog<'a>(
        cx: &'a mut TestAppContext,
        root: &str,
        branch: &str,
    ) -> (Entity<RenameBranchDialog>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(root, json!({ ".git": {}, "file.txt": "content" }))
            .await;
        let dot_git = Path::new(root).join(".git");
        fs.set_head_for_repo(&dot_git, &[("file.txt", "content".to_string())], "deadbeef");
        fs.insert_branches(&dot_git, &["main", branch]);
        fs.set_upstream_for_repo(
            &dot_git,
            branch,
            &format!("origin/{branch}"),
            UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 0,
                behind: 0,
            }),
        );
        let project = Project::test(fs.clone(), [Path::new(root)], cx).await;
        cx.run_until_parked();
        let repository = project
            .read_with(cx, |project, cx| project.active_repository(cx))
            .expect("the project has an active repository");
        let workspace_window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = workspace_window
            .read_with(cx, |multi_workspace, _| {
                multi_workspace.workspace().downgrade()
            })
            .expect("window is alive");
        let context = BranchContext::new(workspace, repository);
        let old_name = SharedString::from(branch.to_string());
        cx.add_window_view(|window, cx| RenameBranchDialog::new(context, old_name, window, cx))
    }

    fn text_and_caret(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> (String, usize) {
        editor.update(cx, |editor, cx| {
            let caret = editor
                .selections
                .newest::<MultiBufferOffset>(&editor.display_snapshot(cx))
                .head()
                .0;
            (editor.text(cx), caret)
        })
    }

    #[gpui::test]
    async fn the_old_name_is_selected_and_cleanup_keeps_the_caret_in_place(
        cx: &mut TestAppContext,
    ) {
        let (dialog, cx) = open_rename_dialog(cx, path!("/rename-dialog-editing"), "feature").await;
        let editor = dialog.read_with(cx, |dialog, _| dialog.editor.clone());
        editor.update_in(cx, |editor, window, cx| editor.insert("topic", window, cx));
        cx.run_until_parked();
        assert_eq!(text_and_caret(&editor, cx), ("topic".to_string(), 5));

        editor.update_in(cx, |editor, window, cx| {
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([MultiBufferOffset(2)..MultiBufferOffset(2)]);
            });
            editor.insert(" ", window, cx);
        });
        cx.run_until_parked();
        assert_eq!(text_and_caret(&editor, cx), ("to-pic".to_string(), 3));
    }

    #[gpui::test]
    async fn a_rename_that_failed_to_unset_the_upstream_after_renaming_closes_the_dialog(
        cx: &mut TestAppContext,
    ) {
        let (dialog, cx) = open_rename_dialog(cx, path!("/rename-unset-failure"), "feature").await;
        cx.run_until_parked();
        let editor = dialog.read_with(cx, |dialog, _| dialog.editor.clone());
        editor.update_in(cx, |editor, window, cx| {
            editor.insert("feature/topic", window, cx)
        });
        cx.run_until_parked();
        let unset = cx
            .debug_bounds("RENAME_UNSET_UPSTREAM")
            .expect("the unset upstream option is painted");
        cx.simulate_click(unset.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(dialog.read_with(cx, |dialog, _| dialog.unset_upstream));

        let dismissed = Rc::new(Cell::new(false));
        let _subscription = cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&dialog, move |_, _: &DismissEvent, _| dismissed.set(true))
        });
        dialog.update_in(cx, |dialog, window, cx| {
            window.focus(&dialog.focus_handle(cx), cx);
        });
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();
        assert!(
            dismissed.get(),
            "the dialog closes once the branch was renamed"
        );
    }

    #[gpui::test]
    async fn the_branch_name_label_sits_over_the_field_with_unset_upstream_below_it(
        cx: &mut TestAppContext,
    ) {
        let (_dialog, cx) = open_rename_dialog(cx, path!("/rename-dialog-layout"), "feature").await;
        cx.run_until_parked();
        let label = cx
            .debug_bounds("INPUT_FIELD_LABEL")
            .expect("the label is painted");
        let field = cx
            .debug_bounds("INPUT_FIELD")
            .expect("the field is painted");
        let unset_upstream = cx
            .debug_bounds("RENAME_UNSET_UPSTREAM")
            .expect("the unset upstream option is painted");
        assert!(
            f32::from(label.left() - field.left()).abs() < 0.5,
            "the label starts above the field: {label:?} vs {field:?}"
        );
        assert!(label.bottom() <= field.top(), "{label:?} vs {field:?}");
        assert!(unset_upstream.top() >= field.bottom());
        assert!(
            f32::from(unset_upstream.left() - field.left()).abs() < 0.5,
            "the option starts under the field: {unset_upstream:?} vs {field:?}"
        );
    }

    #[test]
    fn empty_name_asks_for_a_name() {
        assert_eq!(
            validate_rename("main", "  ", &names(&["main"]), &[]),
            RenameValidation::Invalid("Specify name for the new branch".to_string())
        );
    }

    #[test]
    fn unchanged_name_is_reported_as_the_existing_branch() {
        assert_eq!(
            validate_rename("main", "main", &names(&["main"]), &[]),
            RenameValidation::Invalid("Branch name main already exists".to_string())
        );
    }

    #[test]
    fn a_folder_ending_in_lock_is_refused() {
        assert!(matches!(
            validate_rename("main", "a.lock/b", &names(&["main"]), &[]),
            RenameValidation::Invalid(_)
        ));
    }

    #[test]
    fn head_is_reserved() {
        assert_eq!(
            validate_rename("main", "HEAD", &names(&["main"]), &[]),
            RenameValidation::Invalid("HEAD is a reserved keyword".to_string())
        );
    }

    #[test]
    fn head_is_reserved_in_any_case() {
        for name in ["head", "Head", "hEaD"] {
            assert_eq!(
                validate_rename("main", name, &names(&["main"]), &[]),
                RenameValidation::Invalid("HEAD is a reserved keyword".to_string()),
                "{name}"
            );
        }
    }

    #[test]
    fn existing_local_branch_is_rejected() {
        assert_eq!(
            validate_rename("main", "dev", &names(&["main", "dev"]), &[]),
            RenameValidation::Invalid("Branch name dev already exists".to_string())
        );
    }

    #[test]
    fn name_equal_to_a_remote_branch_is_rejected() {
        assert_eq!(
            validate_rename(
                "main",
                "origin/main",
                &names(&["main"]),
                &names(&["origin/main"])
            ),
            RenameValidation::Invalid(
                "Branch name origin/main conflicts with remote branch with the same name"
                    .to_string()
            )
        );
    }

    #[test]
    fn name_equal_to_a_local_branch_directory_is_rejected() {
        assert_eq!(
            validate_rename("main", "feature", &names(&["main", "feature/login"]), &[]),
            RenameValidation::Invalid(
                "Branch name feature conflicts with local branch directory with the same name"
                    .to_string()
            )
        );
    }

    #[test]
    fn renamed_branch_does_not_make_its_own_directory_conflict() {
        assert_eq!(
            validate_rename(
                "feature/login",
                "feature",
                &names(&["main", "feature/login"]),
                &[]
            ),
            RenameValidation::Valid("feature".to_string())
        );
    }

    #[test]
    fn sibling_of_the_renamed_branch_still_makes_the_directory_conflict() {
        assert_eq!(
            validate_rename(
                "feature/login",
                "feature",
                &names(&["feature/login", "feature/signup"]),
                &[]
            ),
            RenameValidation::Invalid(
                "Branch name feature conflicts with local branch directory with the same name"
                    .to_string()
            )
        );
    }

    #[test]
    fn fresh_name_is_valid_and_cleaned_for_apply() {
        assert_eq!(
            validate_rename("main", "release/1.0.", &names(&["main"]), &[]),
            RenameValidation::Valid("release/1.0".to_string())
        );
    }

    #[test]
    fn name_nested_under_an_existing_local_branch_is_rejected() {
        assert_eq!(
            validate_rename("main", "feature/login", &names(&["main", "feature"]), &[]),
            RenameValidation::Invalid(
                "Branch name feature/login conflicts with local branch feature".to_string()
            )
        );
    }

    #[test]
    fn renaming_a_branch_into_its_own_directory_is_allowed() {
        assert_eq!(
            validate_rename(
                "feature",
                "feature/login",
                &names(&["main", "feature"]),
                &[]
            ),
            RenameValidation::Valid("feature/login".to_string())
        );
    }
}
