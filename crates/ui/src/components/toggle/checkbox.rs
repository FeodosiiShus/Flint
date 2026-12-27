use gpui::{
    AnyElement, AnyView, ClickEvent, ElementId, IntoElement, Styled, Window, div, prelude::*, white,
};
use std::rc::Rc;

use super::ToggleMark;
use super::mark::{ClickHandler, TOGGLE_GROUP};
use crate::{
    CHECKBOX_ICON_SIDE, CHECKBOX_PLACEHOLDER_DOT_SIDE, COMPONENT_CORNER_RADII, Color, ExampleState,
    Icon, IconName, TOGGLE_LABEL_GAP, TOGGLE_MARK_SLOT, ToggleState, exact_icon_size, prelude::*,
};

/// Creates a new checkbox.
pub fn checkbox(id: impl Into<ElementId>, toggle_state: ToggleState) -> Checkbox {
    Checkbox::new(id, toggle_state)
}

/// # Checkbox
///
/// Checkboxes are used for multiple choices, not for mutually exclusive choices.
/// Each checkbox works independently from other checkboxes in the list,
/// therefore checking an additional box does not affect any other selections.
#[derive(IntoElement, RegisterComponent)]
pub struct Checkbox {
    id: ElementId,
    toggle_state: ToggleState,
    disabled: bool,
    placeholder: bool,
    visualization: bool,
    label: Option<SharedString>,
    label_size: LabelSize,
    label_color: Color,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView>>,
    on_click: Option<Box<dyn Fn(&ToggleState, &ClickEvent, &mut Window, &mut App) + 'static>>,
    tab_index: Option<isize>,
}

impl Checkbox {
    /// Creates a new [`Checkbox`].
    pub fn new(id: impl Into<ElementId>, checked: ToggleState) -> Self {
        Self {
            id: id.into(),
            toggle_state: checked,
            disabled: false,
            placeholder: false,
            visualization: false,
            label: None,
            label_size: LabelSize::Default,
            label_color: Color::Default,
            tooltip: None,
            on_click: None,
            tab_index: None,
        }
    }

    /// Sets the disabled state of the [`Checkbox`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sets the disabled state of the [`Checkbox`].
    pub fn placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Binds a handler to the [`Checkbox`] that will be called when clicked.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ToggleState, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(move |state, _, window, cx| {
            handler(state, window, cx)
        }));
        self
    }

    pub fn on_click_ext(
        mut self,
        handler: impl Fn(&ToggleState, &ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Makes the checkbox look enabled but without pointer cursor and hover styles.
    /// Primarily used for uninteractive markdown previews.
    pub fn visualization_only(mut self, visualization: bool) -> Self {
        self.visualization = visualization;
        self
    }

    /// Sets the tooltip for the checkbox.
    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    /// Set the label for the checkbox.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn label_size(mut self, size: LabelSize) -> Self {
        self.label_size = size;
        self
    }

    pub fn label_color(mut self, color: Color) -> Self {
        self.label_color = color;
        self
    }

    pub fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.tab_index = Some(tab_index.into());
        self
    }
}

fn check(icon: IconName, color: Color, window: &Window) -> AnyElement {
    Icon::new(icon)
        .size(exact_icon_size(CHECKBOX_ICON_SIDE, window.rem_size()))
        .color(color)
        .into_any_element()
}

/// The box of a checkbox, without its label and its clicks.
pub(crate) fn checkbox_mark(
    id: impl Into<ElementId>,
    on: bool,
    disabled: bool,
    window: &Window,
) -> ToggleMark {
    let color = if disabled {
        Color::Disabled
    } else {
        Color::Custom(white())
    };
    let content = on.then(|| check(IconName::CheckBoxMark, color, window));
    ToggleMark::new(id, COMPONENT_CORNER_RADII.checkbox, on, content).disabled(disabled)
}

impl Checkbox {
    fn is_checked(&self) -> bool {
        match self.toggle_state {
            ToggleState::Selected => !self.placeholder,
            ToggleState::Indeterminate => true,
            ToggleState::Unselected => false,
        }
    }

    pub fn container_size() -> Pixels {
        TOGGLE_MARK_SLOT
    }

    /// What is drawn in the box.
    fn mark(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let icon = match self.toggle_state {
            ToggleState::Selected if self.placeholder => {
                let color = if self.disabled {
                    Color::Disabled
                } else {
                    Color::Selected
                };
                let dot = div()
                    .rounded_full()
                    .bg(color.color(cx).alpha(0.5))
                    .size(CHECKBOX_PLACEHOLDER_DOT_SIDE);
                return Some(dot.into_any_element());
            }
            ToggleState::Selected => IconName::CheckBoxMark,
            ToggleState::Indeterminate => IconName::CheckBoxIndeterminateMark,
            ToggleState::Unselected => return None,
        };
        let color = if self.disabled {
            Color::Disabled
        } else {
            Color::Custom(white())
        };
        Some(check(icon, color, window))
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_interactive = !self.disabled && !self.visualization;
        let next_state = self.toggle_state.inverse();
        let mark = ToggleMark::new(
            self.id.clone(),
            COMPONENT_CORNER_RADII.checkbox,
            self.is_checked(),
            self.mark(window, cx),
        );
        let on_click = self.on_click.filter(|_| !self.disabled).map(|on_click| {
            let on_click: ClickHandler =
                Rc::new(move |click, window, cx| on_click(&next_state, click, window, cx));
            on_click
        });
        let mark = mark
            .disabled(self.disabled)
            .follows_mouse(is_interactive)
            .keyboard(self.tab_index.filter(|_| is_interactive), on_click.clone());

        h_flex()
            .id(self.id)
            .group(TOGGLE_GROUP)
            .map(|this| {
                if self.disabled {
                    this.cursor_not_allowed()
                } else if self.visualization {
                    this.cursor_default()
                } else {
                    this.cursor_pointer()
                }
            })
            .gap(TOGGLE_LABEL_GAP)
            .child(mark.render(cx))
            .when_some(self.label, |this, label| {
                let color = if self.disabled {
                    Color::Disabled
                } else {
                    self.label_color
                };
                this.child(Label::new(label).color(color).size(self.label_size))
            })
            .when_some(self.tooltip, |this, tooltip| {
                this.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(on_click, |this, on_click| {
                this.on_click(move |click, window, cx| on_click(click, window, cx))
            })
    }
}
impl Component for Checkbox {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "Yes or no in a form. Each checkbox is independent of the others."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let example = |id: &'static str, state: ToggleState| {
            Checkbox::new(id, state)
                .tab_index(0isize)
                .on_click(|_, _, _| {})
        };
        let (off, on) = (ToggleState::Unselected, ToggleState::Selected);
        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "Off",
                    vec![
                        single_example("Rest", example("off", off).into_any_element()),
                        single_example(
                            "Mouse over it",
                            example("off-hover", off).into_any_element(),
                        )
                        .state(ExampleState::Hovered),
                        single_example("Pressed", example("off-pressed", off).into_any_element())
                            .state(ExampleState::Pressed),
                        single_example(
                            "Keyboard focus",
                            example("off-focus", off).into_any_element(),
                        )
                        .state(ExampleState::Focused),
                        single_example(
                            "Disabled",
                            example("off-disabled", off)
                                .disabled(true)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "On",
                    vec![
                        single_example("Rest", example("on", on).into_any_element()),
                        single_example("Mouse over it", example("on-hover", on).into_any_element())
                            .state(ExampleState::Hovered),
                        single_example("Pressed", example("on-pressed", on).into_any_element())
                            .state(ExampleState::Pressed),
                        single_example(
                            "Keyboard focus",
                            example("on-focus", on).into_any_element(),
                        )
                        .state(ExampleState::Focused),
                        single_example(
                            "Disabled",
                            example("on-disabled", on).disabled(true).into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Between",
                    vec![
                        single_example(
                            "Some of several",
                            example("some", ToggleState::Indeterminate).into_any_element(),
                        ),
                        single_example(
                            "Placeholder",
                            example("placeholder", on)
                                .placeholder(true)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "With a label",
                    vec![
                        single_example(
                            "Rest",
                            example("label", on)
                                .label("Always save on quit")
                                .into_any_element(),
                        ),
                        single_example(
                            "Disabled",
                            example("label-disabled", off)
                                .label("Always save on quit")
                                .disabled(true)
                                .into_any_element(),
                        ),
                        single_example(
                            "Only shown, in a document",
                            Checkbox::new("shown", on)
                                .visualization_only(true)
                                .into_any_element(),
                        ),
                    ],
                ),
            ])
            .into_any_element()
    }
}

#[cfg(test)]
mod coverage_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TOGGLE_MARK_SIDE;
    use gpui::{Context, Render, TestAppContext};

    struct CheckboxLabelProbe;

    impl Render for CheckboxLabelProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            v_flex()
                .items_start()
                .child(
                    h_flex()
                        .debug_selector(|| "checkbox_with_label".to_string())
                        .child(Checkbox::new("checkbox", ToggleState::Unselected).label("Label")),
                )
                .child(
                    h_flex()
                        .debug_selector(|| "label_alone".to_string())
                        .child(Label::new("Label").color(Color::Muted)),
                )
        }
    }

    #[gpui::test]
    fn checkbox_label_starts_eight_pixels_after_the_visible_box(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| CheckboxLabelProbe);
        let with_label = cx
            .debug_bounds("checkbox_with_label")
            .expect("the checkbox with its label is painted");
        let label_alone = cx
            .debug_bounds("label_alone")
            .expect("the label is painted");

        let label_start = f32::from(with_label.size.width - label_alone.size.width);
        let visible_box_end = f32::from((Checkbox::container_size() + TOGGLE_MARK_SIDE) / 2.);
        assert!(
            (label_start - visible_box_end - 8.).abs() < 0.5,
            "the label starts {} px after the visible box",
            label_start - visible_box_end
        );
    }
}
