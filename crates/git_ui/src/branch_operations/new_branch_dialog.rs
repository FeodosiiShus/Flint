use std::rc::Rc;

use editor::{Editor, EditorEvent, MultiBufferOffset};
use futures::channel::oneshot;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, SharedString,
    Subscription, Window,
};
use menu::{Cancel, Confirm, SelectNext, SelectPrevious};
use ui::{
    Button, ButtonSize, ButtonStyle, Checkbox, DIALOG_METRICS, DialogWidth, Modal, ModalFooter,
    ModalHeader, prelude::*,
};
use ui_input::InputField;
use workspace::ModalView;

use crate::branch_operations::BranchContext;
pub use crate::branch_operations::branch_name::{
    BranchNameProblem, ExistingBranches, clean_up_branch_name_on_apply,
    clean_up_branch_name_on_typing, initial_branch_name, validate_branch_name,
};
use crate::branch_operations::input_helpers::input_field_editor;
use crate::branch_operations::ref_suggestions::{
    HighlightMove, MAX_SUGGESTIONS, RefSuggestion, branch_name_candidates, highlighted_suggestion,
    move_highlight, render_suggestion_list, suggest, suggestion_for_tab,
};

const BRANCH_NAME_LABEL: &str = "Branch Name:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewBranchRequest {
    pub name: String,
    pub checkout: bool,
    pub overwrite: bool,
}

#[derive(Clone, Debug)]
pub struct NewBranchDialogOptions {
    pub title: SharedString,
    pub confirm_label: SharedString,
    pub initial_name: String,
    pub show_checkout_option: bool,
}

pub(crate) fn branch_name_input(
    initial_name: &str,
    window: &mut Window,
    cx: &mut Context<InputField>,
) -> InputField {
    let field = InputField::new(window, cx, "").label(BRANCH_NAME_LABEL);
    field.set_text(initial_name, window, cx);
    field.editor().select_all(window, cx);
    field
}

pub(crate) fn clean_up_typed_name_in_editor(
    editor: &mut Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let typed = editor.text(cx);
    let caret = editor
        .selections
        .newest::<MultiBufferOffset>(&editor.display_snapshot(cx))
        .head()
        .0;
    let (cleaned, caret) =
        crate::branch_operations::branch_name::clean_up_branch_name_on_typing_with_caret(
            &typed, caret,
        );
    if cleaned == typed {
        return;
    }
    let caret = MultiBufferOffset(caret);
    editor.set_text(cleaned, window, cx);
    editor.change_selections(Default::default(), window, cx, |selections| {
        selections.select_ranges([caret..caret]);
    });
}

pub fn open(
    context: &BranchContext,
    options: NewBranchDialogOptions,
    on_submit: impl Fn(NewBranchRequest, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>)
    + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let existing = ExistingBranches::new(&context.repository.read(cx).branch_list);
    context.open_modal(window, cx, move |window, cx| {
        NewBranchDialog::new(options, existing, on_submit, window, cx)
    });
}

type SubmitHandler =
    Rc<dyn Fn(NewBranchRequest, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>)>;

struct NewBranchDialog {
    title: SharedString,
    confirm_label: SharedString,
    show_checkout_option: bool,
    existing: ExistingBranches,
    input: Entity<InputField>,
    editor: Entity<Editor>,
    checkout: bool,
    overwrite: bool,
    on_submit: SubmitHandler,
    candidates: Vec<String>,
    suggestions: Vec<RefSuggestion>,
    highlighted: Option<usize>,
    suppressed_text: Option<String>,
    working: bool,
    git_error: Option<SharedString>,
    _editor_subscription: Subscription,
}

impl NewBranchDialog {
    fn new(
        options: NewBranchDialogOptions,
        existing: ExistingBranches,
        on_submit: impl Fn(NewBranchRequest, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>)
        + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| branch_name_input(&options.initial_name, window, cx));
        let editor = input_field_editor(input.read(cx));
        let editor_subscription = cx.subscribe_in(
            &editor,
            window,
            |this, editor, event: &EditorEvent, window, cx| {
                if let EditorEvent::BufferEdited = event {
                    this.git_error = None;
                    this.clean_up_typed_name(editor, window, cx);
                    this.refresh_suggestions(cx);
                    this.refresh_error(cx);
                    cx.notify();
                }
            },
        );
        let candidates = branch_name_candidates(existing.local.iter().map(String::as_str));
        let suppressed_text = Some(clean_up_branch_name_on_typing(&options.initial_name));
        let mut dialog = Self {
            title: options.title,
            confirm_label: options.confirm_label,
            show_checkout_option: options.show_checkout_option,
            existing,
            input,
            editor,
            checkout: true,
            overwrite: false,
            on_submit: Rc::new(on_submit),
            candidates,
            suggestions: Vec::new(),
            highlighted: None,
            suppressed_text,
            working: false,
            git_error: None,
            _editor_subscription: editor_subscription,
        };
        dialog.refresh_error(cx);
        dialog
    }

    fn clean_up_typed_name(
        &mut self,
        editor: &Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |editor, cx| {
            clean_up_typed_name_in_editor(editor, window, cx)
        });
    }

    fn refresh_suggestions(&mut self, cx: &App) {
        let text = self.input.read(cx).text(cx);
        self.suggestions = if self.suppressed_text.as_deref() == Some(text.as_str()) {
            Vec::new()
        } else {
            suggest(&text, &self.candidates, MAX_SUGGESTIONS)
        };
        self.highlighted = None;
    }

    fn refresh_error(&mut self, cx: &mut Context<Self>) {
        let name = self.applied_name(cx);
        let message = self
            .problem(cx)
            .filter(|problem| !matches!(problem, BranchNameProblem::Empty))
            .map(|problem| SharedString::from(problem.message(&name)))
            .or_else(|| self.git_error.clone());
        self.input
            .update(cx, |input, cx| input.set_error(message, cx));
    }

    fn accept_suggestion(
        &mut self,
        suggestion: RefSuggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !suggestion.is_directory() {
            self.suppressed_text = Some(suggestion.text.clone());
        }
        self.suggestions.clear();
        self.highlighted = None;
        let editor = self.input.read(cx).editor().clone();
        editor.set_text(&suggestion.text, window, cx);
        editor.move_selection_to_end(window, cx);
        window.focus(&self.input.focus_handle(cx), cx);
        self.refresh_error(cx);
        cx.notify();
    }

    fn accept_suggestion_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(suggestion) = self.suggestions.get(index).cloned() {
            self.accept_suggestion(suggestion, window, cx);
        }
    }

    fn move_suggestion_highlight(&mut self, direction: HighlightMove, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            cx.propagate();
            return;
        }
        self.highlighted = move_highlight(self.highlighted, self.suggestions.len(), direction);
        cx.notify();
    }

    fn select_next_suggestion(
        &mut self,
        _: &SelectNext,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_suggestion_highlight(HighlightMove::Next, cx);
    }

    fn select_previous_suggestion(
        &mut self,
        _: &SelectPrevious,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_suggestion_highlight(HighlightMove::Previous, cx);
    }

    fn accept_first_suggestion(
        &mut self,
        _: &editor::actions::Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(suggestion) = suggestion_for_tab(&self.suggestions, self.highlighted).cloned()
        else {
            cx.propagate();
            return;
        };
        self.accept_suggestion(suggestion, window, cx);
    }

    fn applied_name(&self, cx: &App) -> String {
        clean_up_branch_name_on_apply(&self.editor.read(cx).text(cx))
    }

    fn effective_overwrite(&self, name: &str) -> bool {
        self.overwrite && self.existing.has_local(name)
    }

    fn problem(&self, cx: &App) -> Option<BranchNameProblem> {
        let name = self.applied_name(cx);
        let overwrite = self.effective_overwrite(&name);
        validate_branch_name(&name, &self.existing, overwrite)
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        if let Some(suggestion) =
            highlighted_suggestion(&self.suggestions, self.highlighted).cloned()
        {
            self.accept_suggestion(suggestion, window, cx);
            return;
        }
        self.submit(window, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working || self.problem(cx).is_some() {
            return;
        }
        let name = self.applied_name(cx);
        let request = NewBranchRequest {
            overwrite: self.effective_overwrite(&name),
            checkout: self.checkout || !self.show_checkout_option,
            name,
        };
        let on_submit = self.on_submit.clone();
        self.working = true;
        self.git_error = None;
        self.input.update(cx, |input, cx| {
            input.set_error(None::<SharedString>, cx);
            input.set_disabled(true, cx);
        });
        let (sender, receiver) = oneshot::channel();
        {
            let app: &mut App = cx;
            on_submit(request, window, app, sender);
        }
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("The git operation was cancelled")));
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
}

impl EventEmitter<DismissEvent> for NewBranchDialog {}

impl ModalView for NewBranchDialog {}

impl Focusable for NewBranchDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for NewBranchDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.applied_name(cx);
        let problem = self.problem(cx);
        let overwrite_available = self.existing.has_local(&name);
        let can_confirm = !self.working && problem.is_none();
        let suggestion_list = (!self.suggestions.is_empty()).then(|| {
            render_suggestion_list(
                &self.suggestions,
                self.highlighted,
                "new-branch-suggestions",
                Self::accept_suggestion_at,
                cx,
            )
        });

        v_flex()
            .key_context("NewBranchDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::select_next_suggestion))
            .on_action(cx.listener(Self::select_previous_suggestion))
            .on_action(cx.listener(Self::accept_first_suggestion))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("new-branch-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(self.title.clone())
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(self.input.clone())
                            .children(suggestion_list)
                            .child(
                                h_flex()
                                    .flex_none()
                                    .gap(px(20.))
                                    .items_center()
                                    .when(self.show_checkout_option, |this| {
                                        this.child(
                                            h_flex()
                                                .debug_selector(|| "NEW_BRANCH_CHECKOUT".into())
                                                .h(px(28.))
                                                .items_center()
                                                .child(
                                                    Checkbox::new(
                                                        "new-branch-checkout",
                                                        self.checkout.into(),
                                                    )
                                                    .label("Checkout branch")
                                                    .disabled(self.working)
                                                    .on_click(cx.listener(
                                                        |this, state: &ToggleState, _, cx| {
                                                            this.checkout = state.selected();
                                                            cx.notify();
                                                        },
                                                    )),
                                                ),
                                        )
                                    })
                                    .child(
                                        h_flex()
                                            .debug_selector(|| "NEW_BRANCH_OVERWRITE".into())
                                            .h(px(28.))
                                            .items_center()
                                            .child(
                                                Checkbox::new(
                                                    "new-branch-overwrite",
                                                    (self.overwrite && overwrite_available).into(),
                                                )
                                                .label("Overwrite existing branch")
                                                .disabled(!overwrite_available || self.working)
                                                .on_click(cx.listener(
                                                    |this, state: &ToggleState, _, cx| {
                                                        this.overwrite = state.selected();
                                                        this.refresh_error(cx);
                                                        cx.notify();
                                                    },
                                                )),
                                            ),
                                    ),
                            ),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("new-branch-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            )
                            .end_button(
                                Button::new("new-branch-confirm", self.confirm_label.clone())
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .disabled(!can_confirm)
                                    .loading(self.working)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch_operations::branch_name::ExistingBranches;
    use gpui::{TestAppContext, VisualTestContext};
    use settings::SettingsStore;

    fn existing(local: &[&str], remote: &[&str]) -> ExistingBranches {
        ExistingBranches {
            local: local.iter().map(|name| name.to_string()).collect(),
            remote: remote.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });
    }

    fn open_dialog<'a>(
        cx: &'a mut TestAppContext,
        initial_name: &str,
    ) -> (Entity<NewBranchDialog>, &'a mut VisualTestContext) {
        init_test(cx);
        let options = NewBranchDialogOptions {
            title: SharedString::new_static("Create New Branch"),
            confirm_label: SharedString::new_static("Create"),
            initial_name: initial_name.to_string(),
            show_checkout_option: true,
        };
        cx.add_window_view(|window, cx| {
            NewBranchDialog::new(
                options,
                existing(&["main"], &[]),
                |_, _, _, _| {},
                window,
                cx,
            )
        })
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
    fn typing_at_before_a_brace_drops_both_and_keeps_the_caret_in_the_text(
        cx: &mut TestAppContext,
    ) {
        // Typing `@` before an existing `{` makes the cleanup drop the `@{` pair. The caret
        // stays after `a`; it must not end up past the end of the cleaned text or inside a
        // multi-byte character.
        let cases: [(&str, &str, usize); 4] = [
            ("a{", "a", 1),
            ("a{b", "ab", 1),
            ("a{\u{446}", "a\u{446}", 1),
            ("a{\u{1f600}", "a\u{1f600}", 1),
        ];
        for (initial, expected_text, expected_caret) in cases {
            let (dialog, cx) = open_dialog(cx, initial);
            let editor = dialog.read_with(cx, |dialog, _| dialog.editor.clone());
            editor.update_in(cx, |editor, window, cx| {
                editor.change_selections(Default::default(), window, cx, |selections| {
                    selections.select_ranges([MultiBufferOffset(1)..MultiBufferOffset(1)]);
                });
                editor.insert("@", window, cx);
            });
            cx.run_until_parked();
            assert_eq!(
                text_and_caret(&editor, cx),
                (expected_text.to_string(), expected_caret),
                "typing @ in {initial:?}"
            );
        }
    }

    #[gpui::test]
    fn cleaning_up_a_name_typed_in_the_middle_keeps_the_caret_there(cx: &mut TestAppContext) {
        let (dialog, cx) = open_dialog(cx, "featurex");
        let editor = dialog.read_with(cx, |dialog, _| dialog.editor.clone());
        editor.update_in(cx, |editor, window, cx| {
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([MultiBufferOffset(7)..MultiBufferOffset(7)]);
            });
            editor.insert(" ", window, cx);
        });
        cx.run_until_parked();
        assert_eq!(text_and_caret(&editor, cx), ("feature-x".to_string(), 8));
    }

    #[gpui::test]
    fn branch_name_editors_start_with_the_whole_name_selected(cx: &mut TestAppContext) {
        let (dialog, cx) = open_dialog(cx, "feature");
        let editor = dialog.read_with(cx, |dialog, _| dialog.editor.clone());
        editor.update_in(cx, |editor, window, cx| editor.insert("topic", window, cx));
        assert_eq!(text_and_caret(&editor, cx), ("topic".to_string(), 5));
    }

    #[gpui::test]
    fn the_branch_name_label_sits_over_the_field_with_the_options_in_one_row_below(
        cx: &mut TestAppContext,
    ) {
        let (_dialog, cx) = open_dialog(cx, "feature");
        cx.run_until_parked();
        let label = cx
            .debug_bounds("INPUT_FIELD_LABEL")
            .expect("the label is painted");
        let field = cx
            .debug_bounds("INPUT_FIELD")
            .expect("the field is painted");
        let checkout = cx
            .debug_bounds("NEW_BRANCH_CHECKOUT")
            .expect("the checkout option is painted");
        let overwrite = cx
            .debug_bounds("NEW_BRANCH_OVERWRITE")
            .expect("the overwrite option is painted");

        assert!(
            f32::from(label.left() - field.left()).abs() < 0.5,
            "the label starts above the field: {label:?} vs {field:?}"
        );
        assert!(label.bottom() <= field.top(), "{label:?} vs {field:?}");
        assert!(checkout.top() >= field.bottom());
        assert_eq!(
            checkout.top(),
            overwrite.top(),
            "both options share one row"
        );
        assert!(checkout.right() <= overwrite.left());
        assert!(
            f32::from(checkout.left() - field.left()).abs() < 0.5,
            "the options start under the field: {checkout:?} vs {field:?}"
        );
    }

    #[gpui::test]
    fn an_empty_branch_name_shows_no_error(cx: &mut TestAppContext) {
        let (_empty, cx) = open_dialog(cx, "");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("INPUT_FIELD_ERROR"), None);
    }

    #[gpui::test]
    fn a_taken_branch_name_shows_the_error_below_the_field(cx: &mut TestAppContext) {
        let (_taken, cx) = open_dialog(cx, "main");
        cx.run_until_parked();
        let field = cx
            .debug_bounds("INPUT_FIELD")
            .expect("the field is painted");
        let error = cx
            .debug_bounds("INPUT_FIELD_ERROR")
            .expect("the error is painted");
        assert!(error.top() >= field.bottom(), "{error:?} vs {field:?}");
    }

    #[gpui::test]
    fn the_checkboxes_stay_inside_the_dialog_in_a_narrow_window(cx: &mut TestAppContext) {
        let (_, cx) = open_dialog(cx, "feature");
        cx.simulate_resize(gpui::size(px(460.), px(560.)));
        cx.run_until_parked();
        let dialog = cx
            .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
            .expect("the dialog is painted");
        for name in ["NEW_BRANCH_CHECKOUT", "NEW_BRANCH_OVERWRITE"] {
            let checkbox = cx.debug_bounds(name).expect("the checkbox is painted");
            assert!(
                checkbox.right() <= dialog.right() - DIALOG_METRICS.padding_x,
                "{name} ends at {:?}, the dialog at {:?}",
                checkbox.right(),
                dialog.right()
            );
        }
    }
}

#[cfg(test)]
mod working_tests;
