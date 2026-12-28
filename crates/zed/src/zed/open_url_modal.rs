use gpui::{
    AppContext as _, DismissEvent, Entity, EventEmitter, Focusable, ReadGlobal, Subscription,
};
use ui::{
    App, Color, Context, DIALOG_METRICS, DialogWidth, FIELD_LABEL_GAP, FluentBuilder,
    InteractiveElement, IntoElement, Label, LabelCommon, LabelSize, Modal, ModalHeader,
    ParentElement, Render, SharedString, Styled, StyledSurface, Window, v_flex,
};
use ui_input::{ErasedEditorEvent, InputField};
use workspace::ModalView;

use super::{OpenListener, RawOpenRequest};

pub struct OpenUrlModal {
    input: Entity<InputField>,
    last_error: Option<SharedString>,
    _editor_subscription: Subscription,
}

impl EventEmitter<DismissEvent> for OpenUrlModal {}
impl ModalView for OpenUrlModal {}

impl Focusable for OpenUrlModal {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl OpenUrlModal {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, "flint://..."));
        let this = cx.weak_entity();
        let editor = input.read(cx).editor().clone();
        let subscription = editor.subscribe(
            Box::new(move |event, _window, cx| {
                if event == ErasedEditorEvent::BufferEdited {
                    this.update(cx, |this, cx| {
                        if this.last_error.take().is_some() {
                            this.input
                                .update(cx, |input, cx| input.set_error(None::<SharedString>, cx));
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }),
            window,
            cx,
        );

        Self {
            input,
            last_error: None,
            _editor_subscription: subscription,
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.input.read(cx).text(cx).trim().to_string();

        if url.is_empty() {
            cx.emit(DismissEvent);
            return;
        }

        // Handle flint:// and legacy zed:// URLs internally.
        if url.starts_with("flint://") || url.starts_with("zed://") || url.starts_with("zed-cli://")
        {
            self.input.update(cx, |input, cx| input.clear(window, cx));
            OpenListener::global(cx).open(RawOpenRequest {
                urls: vec![url],
                ..Default::default()
            });
            cx.emit(DismissEvent);
            return;
        }

        match url::Url::parse(&url) {
            Ok(parsed_url) => {
                self.input.update(cx, |input, cx| input.clear(window, cx));
                cx.open_url(parsed_url.as_str());
                cx.emit(DismissEvent);
            }
            Err(e) => {
                let error: SharedString = format!("Invalid URL: {}", e).into();
                self.last_error = Some(error.clone());
                self.input
                    .update(cx, |input, cx| input.set_error(Some(error), cx));
                cx.notify();
            }
        }
    }
}

impl Render for OpenUrlModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("OpenUrlModal")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("open-url-modal", None)
                    .header(
                        ModalHeader::new()
                            .headline("Open URL")
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .px(DIALOG_METRICS.padding_x)
                            .pb(DIALOG_METRICS.footer_padding_bottom)
                            .gap(FIELD_LABEL_GAP)
                            .child(self.input.clone())
                            .when(self.last_error.is_none(), |this| {
                                this.child(
                                    Label::new("Paste a URL to open.")
                                        .color(Color::Placeholder)
                                        .size(LabelSize::Small),
                                )
                            }),
                    ),
            )
    }
}
