use std::path::{Path, PathBuf};

use gpui::{
    App, ClickEvent, Context, Focusable as _, MouseButton, Window, anchored, deferred, point,
};
use picker::Picker;
use ui::{AlertModal, DialogWidth, ModalFooter, Navigable, NavigableEntry, prelude::*};

use super::OpenPathDelegate;

pub(crate) struct ReplaceConfirmation {
    path: PathBuf,
    cancel: NavigableEntry,
    replace: NavigableEntry,
}

impl ReplaceConfirmation {
    fn new(path: PathBuf, cx: &App) -> Self {
        Self {
            path,
            cancel: NavigableEntry::focusable(cx),
            replace: NavigableEntry::focusable(cx),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.cancel.focus_handle, cx);
    }
}

impl OpenPathDelegate {
    pub(super) fn begin_replace(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.pending_replace = Some(ReplaceConfirmation::new(path, cx));
        if let Some(confirmation) = self.pending_replace.as_ref() {
            confirmation.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_replace(&mut self, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if self.pending_replace.take().is_some() {
            let picker = cx.entity();
            window.defer(cx, move |window, cx| {
                let focus_handle = picker.read(cx).focus_handle(cx);
                window.focus(&focus_handle, cx);
            });
            cx.notify();
        }
    }

    pub(super) fn confirm_replace(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(confirmation) = self.pending_replace.take() {
            if let Some(tx) = self.tx.take() {
                tx.send(Some(vec![confirmation.path])).ok();
            }
            cx.emit(gpui::DismissEvent);
        }
    }

    pub(super) fn activate_replace_choice(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(confirmation) = self.pending_replace.as_ref() else {
            return;
        };
        if confirmation.replace.focus_handle.is_focused(window) {
            self.confirm_replace(window, cx);
        } else {
            self.cancel_replace(window, cx);
        }
    }

    pub(super) fn render_replace_confirmation(
        &self,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let confirmation = self.pending_replace.as_ref()?;
        let name = confirmation
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| confirmation.path().to_string_lossy().into_owned());
        let cancel_click = cx.listener(|picker, _: &ClickEvent, window, cx| {
            picker.delegate.cancel_replace(window, cx);
        });
        let replace_click = cx.listener(|picker, _: &ClickEvent, window, cx| {
            picker.delegate.confirm_replace(window, cx);
        });
        let dialog = AlertModal::new("open-path-replace-dialog")
            .width(DialogWidth::Small)
            .icon(Icon::new(IconName::Warning).color(Color::Warning))
            .title(format!(
                "“{name}” already exists. Do you want to replace it?"
            ))
            .child(
                Label::new(
                    "A file or folder with the same name already exists. Replacing it will overwrite its current contents.",
                )
                .color(Color::Muted),
            )
            .footer(
                ModalFooter::new()
                    .end_button(
                        div()
                            .debug_selector(|| "open-path-replace-cancel".into())
                            .child(
                                Button::new("open-path-replace-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .track_focus(&confirmation.cancel.focus_handle)
                                    .on_click(cancel_click),
                            ),
                    )
                    .end_button(
                        div()
                            .debug_selector(|| "open-path-replace-confirm".into())
                            .child(
                                Button::new("open-path-replace-confirm", "Replace")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Danger)
                                    .track_focus(&confirmation.replace.focus_handle)
                                    .on_click(replace_click),
                            ),
                    ),
            )
            .key_context("Prompt")
            .into_any_element();
        let viewport = window.viewport_size();
        let overlay = h_flex()
            .id("open-path-replace-overlay")
            .w(viewport.width)
            .h(viewport.height)
            .pt(ui::DIALOG_TOP_OFFSET)
            .items_start()
            .justify_center()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                // The wrapper of the keyboard navigation is as wide as it is let to be.
                div().w(DialogWidth::Small.pixels()).max_w_full().child(
                    Navigable::new(dialog)
                        .entry(confirmation.cancel.clone())
                        .entry(confirmation.replace.clone()),
                ),
            )
            .into_any_element();
        Some(
            deferred(anchored().position(point(px(0.), px(0.))).child(overlay))
                .with_priority(1)
                .into_any_element(),
        )
    }
}
