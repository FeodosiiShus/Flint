use super::*;
use crate::branch_operations::delete_dialogs::render_commit_list;
use gpui::{AnyElement, EventEmitter, IntoElement, Render};
use ui::{
    Banner, Button, ButtonSize, ButtonStyle, Checkbox, DIALOG_METRICS, DialogWidth,
    DynamicToggleButtonGroup, GatedSurface as _, Modal, ModalFooter, ModalHeader, Severity,
    Spinner, ToggleButtonGroupSize, ToggleButtonSimple, Tooltip, prelude::*, waiting_color,
};
use workspace::ModalView;

impl EventEmitter<DismissEvent> for PushDialog {}

impl ModalView for PushDialog {
    fn surface_ready(&self) -> bool {
        self.gate.is_revealed()
    }
}

impl Focusable for PushDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.force_confirmation.is_some() {
            return self.confirmation_focus_handle.clone();
        }
        self.remote_branch_input.focus_handle(cx)
    }
}

impl PushDialog {
    fn render_remote_selector(&self, cx: &Context<Self>) -> AnyElement {
        if self.remotes.len() <= 1 {
            let label = self
                .remote
                .clone()
                .or_else(|| self.remotes.first().cloned())
                .unwrap_or_else(|| SharedString::from("no remote"));
            return Label::new(label).color(Color::Muted).into_any_element();
        }
        let selected = self
            .remotes
            .iter()
            .position(|remote| self.remote.as_ref() == Some(remote))
            .unwrap_or(0);
        DynamicToggleButtonGroup::new(
            "push-remote",
            self.remotes
                .iter()
                .map(|remote| {
                    let remote = remote.clone();
                    ToggleButtonSimple::new(
                        remote.clone(),
                        cx.listener(move |this, _, _, cx| {
                            this.select_remote(remote.clone(), cx);
                        }),
                    )
                })
                .collect(),
        )
        .size(ToggleButtonGroupSize::Medium)
        .label_size(LabelSize::Default)
        .auto_width()
        .selected_index(selected)
        .into_any_element()
    }

    fn render_outgoing(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.outgoing {
            OutgoingCommits::Loading => h_flex()
                .h(px(20.))
                .gap(px(8.))
                .items_center()
                .child(Spinner::new("push-loading"))
                .child(Label::new("Loading commits\u{2026}").color(Color::Muted))
                .into_any_element(),
            OutgoingCommits::NoRemote => Banner::new()
                .severity(Severity::Warning)
                .child(Label::new(
                    "No remote is configured for this repository. Add a remote to push.",
                ))
                .into_any_element(),
            OutgoingCommits::UnknownBase => Label::new(format!(
                "There is no matching remote branch yet. All commits of {} will be pushed.",
                self.branch
            ))
            .color(Color::Muted)
            .into_any_element(),
            OutgoingCommits::Failed(message) => Banner::new()
                .severity(Severity::Error)
                .child(Label::new(message.clone()))
                .into_any_element(),
            OutgoingCommits::Loaded {
                commits, truncated, ..
            } => {
                if commits.is_empty() {
                    return Label::new("There are no commits to push")
                        .color(Color::Muted)
                        .into_any_element();
                }
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(
                        Label::new(commits_to_push_label(commits.len(), *truncated))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(render_commit_list("push-commits", commits, "", 8, cx))
                    .into_any_element()
            }
        }
    }

    fn render_force_confirmation(
        &self,
        confirmation: &ForcePushConfirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .key_context("PushDialog")
            .track_focus(&self.confirmation_focus_handle)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("force-push-confirmation", None)
                    .header(
                        ModalHeader::new()
                            .icon(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::Medium)
                                    .color(waiting_color(cx)),
                            )
                            .headline(FORCE_PUSH_TITLE)
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex().px(DIALOG_METRICS.padding_x).gap(px(12.)).child(
                            Label::new(force_push_confirmation_message(&confirmation.target))
                                .color(Color::Muted),
                        ),
                    )
                    .footer(
                        ModalFooter::new()
                            .start_slot(
                                h_flex().h(px(28.)).items_center().child(
                                    Checkbox::new(
                                        "force-push-dont-warn",
                                        confirmation.dont_warn.into(),
                                    )
                                    .label(DONT_WARN_LABEL)
                                    .on_click(cx.listener(
                                        |this, state: &ToggleState, _, cx| {
                                            if let Some(confirmation) =
                                                this.force_confirmation.as_mut()
                                            {
                                                confirmation.dont_warn = state.selected();
                                            }
                                            cx.notify();
                                        },
                                    )),
                                ),
                            )
                            .end_button(
                                Button::new("force-push-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .tab_index(0isize)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel(&Cancel, window, cx);
                                    })),
                            )
                            .end_button(
                                Button::new("force-push-confirm", FORCE_PUSH_TITLE)
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Danger)
                                    .tab_index(1isize)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_force_push(window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for PushDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(confirmation) = self.force_confirmation.as_ref() {
            return self.render_force_confirmation(confirmation, window, cx);
        }
        self.gate
            .reveal_when(!matches!(self.outgoing, OutgoingCommits::Loading));
        let can_push = self.can_push(cx);
        let force_prohibited = can_push && self.force_push_prohibited(cx);
        let force_target = self.force_push_target(cx).unwrap_or_default();
        let remote_selector = self.render_remote_selector(cx);
        let outgoing = self.render_outgoing(cx);

        v_flex()
            .key_context("PushDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Large, window, cx)
            .hidden_until(self.gate.is_revealed())
            .child(
                Modal::new("push-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(format!("Push {}", self.branch))
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(8.))
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::GitBranch)
                                            .size(IconSize::Medium)
                                            .color(Color::Muted),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .max_w(relative(0.4))
                                            .child(Label::new(self.branch.clone()).truncate()),
                                    )
                                    .child(
                                        Icon::new(IconName::ArrowRight)
                                            .size(IconSize::Small)
                                            .color(Color::Muted),
                                    )
                                    .child(remote_selector)
                                    .child(Label::new("/").color(Color::Placeholder))
                                    .child(
                                        div()
                                            .debug_selector(|| "push-remote-branch".into())
                                            .flex_1()
                                            .min_w(px(120.))
                                            .child(self.remote_branch_input.clone()),
                                    ),
                            )
                            .child(outgoing),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("push-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(DismissEvent);
                                    })),
                            )
                            .end_button(
                                Button::new("push-force", FORCE_PUSH_TITLE)
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .disabled(!can_push || force_prohibited)
                                    .when(force_prohibited, |button| {
                                        button.tooltip(Tooltip::text(
                                            force_push_prohibited_message(&force_target),
                                        ))
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.request_force_push(window, cx);
                                    })),
                            )
                            .end_button(
                                Button::new("push-confirm", "Push")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .disabled(!can_push)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.push(false, window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}
