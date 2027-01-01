use gpui::{ClickEvent, Role, Toggled};

use crate::{
    ExampleState, GLASS_RADIUS_LARGE, OPEN_FILL_OPACITY, PRESSED_FILL_OPACITY, TOGGLE_GROUP,
    checkbox_mark, danger_color, keyboard_focus_ring, light_fill, prelude::*, radio_mark,
    raised_card, separator_color, strong_text,
};

const ACCENT_SOFT_OPACITY: f32 = 0.14;

enum ChoiceCardKind {
    Radio,
    Checkbox,
}

/// A full-width, clickable card representing a single choice, with a leading radio or checkbox
/// indicator, a label, and an optional description.
///
/// The card owns its focus, click handling, and accessibility semantics. Place related cards in
/// a container with the `RadioGroup` (for radio cards) or `Group` role so assistive technology
/// announces them together.
#[derive(IntoElement, RegisterComponent)]
pub struct ChoiceCard {
    id: ElementId,
    kind: ChoiceCardKind,
    label: SharedString,
    description: Option<SharedString>,
    is_selected: bool,
    invalid: bool,
    disabled: bool,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl ChoiceCard {
    /// A card for one of several mutually exclusive choices, with a radio indicator.
    /// Place sibling cards in a `Role::RadioGroup` container.
    pub fn radio(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        is_selected: bool,
    ) -> Self {
        Self::new(id, ChoiceCardKind::Radio, label, is_selected)
    }

    /// A card for an independently toggled choice, with a checkbox indicator.
    /// Place sibling cards in a `Role::Group` container.
    pub fn checkbox(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        is_selected: bool,
    ) -> Self {
        Self::new(id, ChoiceCardKind::Checkbox, label, is_selected)
    }

    fn new(
        id: impl Into<ElementId>,
        kind: ChoiceCardKind,
        label: impl Into<SharedString>,
        is_selected: bool,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            description: None,
            is_selected,
            invalid: false,
            disabled: false,
            on_click: None,
        }
    }

    /// Secondary text shown below the label and announced by assistive technology.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Draws the card border, and the radio indicator if any, in the error color.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The card is only focusable and shows a pointer cursor once a click handler is set.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ChoiceCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click.filter(|_| !self.disabled);
        let (label_color, description_color) = if self.disabled {
            (Color::Disabled, Color::Disabled)
        } else {
            (Color::Default, Color::Muted)
        };
        let mark_id = "mark";
        let (role, mark) = match self.kind {
            ChoiceCardKind::Radio => (
                Role::RadioButton,
                radio_mark(mark_id, self.is_selected, self.disabled, cx),
            ),
            ChoiceCardKind::Checkbox => (
                Role::CheckBox,
                checkbox_mark(mark_id, self.is_selected, self.disabled),
            ),
        };
        let mark = mark.invalid(self.invalid).follows_mouse(on_click.is_some());
        let hover_fill = light_fill(OPEN_FILL_OPACITY, cx);
        let pressed_fill = light_fill(PRESSED_FILL_OPACITY, cx);
        let ring_color = cx.theme().colors().border_focused;
        let focus_ring = keyboard_focus_ring(ring_color);
        let accent = cx.theme().colors().text_accent;

        raised_card(GLASS_RADIUS_LARGE, cx)
            .h_flex()
            .debug_selector({
                let id = self.id.clone();
                move || format!("CHOICE_CARD-{id}")
            })
            .id(self.id)
            .group(TOGGLE_GROUP)
            .role(role)
            .aria_label(self.label.clone())
            .when_some(self.description.clone(), |this, description| {
                this.aria_description(description)
            })
            .aria_toggled(if self.is_selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .w_full()
            .items_start()
            .gap(px(8.))
            .border_color(separator_color(cx))
            .when(self.is_selected && !self.disabled, |this| {
                this.border_color(accent)
                    .bg(accent.opacity(ACCENT_SOFT_OPACITY))
            })
            .when(self.invalid, |this| this.border_color(danger_color(cx)))
            .px(px(11.))
            .py(px(11.))
            .when(self.disabled, |this| this.cursor_not_allowed())
            .when_some(on_click, |this, on_click| {
                this.tab_index(0)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover_fill))
                    .active(move |style| style.bg(pressed_fill))
                    // The outline would show as a second line around the ring.
                    .focus_visible(move |style| {
                        style.border_color(ring_color).shadow(vec![focus_ring])
                    })
                    .on_click(on_click)
            })
            .child(mark.render(cx))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap(px(2.))
                    .child(Label::new(self.label).color(if self.disabled {
                        label_color
                    } else {
                        Color::Custom(strong_text(cx))
                    }))
                    .when_some(self.description, |this, description| {
                        this.child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(description_color),
                        )
                    }),
            )
    }
}

impl Component for ChoiceCard {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "A clickable card for a single choice, with a radio or checkbox indicator, a label, and an optional description."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let card = |id: &'static str, selected| {
            Self::radio(id, "Merge", selected)
                .description("Keeps every commit of both branches.")
                .on_click(|_, _, _| {})
        };
        let states = |title: &'static str, ids: [&'static str; 6], selected: bool| {
            let [rest, hovered, pressed, focused, invalid, disabled] = ids;
            example_group_with_title(
                title,
                vec![
                    single_example("Rest", card(rest, selected).into_any_element()),
                    single_example("Mouse over it", card(hovered, selected).into_any_element())
                        .state(ExampleState::Hovered),
                    single_example("Pressed", card(pressed, selected).into_any_element())
                        .state(ExampleState::Pressed),
                    single_example("Keyboard focus", card(focused, selected).into_any_element())
                        .state(ExampleState::Focused),
                    single_example(
                        "Invalid",
                        card(invalid, selected).invalid(true).into_any_element(),
                    ),
                    single_example(
                        "Disabled",
                        card(disabled, selected).disabled(true).into_any_element(),
                    ),
                ],
            )
        };
        v_flex()
            .gap_6()
            .child(states(
                "Not chosen",
                ["off", "off-hover", "off-pressed", "off-focus", "off-invalid", "off-disabled"],
                false,
            ))
            .child(states(
                "Chosen",
                ["on", "on-hover", "on-pressed", "on-focus", "on-invalid", "on-disabled"],
                true,
            ))
            .child(example_group_with_title(
                "Several at once",
                vec![
                    single_example(
                        "Off",
                        Self::checkbox("several-off", "Include tests", false)
                            .on_click(|_, _, _| {})
                            .into_any_element(),
                    ),
                    single_example(
                        "On",
                        Self::checkbox("several-on", "Include tests", true)
                            .on_click(|_, _, _| {})
                            .into_any_element(),
                    ),
                ],
            ))
            .child(example_group_with_title(
                "Long text",
                vec![single_example(
                    "It wraps",
                    Self::radio(
                        "long-text",
                        "Put the commits of this branch after all commits of the branch that it was once started from",
                        true,
                    )
                    .description(
                        "Every commit is written again, so its number changes. Others who already have this branch will have to fetch it again, and conflicts are resolved commit by commit.",
                    )
                    .on_click(|_, _, _| {})
                    .into_any_element(),
                )],
            ))
            .into_any_element()
    }
}
