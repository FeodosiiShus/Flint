use gpui::{
    AnyElement, AnyView, ClickEvent, ElementId, Hsla, IntoElement, Styled, Window, div, hsla,
    prelude::*, white,
};
use std::rc::Rc;

use super::mix;
use crate::{COMPONENT_CORNER_RADII, Color, ElevationIndex, Icon, IconName, ToggleState};
use crate::{prelude::*, toggle_motion};

const CHECKBOX_BOX_SIZE: Pixels = px(16.);
const CHECKBOX_FOCUS_RING_WIDTH: Pixels = px(2.);
// IntelliJ measures `CheckBox.textIconGap` 4 from its 24 px `CheckBox.iconSize`, whose visible box
// sits 4 px inside; with the 2 px focus ring the label then starts 8 px after the box.
const CHECKBOX_LABEL_GAP: Pixels = px(6.);
const CHECKBOX_PLACEHOLDER_DOT_SIZE: Pixels = px(4.);
const CHECKBOX_MARK_SIZE: f32 = 14.;

/// Creates a new checkbox.
pub fn checkbox(id: impl Into<ElementId>, toggle_state: ToggleState) -> Checkbox {
    Checkbox::new(id, toggle_state)
}

/// The visual style of a toggle.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum ToggleStyle {
    /// Toggle has a transparent background
    #[default]
    Ghost,
    /// Toggle has a filled background based on the
    /// elevation index of the parent container
    ElevationBased(ElevationIndex),
    /// A custom style using a color to tint the toggle
    Custom(Hsla),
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
    style: ToggleStyle,
    disabled: bool,
    placeholder: bool,
    filled: bool,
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
            style: ToggleStyle::default(),
            disabled: false,
            placeholder: false,
            filled: false,
            visualization: false,
            label: None,
            label_size: LabelSize::Default,
            label_color: Color::Muted,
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

    /// Sets the `fill` setting of the checkbox, indicating whether it should be filled.
    pub fn fill(mut self) -> Self {
        self.filled = true;
        self
    }

    /// Makes the checkbox look enabled but without pointer cursor and hover styles.
    /// Primarily used for uninteractive markdown previews.
    pub fn visualization_only(mut self, visualization: bool) -> Self {
        self.visualization = visualization;
        self
    }

    /// Sets the style of the checkbox using the specified [`ToggleStyle`].
    pub fn style(mut self, style: ToggleStyle) -> Self {
        self.style = style;
        self
    }

    /// Match the style of the checkbox to the current elevation using [`ToggleStyle::ElevationBased`].
    pub fn elevation(mut self, elevation: ElevationIndex) -> Self {
        self.style = ToggleStyle::ElevationBased(elevation);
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

struct CheckboxColors {
    background: Hsla,
    border: Hsla,
    mark: Color,
}

impl Checkbox {
    fn unchecked_background(&self, cx: &App) -> Hsla {
        match (self.style.clone(), self.filled) {
            (ToggleStyle::Ghost, true) => cx.theme().colors().element_background,
            (ToggleStyle::ElevationBased(elevation), true) => elevation.darker_bg(cx),
            (ToggleStyle::Custom(color), true) => color.opacity(0.2),
            (_, false) => cx.theme().colors().editor_background,
        }
    }

    fn accent_color(&self, cx: &App) -> Hsla {
        match self.style.clone() {
            ToggleStyle::Custom(color) => color,
            ToggleStyle::Ghost | ToggleStyle::ElevationBased(_) => cx.theme().colors().text_accent,
        }
    }

    fn is_checked(&self) -> bool {
        match self.toggle_state {
            ToggleState::Selected => !self.placeholder,
            ToggleState::Indeterminate => true,
            ToggleState::Unselected => false,
        }
    }

    fn colors(&self, cx: &App) -> CheckboxColors {
        self.colors_when(self.is_checked(), cx)
    }

    fn colors_when(&self, checked: bool, cx: &App) -> CheckboxColors {
        let theme_colors = cx.theme().colors();
        if self.disabled {
            CheckboxColors {
                background: theme_colors.element_disabled,
                border: theme_colors.border_disabled,
                mark: Color::Disabled,
            }
        } else if checked {
            let accent = self.accent_color(cx);
            CheckboxColors {
                background: accent,
                border: accent,
                mark: Color::Custom(white()),
            }
        } else {
            CheckboxColors {
                background: self.unchecked_background(cx),
                border: theme_colors.border,
                mark: Color::Default,
            }
        }
    }

    pub fn container_size() -> Pixels {
        px(20.0)
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = self.colors(cx);
        let unchecked = self.colors_when(false, cx);
        let checked_colors = self.colors_when(true, cx);
        let is_interactive = !self.disabled && !self.visualization;
        let next_state = self.toggle_state.inverse();
        let placeholder_color = if self.disabled {
            Color::Disabled
        } else {
            Color::Selected
        }
        .color(cx)
        .alpha(0.5);
        let focus_ring_color = cx.theme().colors().border_focused;

        let mark_size = IconSize::Custom(rems(CHECKBOX_MARK_SIZE / f32::from(window.rem_size())));
        let mark = match self.toggle_state {
            ToggleState::Selected if !self.placeholder => Some(IconName::CheckBoxMark),
            ToggleState::Indeterminate => Some(IconName::CheckBoxIndeterminateMark),
            ToggleState::Selected | ToggleState::Unselected => None,
        }
        .map(|icon_name| Icon::new(icon_name).size(mark_size).color(colors.mark));

        let on_click: Option<Rc<dyn Fn(&ToggleState, &ClickEvent, &mut Window, &mut App)>> =
            self.on_click.filter(|_| !self.disabled).map(Rc::from);

        let checked = self.toggle_state != ToggleState::Unselected;
        let placeholder = self.placeholder;
        let checkbox = h_flex()
            .id(self.id.clone())
            .flex_none()
            .size(Self::container_size())
            .justify_center()
            .items_center()
            .rounded(COMPONENT_CORNER_RADII.checkbox + CHECKBOX_FOCUS_RING_WIDTH)
            .border(CHECKBOX_FOCUS_RING_WIDTH)
            .border_color(cx.theme().colors().border_transparent)
            .when_some(
                self.tab_index.filter(|_| is_interactive),
                |this, tab_index| {
                    this.tab_index(tab_index)
                        .focus_visible(move |mut style| {
                            style.border_color = Some(focus_ring_color);
                            style
                        })
                        .when_some(on_click.clone(), |this, on_click| {
                            this.on_click(move |click, window, cx| {
                                cx.stop_propagation();
                                on_click(&next_state, click, window, cx)
                            })
                        })
                },
            )
            .child(toggle_motion(
                (self.id.clone(), "check-motion"),
                self.toggle_state != ToggleState::Unselected,
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .items_center()
                    .size(CHECKBOX_BOX_SIZE)
                    .rounded(COMPONENT_CORNER_RADII.checkbox)
                    .border_1(),
                move |this, position| {
                    let (background, border) = if checked {
                        (
                            mix(unchecked.background, colors.background, position),
                            mix(unchecked.border, colors.border, position),
                        )
                    } else {
                        (
                            mix(colors.background, checked_colors.background, position),
                            mix(colors.border, checked_colors.border, position),
                        )
                    };
                    this.bg(background)
                        .border_color(border)
                        .when(placeholder, |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .rounded_full()
                                    .bg(placeholder_color)
                                    .size(CHECKBOX_PLACEHOLDER_DOT_SIZE),
                            )
                        })
                        .children(mark.map(|mark| div().flex_none().opacity(position).child(mark)))
                },
                cx,
            ));

        h_flex()
            .id(self.id)
            .map(|this| {
                if self.disabled {
                    this.cursor_not_allowed()
                } else if self.visualization {
                    this.cursor_default()
                } else {
                    this.cursor_pointer()
                }
            })
            .gap(CHECKBOX_LABEL_GAP)
            .child(checkbox)
            .when_some(self.label, |this, label| {
                this.child(
                    Label::new(label)
                        .color(self.label_color)
                        .size(self.label_size),
                )
            })
            .when_some(self.tooltip, |this, tooltip| {
                this.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(on_click, |this, on_click| {
                this.on_click(move |click, window, cx| on_click(&next_state, click, window, cx))
            })
    }
}

impl Component for Checkbox {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "A checkbox component that can be used for multiple choice selections"
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "States",
                    vec![
                        single_example(
                            "Unselected",
                            Checkbox::new("checkbox_unselected", ToggleState::Unselected)
                                .into_any_element(),
                        ),
                        single_example(
                            "Placeholder",
                            Checkbox::new("checkbox_indeterminate", ToggleState::Selected)
                                .placeholder(true)
                                .into_any_element(),
                        ),
                        single_example(
                            "Indeterminate",
                            Checkbox::new("checkbox_indeterminate", ToggleState::Indeterminate)
                                .into_any_element(),
                        ),
                        single_example(
                            "Selected",
                            Checkbox::new("checkbox_selected", ToggleState::Selected)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Styles",
                    vec![
                        single_example(
                            "Default",
                            Checkbox::new("checkbox_default", ToggleState::Selected)
                                .into_any_element(),
                        ),
                        single_example(
                            "Filled",
                            Checkbox::new("checkbox_filled", ToggleState::Selected)
                                .fill()
                                .into_any_element(),
                        ),
                        single_example(
                            "ElevationBased",
                            Checkbox::new("checkbox_elevation", ToggleState::Selected)
                                .style(ToggleStyle::ElevationBased(ElevationIndex::EditorSurface))
                                .into_any_element(),
                        ),
                        single_example(
                            "Custom Color",
                            Checkbox::new("checkbox_custom", ToggleState::Selected)
                                .style(ToggleStyle::Custom(hsla(142.0 / 360., 0.68, 0.45, 0.7)))
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Disabled",
                    vec![
                        single_example(
                            "Unselected",
                            Checkbox::new("checkbox_disabled_unselected", ToggleState::Unselected)
                                .disabled(true)
                                .into_any_element(),
                        ),
                        single_example(
                            "Selected",
                            Checkbox::new("checkbox_disabled_selected", ToggleState::Selected)
                                .disabled(true)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "With Label",
                    vec![single_example(
                        "Default",
                        Checkbox::new("checkbox_with_label", ToggleState::Selected)
                            .label("Always save on quit")
                            .into_any_element(),
                    )],
                ),
                example_group_with_title(
                    "Extra",
                    vec![single_example(
                        "Visualization-Only",
                        Checkbox::new("viz_only", ToggleState::Selected)
                            .visualization_only(true)
                            .into_any_element(),
                    )],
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
        let visible_box_end = f32::from(Checkbox::container_size() - CHECKBOX_FOCUS_RING_WIDTH);
        assert!(
            (label_start - visible_box_end - 8.).abs() < 0.5,
            "the label starts {} px after the visible box, IntelliJ's 4 px icon margin plus \
             CheckBox.textIconGap 4",
            label_start - visible_box_end
        );
    }
}
