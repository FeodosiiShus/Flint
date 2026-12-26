use gpui::{AnyElement, AnyView, ClickEvent};

use crate::prelude::*;

/// A [`Button`] of a dialog: [`ButtonStyle::Primary`] for the default one, otherwise
/// [`ButtonStyle::Secondary`]. New code uses [`Button`] itself.
#[derive(IntoElement)]
pub struct DialogButton {
    button: Button,
    start_slot: Option<AnyElement>,
}

impl DialogButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            button: Button::new(id, label)
                .style(ButtonStyle::Secondary)
                .size(ButtonSize::Medium),
            start_slot: None,
        }
    }

    pub fn default_button(mut self, is_default: bool) -> Self {
        self.button = self.button.style(if is_default {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        });
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.button = self.button.start_icon(Icon::new(icon));
        self
    }

    pub fn start_slot(mut self, start_slot: impl IntoElement) -> Self {
        self.start_slot = Some(start_slot.into_any_element());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.button = self.button.tooltip(tooltip);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.button = self.button.on_click(handler);
        self
    }
}

impl Disableable for DialogButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.button = self.button.disabled(disabled);
        self
    }
}

impl RenderOnce for DialogButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.button.leading(self.start_slot)
    }
}
