use std::{path::Path, sync::Arc};

use gpui::{EventEmitter, FocusHandle, Focusable};
use ui::{
    App, Button, ButtonCommon, ButtonSize, ButtonStyle, Clickable, Context, EmptyState, IconName,
    InteractiveElement, KeyBinding, ParentElement, Render, SharedString, Styled as _, Window,
    v_flex, waiting_color,
};
use zed_actions::workspace::OpenWithSystem;

use crate::Item;

/// A view to display when a certain buffer/image/other item fails to open.
#[derive(Debug)]
pub struct InvalidItemView {
    /// Which path was attempted to open.
    pub abs_path: Arc<Path>,
    /// An error message, happened when opening the item.
    pub error: SharedString,
    is_local: bool,
    focus_handle: FocusHandle,
}

impl InvalidItemView {
    pub fn new(
        abs_path: &Path,
        is_local: bool,
        e: &anyhow::Error,
        _: &mut Window,
        cx: &mut App,
    ) -> Self {
        Self {
            is_local,
            abs_path: Arc::from(abs_path),
            error: format!("{}", e.root_cause()).into(),
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Item for InvalidItemView {
    type Event = ();

    fn tab_content_text(&self, mut detail: usize, _: &App) -> SharedString {
        // Ensure we always render at least the filename.
        detail += 1;

        let path = self.abs_path.as_ref();

        let mut prefix = path;
        while detail > 0 {
            if let Some(parent) = prefix.parent() {
                prefix = parent;
                detail -= 1;
            } else {
                break;
            }
        }

        let path = if detail > 0 {
            path
        } else {
            path.strip_prefix(prefix).unwrap_or(path)
        };

        SharedString::new(path.to_string_lossy())
    }
}

impl EventEmitter<()> for InvalidItemView {}

impl Focusable for InvalidItemView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for InvalidItemView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let abs_path = self.abs_path.clone();
        let empty_state = EmptyState::new(IconName::XCircle, "Could not open file")
            .icon_color(waiting_color(cx))
            .detail(self.error.clone());
        let empty_state = if self.is_local {
            empty_state.action(
                Button::new("open-with-system", "Open in Default App")
                    .size(ButtonSize::Medium)
                    .style(ButtonStyle::Secondary)
                    .on_click(move |_, _, cx| {
                        crate::system_open::open_with_system(&abs_path, cx);
                    })
                    .key_binding(KeyBinding::for_action(&OpenWithSystem, cx)),
            )
        } else {
            empty_state
        };
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle(cx))
            .key_context("InvalidItem")
            .child(empty_state)
    }
}

#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod tests;
