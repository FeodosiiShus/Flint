mod commit_contents;

use crate::git_panel::commit_editor::configure_commit_message_editor;
use crate::git_panel::{GitPanel, commit_title_exceeds_limit};
use crate::git_panel_settings::GitPanelSettings;
use git::{Amend, Commit, Signoff, SkipHooks};
use git_ui_core::GitPickerPopover;
use settings::{Settings, SettingsStore};
use theme_settings::{GitCommitBufferFontSize, ThemeSettings};
use ui::{
    Banner, Button, ButtonLink, ButtonSize, ButtonStyle, CloseButton, CloseButtonSize, ContextMenu,
    ContextMenuEntry, DIALOG_METRICS, DialogWidth, DocumentationSide, PopoverMenu,
    PopoverMenuHandle, Severity, SurfaceKind, Tooltip, prelude::*, strong_text,
};
use zed_actions::{DecreaseBufferFontSize, IncreaseBufferFontSize, ResetBufferFontSize};

use editor::{Editor, EditorEvent, EditorMode, MultiBuffer, MultiBufferOffset};
use gpui::*;
use ui_input::{FieldTextStyle, InputField};
use workspace::{ModalView, Workspace};

const COMMIT_MESSAGE_LINES: usize = 12;
const COMMIT_MESSAGE_BANNER_LINES: usize = 10;

pub struct CommitModal {
    git_panel: Entity<GitPanel>,
    message_field: Entity<InputField>,
    field_editor: Entity<Editor>,
    /// Stays the same when the editor is replaced, so that the modal layer keeps track of it.
    focus_handle: FocusHandle,
    branch_list_handle: PopoverMenuHandle<GitPickerPopover>,
    commit_menu_handle: PopoverMenuHandle<ContextMenu>,
    completion: Option<futures::channel::oneshot::Sender<anyhow::Result<()>>>,
    commit_repository: Option<Entity<project::git_store::Repository>>,
    batch_commit: bool,
    working: bool,
    dismissed: bool,
    commit_error: Option<SharedString>,
    commit_error_output: Option<SharedString>,
    _message_subscription: Subscription,
    _text_style_subscription: Subscription,
}

impl Focusable for CommitModal {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for CommitModal {}
impl ModalView for CommitModal {
    fn on_before_dismiss(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> workspace::DismissDecision {
        // A running commit still has to answer the batch, or the batch would drop the rest.
        if !self.working {
            drop(self.completion.take());
        }
        self.dismissed = true;
        workspace::DismissDecision::Dismiss(true)
    }
}

pub enum ForceMode {
    Amend,
    Commit,
}

impl CommitModal {
    pub(crate) fn set_completion(
        &mut self,
        repository: Entity<project::git_store::Repository>,
        completion: futures::channel::oneshot::Sender<anyhow::Result<()>>,
    ) {
        self.commit_repository = Some(repository);
        self.completion = Some(completion);
        self.batch_commit = true;
    }

    fn answer_completion(&mut self, result: anyhow::Result<()>) {
        if let Some(completion) = self.completion.take()
            && completion.send(result).is_err()
        {
            log::debug!("batch commit completion receiver was dropped");
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let staged_only = self.batch_commit;
        let result = self.git_panel.update(cx, |panel, cx| {
            if let Some(repository) = &self.commit_repository
                && panel.active_repository.as_ref() != Some(repository)
            {
                return None;
            }
            let options = panel.commit_options();
            panel.commit_changes_with_completion(options, staged_only, window, cx)
        });
        let Some(receiver) = result else {
            if self.batch_commit {
                self.answer_completion(Err(anyhow::anyhow!("commit was not started")));
                cx.emit(DismissEvent);
            }
            return;
        };
        self.working = true;
        self.commit_error = None;
        self.commit_error_output = None;
        self.message_field
            .update(cx, |field, cx| field.set_disabled(true, cx));
        // Held strongly: a batch waits for the commit of a dialog that was closed meanwhile.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("commit completion was cancelled")));
            let error_message = result.as_ref().err().map(|error| {
                crate::branch_operations::push_result::commit_failure_message(error)
                    .unwrap_or_else(|| format!("{error:#}"))
            });
            let error_output = result.as_ref().err().map(|error| format!("{error:#}"));
            this.update(cx, |this, cx| {
                this.working = false;
                match error_message {
                    None => {
                        this.answer_completion(Ok(()));
                        cx.emit(DismissEvent);
                    }
                    // The batch skips a commit whose resolution left nothing to commit, so
                    // it has to get this error instead of the dialog waiting for a retry. A
                    // closed dialog cannot be retried, so the batch reports the error.
                    Some(_)
                        if this.batch_commit && (this.dismissed || is_empty_commit(&result)) =>
                    {
                        this.answer_completion(result);
                        cx.emit(DismissEvent);
                    }
                    Some(message) => {
                        this.commit_error = Some(message.into());
                        this.commit_error_output = error_output.map(SharedString::from);
                        this.message_field
                            .update(cx, |field, cx| field.set_disabled(false, cx));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Commits like [`Self::submit`] and pushes the branch once the commit succeeds, like
    /// IntelliJ's "Commit and Push…".
    fn submit_and_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.git_panel.update(cx, |panel, cx| {
            panel.commit_and_push(window, cx);
        });
        cx.emit(DismissEvent);
    }

    pub fn register(workspace: &mut Workspace) {
        workspace.register_action(|workspace, _: &Commit, window, cx| {
            CommitModal::toggle(workspace, Some(ForceMode::Commit), window, cx);
        });
        workspace.register_action(|workspace, _: &Amend, window, cx| {
            CommitModal::toggle(workspace, Some(ForceMode::Amend), window, cx);
        });
    }

    pub fn toggle(
        workspace: &mut Workspace,
        force_mode: Option<ForceMode>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(git_panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };

        git_panel.update(cx, |git_panel, cx| {
            // A request still waiting for its commit buffer would toggle this modal closed.
            git_panel.pending_commit_modal = None;
            if let Some(force_mode) = force_mode {
                match force_mode {
                    ForceMode::Amend => {
                        if git_panel
                            .active_repository
                            .as_ref()
                            .and_then(|repo| repo.read(cx).head_commit.as_ref())
                            .is_some()
                            && !git_panel.amend_pending()
                        {
                            git_panel.set_amend_pending(true, cx);
                            git_panel.load_last_commit_message(cx);
                        }
                    }
                    ForceMode::Commit => {
                        if git_panel.amend_pending() {
                            git_panel.set_amend_pending(false, cx);
                        }
                    }
                }
            }
        });

        workspace.toggle_modal(window, cx, move |window, cx| {
            CommitModal::new(git_panel, window, cx)
        })
    }

    fn new(git_panel: Entity<GitPanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The button names what the index holds now, even if a change to it went unreported.
        if let Some(repository) = git_panel.read(cx).active_repository.clone() {
            repository.update(cx, |repository, cx| repository.rescan(cx));
        }

        let suggested = git_panel.read(cx).suggest_commit_message(cx);
        let placeholder = suggested.as_deref().unwrap_or("Enter commit message");
        let (field_editor, message_field) =
            Self::build_message_field(&git_panel, placeholder, window, cx);
        let message_subscription = Self::subscribe_message_editor(&field_editor, cx);
        let text_style_subscription = Subscription::join(
            cx.observe_global::<SettingsStore>(|this, cx| this.refresh_message_text_style(cx)),
            cx.observe_global::<GitCommitBufferFontSize>(|this, cx| {
                this.refresh_message_text_style(cx)
            }),
        );

        let focus_handle = cx.focus_handle();

        cx.on_focus(&focus_handle, window, |this, window, cx| {
            this.message_field.focus_handle(cx).focus(window, cx);
        })
        .detach();
        cx.on_focus_out(&focus_handle, window, |this, _, window, cx| {
            if !this.branch_list_handle.is_focused(window, cx)
                && !this.commit_menu_handle.is_focused(window, cx)
            {
                cx.emit(DismissEvent);
            }
        })
        .detach();
        cx.observe_in(&git_panel, window, Self::follow_git_panel)
            .detach();

        // The modal layer focuses the dialog in a deferred call. `on_focus` runs only after
        // the next frame, and what is typed until then has to reach the message already.
        cx.defer_in(window, |_, window, cx| {
            cx.defer_in(window, |this, window, cx| {
                this.message_field.focus_handle(cx).focus(window, cx);
            });
        });

        Self {
            git_panel,
            message_field,
            field_editor,
            focus_handle,
            branch_list_handle: PopoverMenuHandle::default(),
            commit_menu_handle: PopoverMenuHandle::default(),
            completion: None,
            commit_repository: None,
            batch_commit: false,
            dismissed: false,
            working: false,
            commit_error: None,
            commit_error_output: None,
            _message_subscription: message_subscription,
            _text_style_subscription: text_style_subscription,
        }
    }

    fn build_message_field(
        git_panel: &Entity<GitPanel>,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<Editor>, Entity<InputField>) {
        let panel_buffer = git_panel.read(cx).commit_message_buffer(cx);
        let panel_editor = git_panel.read(cx).commit_editor.clone();
        let project = git_panel.read(cx).project.clone();
        let text_style = Self::message_text_style(cx);
        let field_editor = cx.new(|cx| {
            let buffer = cx.new(|cx| MultiBuffer::singleton(panel_buffer, cx));
            let mut editor = Editor::new(
                EditorMode::AutoHeight {
                    min_lines: 1,
                    max_lines: Some(COMMIT_MESSAGE_LINES),
                },
                buffer,
                None,
                window,
                cx,
            );
            configure_commit_message_editor(&mut editor, project, cx);
            editor.set_soft_wrap();
            editor.sync_selections(panel_editor, cx).detach();
            editor
        });
        let erased = field_editor.update(cx, |editor, cx| editor.erased(cx));
        let message_field = cx.new(|cx| {
            InputField::with_editor(erased, placeholder, window, cx)
                .lines(COMMIT_MESSAGE_LINES..=COMMIT_MESSAGE_LINES)
                .text_style(text_style)
        });
        (field_editor, message_field)
    }

    fn subscribe_message_editor(editor: &Entity<Editor>, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe(editor, |_, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                cx.notify();
            }
        })
    }

    fn message_text_style(cx: &App) -> FieldTextStyle {
        FieldTextStyle {
            code_font: false,
            font_size: Some(ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx)),
            syntax: true,
        }
    }

    fn refresh_message_text_style(&mut self, cx: &mut Context<Self>) {
        let style = Self::message_text_style(cx);
        self.message_field
            .update(cx, |field, cx| field.set_text_style(style, cx));
    }

    /// The panel replaces its buffer once the repository's one has loaded and when the active
    /// repository changes. It commits its own buffer, so the dialog has to show that one.
    fn follow_git_panel(
        &mut self,
        git_panel: Entity<GitPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel_buffer = git_panel.read(cx).commit_message_buffer(cx);
        if self.field_editor.read(cx).buffer().read(cx).as_singleton() != Some(panel_buffer) {
            let (old_text, selections) = self.field_editor.update(cx, |editor, cx| {
                let snapshot = editor.display_snapshot(cx);
                let selections = editor
                    .selections
                    .all::<MultiBufferOffset>(&snapshot)
                    .into_iter()
                    .map(|selection| selection.range())
                    .collect::<Vec<_>>();
                (editor.text(cx), selections)
            });
            let was_focused = self
                .message_field
                .focus_handle(cx)
                .contains_focused(window, cx);
            let suggested = git_panel.read(cx).suggest_commit_message(cx);
            let placeholder = suggested.as_deref().unwrap_or("Enter commit message");
            let (field_editor, message_field) =
                Self::build_message_field(&git_panel, placeholder, window, cx);
            self._message_subscription = Self::subscribe_message_editor(&field_editor, cx);
            self.field_editor = field_editor;
            self.message_field = message_field;
            self.field_editor.update(cx, |editor, cx| {
                let text = editor.text(cx);
                if text == old_text || !old_text.is_empty() && text.starts_with(&old_text) {
                    editor.change_selections(Default::default(), window, cx, |editor_selections| {
                        editor_selections.select_ranges(selections)
                    });
                } else {
                    editor.move_to_end(&Default::default(), window, cx);
                }
            });
            if was_focused {
                self.message_field.focus_handle(cx).focus(window, cx);
            }
        } else {
            self.update_placeholder(window, cx);
        }
        if self.working {
            self.message_field
                .update(cx, |field, cx| field.set_disabled(true, cx));
        }
        cx.notify();
    }

    /// An empty message is committed as the suggested one, so the dialog has to show it.
    fn update_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let suggested_commit_message = self.git_panel.read(cx).suggest_commit_message(cx);
        let placeholder = suggested_commit_message
            .as_deref()
            .unwrap_or("Enter commit message");
        self.field_editor.update(cx, |editor, cx| {
            editor.set_placeholder_text(placeholder, window, cx);
        });
    }

    fn is_squeezed(window: &Window) -> bool {
        let margin = SurfaceKind::Dialog.standard().viewport_margin;
        window.viewport_size().width < DialogWidth::Medium.pixels() + margin * 2.
    }

    fn render_git_commit_menu(
        &self,
        id: impl Into<ElementId>,
        keybinding_target: Option<FocusHandle>,
        cx: &App,
    ) -> impl IntoElement {
        PopoverMenu::new(id.into())
            .with_handle(self.commit_menu_handle.clone())
            .trigger_with_tooltip(
                ui::tab_row_button(
                    IconButton::new("modal-commit-options", COMMIT_OPTIONS_ICON)
                        .aria_label("Show Commit Options")
                        .disabled(self.working),
                    cx,
                ),
                Tooltip::text("Show Commit Options"),
            )
            .menu({
                let git_panel_entity = self.git_panel.clone();
                let batch_commit = self.batch_commit;
                move |window, cx| {
                    let git_panel = git_panel_entity.read(cx);
                    let amend_enabled = git_panel.amend_pending();
                    let signoff_enabled = git_panel.signoff_enabled();
                    let skip_hooks_enabled = git_panel.skip_hooks_enabled();
                    let has_previous_commit = git_panel.head_commit(cx).is_some();

                    Some(ContextMenu::build(window, cx, |context_menu, _, _| {
                        context_menu
                            .when_some(keybinding_target.clone(), |el, keybinding_target| {
                                el.context(keybinding_target)
                            })
                            .when(has_previous_commit && !batch_commit, |this| {
                                this.toggleable_entry(
                                    "Amend",
                                    amend_enabled,
                                    IconPosition::Start,
                                    Some(Box::new(Amend)),
                                    {
                                        let git_panel = git_panel_entity.downgrade();
                                        move |_, cx| {
                                            git_panel
                                                .update(cx, |git_panel, cx| {
                                                    git_panel.toggle_amend_pending(cx);
                                                })
                                                .ok();
                                        }
                                    },
                                )
                            })
                            .toggleable_entry(
                                "Signoff",
                                signoff_enabled,
                                IconPosition::Start,
                                Some(Box::new(Signoff)),
                                {
                                    let git_panel = git_panel_entity.clone();
                                    move |window, cx| {
                                        git_panel.update(cx, |git_panel, cx| {
                                            git_panel.toggle_signoff_enabled(&Signoff, window, cx);
                                        })
                                    }
                                },
                            )
                            .item(
                                ContextMenuEntry::new("Skip Hooks")
                                    .toggleable(IconPosition::Start, skip_hooks_enabled)
                                    .action(Box::new(SkipHooks))
                                    .handler(move |window, cx| {
                                        window.dispatch_action(Box::new(SkipHooks), cx)
                                    })
                                    .documentation_aside(DocumentationSide::Left, |_| {
                                        Label::new("git commit --no-verify").into_any_element()
                                    }),
                            )
                    }))
                }
            })
            .anchor(Anchor::TopRight)
    }

    fn render_branch_row(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (active_repo, workspace) = {
            let git_panel = self.git_panel.read(cx);
            (
                git_panel.active_repository.clone(),
                git_panel.workspace.clone(),
            )
        };
        let branch = active_repo
            .as_ref()
            .and_then(|repo| repo.read(cx).branch.as_ref())
            .map(|b| b.name().to_owned())
            .unwrap_or_else(|| "<no branch>".to_owned());
        let repository_name = active_repo
            .as_ref()
            .and_then(|repo| repository_name(repo.read(cx).work_directory_abs_path.as_ref()));
        let is_squeezed = Self::is_squeezed(window);

        let branch_picker_button = Button::new("branch_picker_button", branch.clone())
            .style(ButtonStyle::Field)
            .size(ButtonSize::Medium)
            .disabled(self.working)
            .truncate(true)
            .start_icon(
                Icon::new(IconName::GitBranch)
                    .size(IconSize::Medium)
                    .color(Color::Muted),
            )
            .end_icon(
                Icon::new(IconName::ChevronUpDown)
                    .size(IconSize::Medium)
                    .color(Color::Muted),
            )
            .on_click(cx.listener(|_, _, window, cx| {
                window.dispatch_action(zed_actions::git::Branch.boxed_clone(), cx);
            }));

        let branch_picker = PopoverMenu::new("popover-button")
            // Without it the button keeps its width, and its text is cut off without an ellipsis.
            .full_width(true)
            .menu(move |window, cx| {
                git_ui_core::build_branch_picker(workspace.clone(), active_repo.clone(), window, cx)
            })
            .with_handle(self.branch_list_handle.clone())
            .trigger_with_tooltip(branch_picker_button, move |_, cx| {
                let action = &zed_actions::git::Branch;
                if is_squeezed {
                    Tooltip::with_meta("Switch Branch", Some(action), branch.clone(), cx)
                } else {
                    Tooltip::for_action("Switch Branch", action, cx)
                }
            })
            .attach(Anchor::BottomLeft);

        let editor_focus_handle = self.message_field.focus_handle(cx);

        h_flex()
            .flex_none()
            .min_w_0()
            .h(px(28.))
            .gap(px(8.))
            .child(
                h_flex().flex_1().min_w_0().overflow_x_hidden().child(
                    h_flex()
                        .debug_selector(|| "commit-modal-branch".into())
                        .min_w_0()
                        .overflow_x_hidden()
                        .child(branch_picker),
                ),
            )
            .when_some(
                self.batch_commit.then_some(repository_name).flatten(),
                |this, name| {
                    this.child(
                        Label::new(name)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                },
            )
            .child(
                div()
                    .debug_selector(|| "commit-modal-options".into())
                    .child(self.render_git_commit_menu(
                        "modal-commit-options",
                        Some(editor_focus_handle),
                        cx,
                    )),
            )
    }

    pub fn render_footer(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let batch_commit = self.batch_commit;
        let focus_handle = self.message_field.focus_handle(cx);
        let (can_commit, tooltip, commit_label, commit_options) =
            self.git_panel.update(cx, |git_panel, cx| {
                let (can_commit, tooltip) =
                    git_panel.configure_commit_button_for_index(batch_commit, cx);
                let title = if batch_commit {
                    "Commit"
                } else {
                    git_panel.commit_button_title()
                };
                let commit_options = git_panel.commit_options();
                (can_commit, tooltip, title, commit_options)
            });

        let commit_key = ui::KeyBinding::for_action(&Commit, cx);

        h_flex()
            .group("commit_editor_footer")
            .flex_none()
            .min_w_0()
            .px(DIALOG_METRICS.padding_x)
            .pt(DIALOG_METRICS.footer_padding_top)
            .pb(DIALOG_METRICS.footer_padding_bottom)
            .gap(px(8.))
            .child(h_flex().flex_1().min_w_0())
            .child(
                Button::new("commit-modal-cancel", "Cancel")
                    .size(ButtonSize::Medium)
                    .style(ButtonStyle::Secondary)
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.close(cx);
                    })),
            )
            .when(!batch_commit, |this| {
                this.child(
                    div()
                        .debug_selector(|| "commit-modal-commit-and-push-button".into())
                        .child(
                            Button::new(
                                "commit-modal-commit-and-push",
                                commit_and_push_label(commit_label),
                            )
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .disabled(!can_commit || self.working)
                            .tooltip({
                                let focus_handle = focus_handle.clone();
                                let push_label = commit_and_push_label(commit_label);
                                move |_window, cx| {
                                    if can_commit {
                                        Tooltip::with_meta_in(
                                            push_label,
                                            None,
                                            "git commit … && git push".to_string(),
                                            &focus_handle.clone(),
                                            cx,
                                        )
                                    } else {
                                        Tooltip::simple(tooltip, cx)
                                    }
                                }
                            })
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.submit_and_push(window, cx);
                                },
                            )),
                        ),
                )
            })
            .child(
                div()
                    .debug_selector(|| "commit-modal-commit-button".into())
                    .child(
                        Button::new(format!("commit-modal-commit-{commit_label}"), commit_label)
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Primary)
                            .key_binding(commit_key)
                            .disabled(!can_commit || self.working)
                            .loading(self.working)
                            .tooltip({
                                move |_window, cx| {
                                    if can_commit {
                                        Tooltip::with_meta_in(
                                            tooltip,
                                            Some(&git::Commit),
                                            format!(
                                                "git commit{}{}{}",
                                                if commit_options.amend { " --amend" } else { "" },
                                                if commit_options.signoff {
                                                    " --signoff"
                                                } else {
                                                    ""
                                                },
                                                if commit_options.no_verify {
                                                    " --no-verify"
                                                } else {
                                                    ""
                                                }
                                            ),
                                            &focus_handle.clone(),
                                            cx,
                                        )
                                    } else {
                                        Tooltip::simple(tooltip, cx)
                                    }
                                }
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.submit(window, cx);
                            })),
                    ),
            )
    }

    fn dismiss(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            self.close(cx);
        } else if self.git_panel.read(cx).amend_pending() {
            self.git_panel
                .update(cx, |git_panel, cx| git_panel.set_amend_pending(false, cx));
        } else {
            cx.emit(DismissEvent);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.working && self.git_panel.read(cx).amend_pending() {
            self.git_panel
                .update(cx, |git_panel, cx| git_panel.set_amend_pending(false, cx));
        }
        cx.emit(DismissEvent);
    }

    /// The handle that holds the focus when the message is what a key would act on: the
    /// dialog's own until it has passed the focus on to the editor, the editor's afterwards.
    fn message_focus_handle(&self, window: &Window, cx: &App) -> FocusHandle {
        if self.focus_handle.is_focused(window) {
            self.focus_handle.clone()
        } else {
            self.message_field.focus_handle(cx)
        }
    }

    fn on_commit(&mut self, _: &git::Commit, window: &mut Window, cx: &mut Context<Self>) {
        // Closing the dialog would look like a commit, and in a batch would end it.
        if self.working || self.git_panel.read(cx).is_loading_commit_message() {
            return;
        }
        if self
            .message_focus_handle(window, cx)
            .contains_focused(window, cx)
        {
            self.submit(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn on_toggle_skip_hooks(
        &mut self,
        action: &git::SkipHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.working {
            return;
        }
        self.git_panel.update(cx, |git_panel, cx| {
            git_panel.toggle_skip_hooks(action, window, cx)
        });
    }

    fn on_amend(&mut self, _: &git::Amend, window: &mut Window, cx: &mut Context<Self>) {
        if self.batch_commit || self.working {
            return;
        }
        let focus_handle = self.message_focus_handle(window, cx);
        if self.git_panel.update(cx, |git_panel, cx| {
            git_panel.amend(&focus_handle, window, cx)
        }) {
            cx.emit(DismissEvent);
        }
    }

    fn toggle_branch_selector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.branch_list_handle.is_focused(window, cx) {
            self.message_field.focus_handle(cx).focus(window, cx)
        } else {
            self.branch_list_handle.toggle(window, cx);
        }
    }

    fn increase_font_size(
        &mut self,
        action: &IncreaseBufferFontSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.update(cx, |git_panel, cx| {
            git_panel.increase_font_size(action, window, cx);
        });
    }

    fn decrease_font_size(
        &mut self,
        action: &DecreaseBufferFontSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.update(cx, |git_panel, cx| {
            git_panel.decrease_font_size(action, window, cx);
        });
    }

    fn reset_font_size(
        &mut self,
        action: &ResetBufferFontSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.update(cx, |git_panel, cx| {
            git_panel.reset_font_size(action, window, cx);
        });
    }
}

impl Render for CommitModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let max_title_length = GitPanelSettings::get_global(cx).commit_title_max_length;
        let title_exceeds_limit = if max_title_length > 0 {
            let text = self.message_field.read(cx).text(cx);
            text.lines()
                .next()
                .is_some_and(|title| commit_title_exceeds_limit(title, max_title_length))
        } else {
            false
        };
        let desired_lines = if title_exceeds_limit || self.commit_error.is_some() {
            COMMIT_MESSAGE_BANNER_LINES
        } else {
            COMMIT_MESSAGE_LINES
        };
        let desired_line_range = Some((desired_lines, desired_lines));
        let current_line_range = self.message_field.read(cx).line_range();
        if current_line_range != desired_line_range {
            self.message_field.update(cx, |field, cx| {
                field.set_lines(desired_lines..=desired_lines, cx);
            });
        }
        let title = if self.git_panel.read(cx).amend_pending() {
            "Amend"
        } else {
            "Commit"
        };

        v_flex()
            .id("commit-modal")
            .key_context("GitCommit")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::on_commit))
            .on_action(cx.listener(Self::on_toggle_skip_hooks))
            .on_action(cx.listener(Self::on_amend))
            .on_action(cx.listener(Self::increase_font_size))
            .on_action(cx.listener(Self::decrease_font_size))
            .on_action(cx.listener(Self::reset_font_size))
            .on_action(
                cx.listener(|this, _: &zed_actions::git::Branch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &zed_actions::git::CheckoutBranch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &zed_actions::git::Switch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .dialog_surface(DialogWidth::Medium, window, cx)
            .flex_none()
            .child(
                h_flex()
                    .flex_none()
                    .min_w_0()
                    .px(DIALOG_METRICS.padding_x)
                    .pt(DIALOG_METRICS.header_padding_top)
                    .pb(DIALOG_METRICS.header_padding_bottom)
                    .gap(px(8.))
                    .child(
                        Label::new(title)
                            .color(Color::Custom(strong_text(cx)))
                            .weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(h_flex().flex_1().min_w_0())
                    .child(
                        CloseButton::new("commit-modal-close", CloseButtonSize::Header).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.close(cx);
                            }),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .px(DIALOG_METRICS.padding_x)
                    .gap(px(12.))
                    .child(self.render_branch_row(window, cx))
                    .child(self.message_field.clone())
                    .when_some(
                        commit_contents::render(&self.git_panel, self.batch_commit, cx),
                        |this, contents| this.child(contents),
                    )
                    .when_some(self.commit_error.clone(), |this, error| {
                        let workspace = self.git_panel.read(cx).workspace.clone();
                        let output = self
                            .commit_error_output
                            .clone()
                            .unwrap_or_else(|| error.clone());
                        this.child(
                            div()
                                .debug_selector(|| "commit-modal-error-banner".into())
                                .child(
                                    Banner::new().severity(Severity::Error).child(
                                        h_flex()
                                            .min_w_0()
                                            .gap(px(8.))
                                            .child(Label::new(error).truncate())
                                            .child(ButtonLink::action(
                                                "commit-show-log",
                                                "Show Log",
                                                move |_, window, cx| {
                                                    let output = output.clone();
                                                    workspace
                                                        .update(cx, |workspace, cx| {
                                                            crate::git_panel::open_output(
                                                                "commit", workspace, &output,
                                                                window, cx,
                                                            );
                                                        })
                                                        .ok();
                                                },
                                            )),
                                    ),
                                ),
                        )
                    })
                    .when(self.commit_error.is_none() && title_exceeds_limit, |this| {
                        this.child(Banner::new().severity(Severity::Warning).child(Label::new(
                            format!(
                                "Commit message title exceeds {max_title_length}-character limit."
                            ),
                        )))
                    }),
            )
            .child(self.render_footer(window, cx))
    }
}

/// IntelliJ's new UI shows "Show Commit Options" as the plain gear (`AllIcons.General.GearPlain`).
const COMMIT_OPTIONS_ICON: IconName = IconName::Settings;

fn repository_name(path: &std::path::Path) -> Option<SharedString> {
    path.file_name()
        .map(|name| SharedString::from(name.to_string_lossy().into_owned()))
}

fn is_empty_commit(result: &anyhow::Result<()>) -> bool {
    matches!(result, Err(error) if error.is::<git::repository::EmptyCommit>())
}

/// IntelliJ's `action.commit.and.push.text` ("Commit and Push…") and
/// `action.amend.commit.and.push.text` ("Amend Commit and Push…"), shortened to Flint's commit
/// button titles.
fn commit_and_push_label(commit_label: &str) -> &'static str {
    if commit_label.starts_with("Amend") {
        "Amend and Push…"
    } else {
        "Commit and Push…"
    }
}

#[cfg(test)]
mod tests {
    use super::{COMMIT_OPTIONS_ICON, commit_and_push_label};
    use ui::IconName;

    #[test]
    fn show_commit_options_uses_the_new_ui_gear() {
        assert_eq!(COMMIT_OPTIONS_ICON, IconName::Settings);
    }

    #[test]
    fn commit_and_push_label_follows_the_intellij_action_text() {
        assert_eq!(commit_and_push_label("Commit"), "Commit and Push…");
        assert_eq!(commit_and_push_label("Commit Tracked"), "Commit and Push…");
        assert_eq!(commit_and_push_label("Amend"), "Amend and Push…");
        assert_eq!(commit_and_push_label("Amend Tracked"), "Amend and Push…");
    }
}
