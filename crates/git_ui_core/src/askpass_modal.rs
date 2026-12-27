use askpass::EncryptedPassword;
use futures::channel::oneshot;
use gpui::{AppContext, DismissEvent, Entity, EventEmitter, Focusable, Task, Window};
use ui::{
    Banner, Button, ButtonSize, ButtonStyle, Color, DIALOG_METRICS, DialogWidth, Label, LabelSize,
    Modal, ModalFooter, ModalHeader, Severity, SharedString, prelude::*,
};
use ui_input::InputField;
use util::maybe;
use workspace::ModalView;
use zeroize::Zeroize;

pub struct AskPassModal {
    operation: SharedString,
    prompt: SharedString,
    input: Entity<InputField>,
    tx: Option<oneshot::Sender<EncryptedPassword>>,
    _cancellation_task: Task<()>,
}

impl EventEmitter<DismissEvent> for AskPassModal {}
impl ModalView for AskPassModal {}
impl Focusable for AskPassModal {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl AskPassModal {
    pub fn new(
        operation: SharedString,
        prompt: SharedString,
        tx: oneshot::Sender<EncryptedPassword>,
        cancellation: oneshot::Receiver<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let masked = !(prompt.contains("yes/no") || prompt.contains("Username"));
        let input = cx.new(|cx| {
            let field = InputField::new(window, cx, "").label(prompt.clone());
            if masked { field.masked(true) } else { field }
        });
        let cancellation_task = cx.spawn(async move |this, cx| {
            cancellation.await.ok();
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        Self {
            operation,
            prompt,
            input,
            tx: Some(tx),
            _cancellation_task: cancellation_task,
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        maybe!({
            let tx = self.tx.take()?;
            let (mut text, editor) = {
                let field = self.input.read(cx);
                (field.text(cx), field.editor().clone())
            };
            editor.clear(window, cx);
            let pw = askpass::EncryptedPassword::try_from(text.as_ref()).ok()?;
            text.zeroize();
            tx.send(pw).ok();
            Some(())
        });

        cx.emit(DismissEvent);
    }

    fn render_hint(&mut self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        if (self.prompt.contains("Password") || self.prompt.contains("Username"))
            && self.prompt.contains("github.com")
        {
            return Some(
                Banner::new()
                    .severity(Severity::Info)
                    .child(Label::new("You may need to configure git for Github."))
                    .action_slot(
                        Button::new("learn-more", "Learn more")
                            .style(ButtonStyle::Ghost)
                            .size(ButtonSize::Medium)
                            .color(Color::Accent)
                            .label_size(LabelSize::Small)
                            .on_click(|_, _, cx| {
                                cx.open_url("https://docs.github.com/en/get-started/git-basics/set-up-git#authenticating-with-github-from-git")
                            }),
                    )
                    .into_any_element(),
            );
        }
        None
    }
}

impl Render for AskPassModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("PasswordPrompt")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("askpass-modal", None)
                    .header(
                        ModalHeader::new()
                            .headline(self.operation.clone())
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(self.input.clone())
                            .children(self.render_hint(cx)),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("askpass-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            )
                            .end_button(
                                Button::new("askpass-confirm", "OK")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm(&menu::Confirm, window, cx)
                                    })),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicBool};

    use gpui::TestAppContext;
    use settings::SettingsStore;

    use super::*;

    #[gpui::test]
    fn dismisses_when_password_request_is_cancelled(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });

        let (response_sender, _response_receiver) = oneshot::channel();
        let (cancellation_sender, cancellation) = oneshot::channel();
        let window = cx.add_window(|window, cx| editor::Editor::single_line(window, cx));
        let modal = window
            .update(cx, |_, window, cx| {
                cx.new(|cx| {
                    AskPassModal::new(
                        "git fetch".into(),
                        "Confirm user presence".into(),
                        response_sender,
                        cancellation,
                        window,
                        cx,
                    )
                })
            })
            .expect("test window should remain open");
        let dismissed = Arc::new(AtomicBool::new(false));
        let _subscription = cx.update(|cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&modal, move |_, _: &DismissEvent, _| {
                dismissed.store(true, std::sync::atomic::Ordering::SeqCst);
            })
        });

        drop(cancellation_sender);
        cx.run_until_parked();

        assert!(dismissed.load(std::sync::atomic::Ordering::SeqCst));
    }
}
