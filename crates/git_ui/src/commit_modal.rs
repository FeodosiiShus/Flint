use crate::git_panel::{
    GitPanel, commit_message_editor, commit_title_exceeds_limit, git_commit_editor_style,
};
use crate::git_panel_settings::GitPanelSettings;
use git::{Amend, Commit, Signoff, SkipHooks};
use git_ui_core::GitPickerPopover;
use settings::Settings;
use ui::{
    ContextMenu, ContextMenuEntry, DialogButton, DialogWidth, DocumentationSide, KeybindingHint,
    PopoverMenu, PopoverMenuHandle, SurfaceKind, Tooltip, prelude::*,
};
use zed_actions::{DecreaseBufferFontSize, IncreaseBufferFontSize, ResetBufferFontSize};

use editor::{Editor, EditorElement, MultiBufferOffset};
use gpui::*;
use workspace::{ModalView, Workspace};

// nate: It is a pain to get editors to size correctly and not overflow.
//
// this can get replaced with a simple flex layout with more time/a more thoughtful approach.
#[derive(Debug, Clone, Copy)]
pub struct ModalContainerProperties {
    pub modal_width: f32,
    pub editor_height: f32,
    pub footer_height: f32,
    pub container_padding: f32,
    pub modal_border_radius: f32,
}

impl ModalContainerProperties {
    pub fn new(window: &Window, preferred_char_width: usize) -> Self {
        let container_padding = 5.0;

        // A narrow font must not make the dialog narrower than its row of buttons.
        let minimum_width = f32::from(DialogWidth::Medium.pixels(window.rem_size()));
        let mut modal_width = minimum_width;
        let style = window.text_style();
        let font_id = window.text_system().resolve_font(&style.font());
        let font_size = style.font_size.to_pixels(window.rem_size());

        if let Ok(em_width) = window.text_system().em_width(font_id, font_size) {
            modal_width =
                f32::from(preferred_char_width as f32 * em_width + px(container_padding * 2.0))
                    .max(minimum_width);
        }

        Self {
            modal_width,
            editor_height: 300.0,
            footer_height: 30.0,
            container_padding,
            modal_border_radius: 12.0,
        }
    }

    pub fn editor_border_radius(&self) -> Pixels {
        px(self.modal_border_radius - self.container_padding / 2.0)
    }
}

pub struct CommitModal {
    git_panel: Entity<GitPanel>,
    commit_editor: Entity<Editor>,
    /// Stays the same when the editor is replaced, so that the modal layer keeps track of it.
    focus_handle: FocusHandle,
    properties: ModalContainerProperties,
    branch_list_handle: PopoverMenuHandle<GitPickerPopover>,
    commit_menu_handle: PopoverMenuHandle<ContextMenu>,
    completion: Option<futures::channel::oneshot::Sender<anyhow::Result<()>>>,
    commit_repository: Option<Entity<project::git_store::Repository>>,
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
        drop(self.completion.take());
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
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let staged_only = self.completion.is_some();
        let result = self.git_panel.update(cx, |panel, cx| {
            if let Some(repository) = &self.commit_repository
                && panel.active_repository.as_ref() != Some(repository)
            {
                return None;
            }
            let options = panel.commit_options();
            panel.commit_changes_with_completion(options, staged_only, window, cx)
        });
        if let Some(completion) = self.completion.take() {
            // Submission owns the completion now; closing the modal is not cancellation
            // of an already running Git commit.
            cx.spawn(async move |_, _| {
                let result = match result {
                    Some(receiver) => receiver.await.unwrap_or_else(|_| {
                        Err(anyhow::anyhow!("commit completion was cancelled"))
                    }),
                    None => Err(anyhow::anyhow!("commit was not started")),
                };
                if completion.send(result).is_err() {
                    log::debug!("batch commit completion receiver was dropped");
                }
            })
            .detach();
        }
        cx.emit(DismissEvent);
    }

    /// Commits like [`Self::submit`] and pushes the branch once the commit succeeds, like
    /// IntelliJ's "Commit and Push…".
    fn submit_and_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

        let commit_editor = Self::build_commit_editor(&git_panel, window, cx);
        let focus_handle = cx.focus_handle();

        cx.on_focus(&focus_handle, window, |this, window, cx| {
            this.commit_editor.focus_handle(cx).focus(window, cx);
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
                this.commit_editor.focus_handle(cx).focus(window, cx);
            });
        });

        let properties = ModalContainerProperties::new(window, 50);

        let mut this = Self {
            git_panel,
            commit_editor,
            focus_handle,
            properties,
            branch_list_handle: PopoverMenuHandle::default(),
            commit_menu_handle: PopoverMenuHandle::default(),
            completion: None,
            commit_repository: None,
        };
        this.update_placeholder(window, cx);
        this
    }

    fn build_commit_editor(
        git_panel: &Entity<GitPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Editor> {
        git_panel.update(cx, |git_panel, cx| {
            let buffer = git_panel.commit_message_buffer(cx);
            let panel_editor = git_panel.commit_editor.clone();
            let project = git_panel.project.clone();

            cx.new(|cx| {
                let mut editor = commit_message_editor(buffer, project.clone(), window, cx);
                editor.sync_selections(panel_editor, cx).detach();

                editor
            })
        })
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
        if self.commit_editor.read(cx).buffer().read(cx).as_singleton() != Some(panel_buffer) {
            let (old_text, selections) = self.commit_editor.update(cx, |editor, cx| {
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
                .commit_editor
                .focus_handle(cx)
                .contains_focused(window, cx);

            self.commit_editor = Self::build_commit_editor(&git_panel, window, cx);
            self.commit_editor.update(cx, |editor, cx| {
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
                self.commit_editor.focus_handle(cx).focus(window, cx);
            }
        }
        self.update_placeholder(window, cx);
        cx.notify();
    }

    /// An empty message is committed as the suggested one, so the dialog has to show it.
    fn update_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let suggested_commit_message = self.git_panel.read(cx).suggest_commit_message(cx);
        let placeholder = suggested_commit_message
            .as_deref()
            .unwrap_or("Enter commit message");
        self.commit_editor.update(cx, |editor, cx| {
            editor.set_placeholder_text(placeholder, window, cx);
        });
    }

    fn commit_editor_element(&self, _window: &mut Window, cx: &mut Context<Self>) -> EditorElement {
        let settings = theme_settings::ThemeSettings::get_global(cx);
        let editor_style = git_commit_editor_style(settings.git_commit_buffer_font_size(cx), cx);
        EditorElement::new(&self.commit_editor, editor_style)
    }

    pub fn render_commit_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let properties = self.properties;
        let padding_t = 3.0;
        let padding_b = 6.0;
        // magic number for editor not to overflow the container??
        let extra_space_hack = 1.5 * window.line_height();

        v_flex()
            .h(px(properties.editor_height + padding_b + padding_t) + extra_space_hack)
            .w_full()
            .flex_none()
            .rounded(properties.editor_border_radius())
            .overflow_hidden()
            .px_1p5()
            .pt(px(padding_t))
            .pb(px(padding_b))
            .child(
                div()
                    .h(px(properties.editor_height))
                    .w_full()
                    .child(self.commit_editor_element(window, cx)),
            )
    }

    fn render_git_commit_menu(
        &self,
        id: impl Into<ElementId>,
        keybinding_target: Option<FocusHandle>,
    ) -> impl IntoElement {
        PopoverMenu::new(id.into())
            .with_handle(self.commit_menu_handle.clone())
            .trigger_with_tooltip(
                IconButton::new("modal-commit-options", COMMIT_OPTIONS_ICON)
                    .size(ButtonSize::Medium)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label("Show Commit Options"),
                Tooltip::text("Show Commit Options"),
            )
            .menu({
                let git_panel_entity = self.git_panel.clone();
                let batch_commit = self.completion.is_some();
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
            .offset(gpui::Point {
                x: px(0.),
                y: px(2.),
            })
            .anchor(Anchor::TopRight)
    }

    /// As wide as the commit message's preferred line length, if the window has the room.
    fn fitted_width(&self, window: &Window) -> Pixels {
        let viewport = window.viewport_size();
        SurfaceKind::Dialog
            .fit_to_viewport(
                size(px(self.properties.modal_width), viewport.height),
                viewport,
            )
            .width
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub fn render_footer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_squeezed = self.fitted_width(window) < px(self.properties.modal_width).round();
        let batch_commit = self.completion.is_some();
        let (can_commit, tooltip, commit_label, active_repo, commit_options, workspace) =
            self.git_panel.update(cx, |git_panel, cx| {
                let (can_commit, tooltip) =
                    git_panel.configure_commit_button_for_index(batch_commit, cx);
                let title = if batch_commit {
                    "Commit"
                } else {
                    git_panel.commit_button_title()
                };
                let active_repo = git_panel.active_repository.clone();
                let commit_options = git_panel.commit_options();
                (
                    can_commit,
                    tooltip,
                    title,
                    active_repo,
                    commit_options,
                    git_panel.workspace.clone(),
                )
            });

        let branch = active_repo
            .as_ref()
            .and_then(|repo| repo.read(cx).branch.as_ref())
            .map(|b| b.name().to_owned())
            .unwrap_or_else(|| "<no branch>".to_owned());

        let branch_picker_button = Button::new("branch_picker_button", branch.clone())
            .truncate(true)
            .label_size(LabelSize::Default)
            .start_icon(
                Icon::new(IconName::GitBranch)
                    .size(IconSize::Small)
                    .color(Color::Placeholder),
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
            .anchor(Anchor::BottomLeft)
            .offset(gpui::Point {
                x: px(0.0),
                y: px(-2.0),
            });

        let focus_handle = self.commit_editor.focus_handle(cx);

        let close_kb_hint = ui::KeyBinding::for_action(&menu::Cancel, cx).map(|close_kb| {
            KeybindingHint::new(close_kb, cx.theme().colors().editor_background).suffix("Cancel")
        });

        h_flex()
            .group("commit_editor_footer")
            .w_full()
            .h(px(self.properties.footer_height))
            .w_full()
            .gap_1()
            .flex_none()
            .justify_between()
            .child(
                h_flex()
                    .debug_selector(|| "commit-modal-branch".into())
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_hidden()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_x_hidden()
                            .child(branch_picker),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .when(!is_squeezed, |this| {
                        this.child(
                            div()
                                .debug_selector(|| "commit-modal-cancel-hint".into())
                                .child(close_kb_hint),
                        )
                    })
                    .child(
                        div()
                            .debug_selector(|| "commit-modal-commit-button".into())
                            .child(
                                DialogButton::new(
                                    format!("commit-modal-commit-{}", commit_label),
                                    commit_label,
                                )
                                .default_button(true)
                                .disabled(!can_commit)
                                .tooltip({
                                    let focus_handle = focus_handle.clone();
                                    move |_window, cx| {
                                        if can_commit {
                                            Tooltip::with_meta_in(
                                                tooltip,
                                                Some(&git::Commit),
                                                format!(
                                                    "git commit{}{}{}",
                                                    if commit_options.amend {
                                                        " --amend"
                                                    } else {
                                                        ""
                                                    },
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
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, window, cx| {
                                        this.submit(window, cx);
                                    },
                                )),
                            ),
                    )
                    .when(!batch_commit, |this| {
                        this.child(
                            div()
                                .debug_selector(|| "commit-modal-commit-and-push-button".into())
                                .child(
                                    DialogButton::new(
                                        "commit-modal-commit-and-push",
                                        commit_and_push_label(commit_label),
                                    )
                                    .disabled(!can_commit)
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
                            .debug_selector(|| "commit-modal-options".into())
                            .child(self.render_git_commit_menu(
                                "modal-commit-options",
                                Some(focus_handle),
                            )),
                    ),
            )
    }

    fn dismiss(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.git_panel.read(cx).amend_pending() {
            self.git_panel
                .update(cx, |git_panel, cx| git_panel.set_amend_pending(false, cx));
        } else {
            cx.emit(DismissEvent);
        }
    }

    /// The handle that holds the focus when the message is what a key would act on: the
    /// dialog's own until it has passed the focus on to the editor, the editor's afterwards.
    fn message_focus_handle(&self, window: &Window, cx: &App) -> FocusHandle {
        if self.focus_handle.is_focused(window) {
            self.focus_handle.clone()
        } else {
            self.commit_editor.focus_handle(cx)
        }
    }

    fn on_commit(&mut self, _: &git::Commit, window: &mut Window, cx: &mut Context<Self>) {
        // Closing the dialog would look like a commit, and in a batch would end it.
        if self.git_panel.read(cx).is_loading_commit_message() {
            return;
        }
        if self.completion.is_some() {
            if self
                .message_focus_handle(window, cx)
                .contains_focused(window, cx)
            {
                self.submit(window, cx);
            } else {
                cx.propagate();
            }
            return;
        }
        let focus_handle = self.message_focus_handle(window, cx);
        let did_execute = self.git_panel.update(cx, |git_panel, cx| {
            git_panel.commit(&focus_handle, window, cx)
        });
        if did_execute {
            cx.emit(DismissEvent);
        }
    }

    fn on_toggle_skip_hooks(
        &mut self,
        action: &git::SkipHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.update(cx, |git_panel, cx| {
            git_panel.toggle_skip_hooks(action, window, cx)
        });
    }

    fn on_amend(&mut self, _: &git::Amend, window: &mut Window, cx: &mut Context<Self>) {
        if self.completion.is_some() {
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
            self.commit_editor.focus_handle(cx).focus(window, cx)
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
        let properties = self.properties;
        let width = self.fitted_width(window);
        let container_padding = px(properties.container_padding);
        let editor_focus_handle = self.commit_editor.focus_handle(cx);

        let max_title_length = GitPanelSettings::get_global(cx).commit_title_max_length;
        let title_exceeds_limit = if max_title_length > 0 {
            self.commit_editor
                .read(cx)
                .text(cx)
                .lines()
                .next()
                .is_some_and(|title| commit_title_exceeds_limit(title, max_title_length))
        } else {
            false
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
            .dialog_surface(DialogWidth::Small, window, cx)
            .w(width)
            .min_h_112()
            .p(container_padding)
            .flex_none()
            .relative()
            .child(
                v_flex()
                    .id("editor-container")
                    .cursor_text()
                    .p_2()
                    .size_full()
                    .gap_2()
                    .justify_between()
                    .rounded(properties.editor_border_radius())
                    .overflow_hidden()
                    .bg(cx.theme().colors().editor_background)
                    .border_1()
                    .border_color(if title_exceeds_limit {
                        cx.theme().status().warning_border
                    } else {
                        cx.theme().colors().border_variant
                    })
                    .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                        window.focus(&editor_focus_handle, cx);
                    }))
                    .child(self.render_commit_editor(window, cx))
                    .when(title_exceeds_limit, |this| {
                        this.child(
                            h_flex()
                                .absolute()
                                .bottom_12()
                                .w_full()
                                .py_1()
                                .px_2()
                                .gap_1()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Warning)
                                        .size(IconSize::XSmall)
                                        .color(Color::Warning),
                                )
                                .child(
                                    Label::new(format!(
                                        "Commit message title exceeds {max_title_length}-character limit."
                                    ))
                                    .size(LabelSize::Small),
                                ),
                        )
                    })
                    .child(self.render_footer(window, cx)),
            )
    }
}

/// IntelliJ's new UI shows "Show Commit Options" as the plain gear (`AllIcons.General.GearPlain`).
const COMMIT_OPTIONS_ICON: IconName = IconName::Settings;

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
