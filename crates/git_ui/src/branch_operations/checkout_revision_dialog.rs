use std::rc::Rc;

use editor::EditorEvent;
use futures::channel::oneshot;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Task,
    Window,
};
use menu::{Cancel, Confirm, SelectNext, SelectPrevious};
use project::git_store::Repository;
use ui::{
    Button, ButtonSize, ButtonStyle, DIALOG_METRICS, DialogWidth, Modal, ModalFooter, ModalHeader,
    prelude::*,
};
use ui_input::InputField;
use util::ResultExt as _;
use workspace::ModalView;

use crate::branch_operations::BranchContext;
use crate::branch_operations::input_helpers::input_field_editor;
use crate::branch_operations::manage::settle;
use crate::branch_operations::ref_suggestions::{
    HighlightMove, MAX_SUGGESTIONS, RefSuggestion, highlighted_suggestion, move_highlight,
    render_suggestion_list, revision_candidates, suggest, suggestion_for_tab,
};

const DIALOG_TITLE: &str = "Checkout";
const PROMPT: &str = "Enter reference (branch, tag) name or commit hash:";
const CONFIRM_LABEL: &str = "OK";

pub fn normalize_revision_input(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn open(
    context: &BranchContext,
    on_submit: impl Fn(String, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let repository = context.repository.clone();
    context.open_modal(window, cx, move |window, cx| {
        CheckoutRevisionDialog::new(repository, on_submit, window, cx)
    });
}

type SubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>)>;

struct CheckoutRevisionDialog {
    input: Entity<InputField>,
    on_submit: SubmitHandler,
    local_branches: Vec<String>,
    remote_branches: Vec<String>,
    tags: Vec<String>,
    candidates: Vec<String>,
    suggestions: Vec<RefSuggestion>,
    highlighted: Option<usize>,
    suppressed_text: Option<String>,
    working: bool,
    _load_tags_task: Task<()>,
    _editor_subscription: Subscription,
}

impl CheckoutRevisionDialog {
    fn new(
        repository: Entity<Repository>,
        on_submit: impl Fn(String, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, "").label(PROMPT));
        let editor = input_field_editor(input.read(cx));
        let editor_subscription =
            cx.subscribe_in(&editor, window, |this, _, event: &EditorEvent, _, cx| {
                if let EditorEvent::BufferEdited = event {
                    this.input
                        .update(cx, |input, cx| input.set_error(None::<SharedString>, cx));
                    this.refresh_suggestions(cx);
                    cx.notify();
                }
            });
        let (local_branches, remote_branches, tags_receiver) =
            repository.update(cx, |repository, _| {
                let mut local_branches = Vec::new();
                let mut remote_branches = Vec::new();
                for branch in repository.branch_list.iter() {
                    let name = branch.name().to_string();
                    if branch.is_remote() {
                        remote_branches.push(name);
                    } else {
                        local_branches.push(name);
                    }
                }
                (local_branches, remote_branches, repository.tags())
            });
        let load_tags_task = cx.spawn(async move |this, cx| {
            let Some(tags) = settle(tags_receiver).await.log_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.tags = tags.into_iter().map(|tag| tag.name.to_string()).collect();
                this.rebuild_candidates();
                this.refresh_suggestions(cx);
                cx.notify();
            })
            .ok();
        });
        let mut dialog = Self {
            input,
            on_submit: Rc::new(on_submit),
            local_branches,
            remote_branches,
            tags: Vec::new(),
            candidates: Vec::new(),
            suggestions: Vec::new(),
            highlighted: None,
            suppressed_text: None,
            working: false,
            _load_tags_task: load_tags_task,
            _editor_subscription: editor_subscription,
        };
        dialog.rebuild_candidates();
        dialog
    }

    fn rebuild_candidates(&mut self) {
        self.candidates = revision_candidates(
            self.local_branches.iter().map(String::as_str),
            self.remote_branches.iter().map(String::as_str),
            self.tags.iter().map(String::as_str),
        );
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

    fn accept_suggestion(
        &mut self,
        suggestion: RefSuggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suppressed_text = Some(suggestion.text.clone());
        self.suggestions.clear();
        self.highlighted = None;
        let editor = self.input.read(cx).editor().clone();
        editor.set_text(&suggestion.text, window, cx);
        editor.move_selection_to_end(window, cx);
        window.focus(&self.input.focus_handle(cx), cx);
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

    fn revision(&self, cx: &App) -> Option<String> {
        normalize_revision_input(&self.input.read(cx).text(cx))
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
        if self.working {
            return;
        }
        let Some(revision) = self.revision(cx) else {
            return;
        };
        let on_submit = self.on_submit.clone();
        let (sender, receiver) = oneshot::channel();
        self.working = true;
        self.input.update(cx, |input, cx| {
            input.set_error(None::<SharedString>, cx);
            input.set_disabled(true, cx);
        });
        {
            let app: &mut App = cx;
            on_submit(revision, window, app, sender);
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
                        let message = format!("{error:#}");
                        this.input.update(cx, |input, cx| {
                            input.set_disabled(false, cx);
                            input.set_error(Some(message), cx);
                        });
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

impl EventEmitter<DismissEvent> for CheckoutRevisionDialog {}

impl ModalView for CheckoutRevisionDialog {}

impl Focusable for CheckoutRevisionDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for CheckoutRevisionDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_confirm = !self.working && self.revision(cx).is_some();
        let suggestion_list = (!self.suggestions.is_empty()).then(|| {
            render_suggestion_list(
                &self.suggestions,
                self.highlighted,
                "checkout-revision-suggestions",
                Self::accept_suggestion_at,
                cx,
            )
        });

        v_flex()
            .key_context("CheckoutRevisionDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::select_next_suggestion))
            .on_action(cx.listener(Self::select_previous_suggestion))
            .on_action(cx.listener(Self::accept_first_suggestion))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("checkout-revision-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(DIALOG_TITLE)
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(self.input.clone())
                            .children(suggestion_list),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("checkout-revision-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            )
                            .end_button(
                                Button::new("checkout-revision-confirm", CONFIRM_LABEL)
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
    use std::cell::{Cell, RefCell};
    use std::path::Path;
    use std::rc::Rc;

    use gpui::{DismissEvent, Focusable, TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use settings::SettingsStore;
    use util::path;

    use super::*;

    async fn open_dialog(
        cx: &mut TestAppContext,
        on_submit: impl Fn(String, &mut Window, &mut App, oneshot::Sender<anyhow::Result<()>>) + 'static,
    ) -> (Entity<CheckoutRevisionDialog>, &mut VisualTestContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            Path::new(path!("/checkout-revision-dialog")),
            json!({ ".git": {}, "file.txt": "content" }),
        )
        .await;
        let dot_git = Path::new(path!("/checkout-revision-dialog/.git"));
        fs.set_head_for_repo(&dot_git, &[("file.txt", "content".to_string())], "deadbeef");
        fs.insert_branches(&dot_git, &["main"]);
        let project = Project::test(
            fs.clone(),
            [Path::new(path!("/checkout-revision-dialog"))],
            cx,
        )
        .await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project
                .active_repository(cx)
                .expect("the project has a repository")
        });
        cx.add_window_view(move |window, cx| {
            CheckoutRevisionDialog::new(repository, on_submit, window, cx)
        })
    }

    #[gpui::test]
    async fn after_a_git_error_another_revision_submits_again(cx: &mut TestAppContext) {
        let attempts = Rc::new(RefCell::new(Vec::new()));
        let attempts_for_handler = attempts.clone();
        let (dialog, cx) = open_dialog(cx, move |revision, _, _, sender| {
            let mut attempts = attempts_for_handler.borrow_mut();
            attempts.push(revision);
            if attempts.len() == 1 {
                sender
                    .send(Err(anyhow::anyhow!("fatal: not a git repository")))
                    .ok();
            } else {
                sender.send(Ok(())).ok();
            }
        })
        .await;
        cx.run_until_parked();
        let dismissed = Rc::new(Cell::new(false));
        let _subscription = cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&dialog, move |_, _: &DismissEvent, _| dismissed.set(true))
        });
        dialog.update_in(cx, |dialog, window, cx| {
            window.focus(&dialog.focus_handle(cx), cx);
        });
        cx.simulate_input("deadbeef");
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();
        assert_eq!(attempts.borrow().len(), 1);
        assert!(!dismissed.get(), "the failure keeps the dialog open");

        dialog.update_in(cx, |dialog, window, cx| {
            window.focus(&dialog.focus_handle(cx), cx);
        });
        cx.simulate_input("2");
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();

        assert_eq!(
            attempts.borrow().clone(),
            vec!["deadbeef".to_string(), "deadbeef2".to_string()]
        );
        assert!(dismissed.get(), "the successful checkout closes the dialog");
    }

    #[test]
    fn revision_input_is_trimmed() {
        assert_eq!(
            normalize_revision_input("  v1.2.3\n"),
            Some("v1.2.3".to_string())
        );
        assert_eq!(
            normalize_revision_input("0123abc"),
            Some("0123abc".to_string())
        );
    }

    #[test]
    fn blank_revision_input_is_rejected() {
        assert_eq!(normalize_revision_input(""), None);
        assert_eq!(normalize_revision_input(" \t\n"), None);
    }
}
