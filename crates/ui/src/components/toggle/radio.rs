use gpui::{ClickEvent, ElementId, IntoElement, Role, Toggled, Window};

use crate::prelude::*;

/// One of a few choices that exclude each other, each with room for an explanation.
///
/// Place the radios of one question in a container with `Role::RadioGroup`, so that assistive
/// technology announces them together.
#[derive(IntoElement)]
pub struct Radio {
    id: ElementId,
    selected: bool,
    label: Option<SharedString>,
    description: Option<SharedString>,
    disabled: bool,
    tab_index: Option<isize>,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Radio {
    pub fn new(id: impl Into<ElementId>, selected: bool) -> Self {
        Self {
            id: id.into(),
            selected,
            label: None,
            description: None,
            disabled: false,
            tab_index: None,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// An explanation under the label, in muted text.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = Some(tab_index);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Radio {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        h_flex()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_toggled(if self.selected {
                Toggled::True
            } else {
                Toggled::False
            })
    }
}
