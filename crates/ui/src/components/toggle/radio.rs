use gpui::{AnyElement, ClickEvent, ElementId, IntoElement, Role, Toggled, Window, div, white};
use std::rc::Rc;

use super::ToggleMark;
use super::mark::{ClickHandler, TOGGLE_GROUP};
use crate::{ExampleState, RADIO_DOT_SIDE, TOGGLE_LABEL_GAP, TOGGLE_MARK_SIDE, prelude::*};

/// One of a few choices that exclude each other, each with room for an explanation.
///
/// Place the radios of one question in a container with `Role::RadioGroup`, so that assistive
/// technology announces them together.
#[derive(IntoElement, RegisterComponent)]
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

    /// An explanation under the label, in placeholder text.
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

/// The circle of a radio, without its label and its clicks.
pub(crate) fn radio_mark(
    id: impl Into<ElementId>,
    selected: bool,
    disabled: bool,
    cx: &App,
) -> ToggleMark {
    let color = if disabled {
        cx.theme().colors().text_disabled
    } else {
        white()
    };
    let dot = selected.then(|| {
        div()
            .size(RADIO_DOT_SIDE)
            .rounded_full()
            .bg(color)
            .into_any_element()
    });
    ToggleMark::new(id, TOGGLE_MARK_SIDE / 2., selected, dot).disabled(disabled)
}

impl RenderOnce for Radio {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_click: Option<ClickHandler> = self.on_click.filter(|_| !self.disabled).map(Rc::from);
        let mark = radio_mark("mark", self.selected, self.disabled, cx)
            .follows_mouse(!self.disabled)
            .keyboard(self.tab_index.filter(|_| !self.disabled), on_click.clone());
        let (label_color, description_color) = if self.disabled {
            (Color::Disabled, Color::Disabled)
        } else {
            (Color::Default, Color::Placeholder)
        };

        h_flex()
            .id(self.id)
            .group(TOGGLE_GROUP)
            .role(Role::RadioButton)
            .aria_toggled(if self.selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .when_some(self.label.clone(), |this, label| this.aria_label(label))
            .when_some(self.description.clone(), |this, description| {
                this.aria_description(description)
            })
            .map(|this| {
                if self.disabled {
                    this.cursor_not_allowed()
                } else {
                    this.cursor_pointer()
                }
            })
            .items_start()
            .gap(TOGGLE_LABEL_GAP)
            .child(mark.render(cx))
            .when(self.label.is_some() || self.description.is_some(), |this| {
                this.child(
                    v_flex()
                        .min_w_0()
                        .children(self.label.map(|label| Label::new(label).color(label_color)))
                        .children(self.description.map(|description| {
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(description_color)
                        })),
                )
            })
            .when_some(on_click, |this, on_click| {
                this.on_click(move |click, window, cx| on_click(click, window, cx))
            })
    }
}

impl Component for Radio {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "One of a few choices that exclude each other, with explanations."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let example = |id: &'static str, selected| {
            Radio::new(id, selected).tab_index(0).on_click(|_, _, _| {})
        };
        let states = |title: &'static str, ids: [&'static str; 5], selected: bool| {
            let [rest, hovered, pressed, focused, disabled] = ids;
            example_group_with_title(
                title,
                vec![
                    single_example("Rest", example(rest, selected).into_any_element()),
                    single_example(
                        "Mouse over it",
                        example(hovered, selected).into_any_element(),
                    )
                    .state(ExampleState::Hovered),
                    single_example("Pressed", example(pressed, selected).into_any_element())
                        .state(ExampleState::Pressed),
                    single_example(
                        "Keyboard focus",
                        example(focused, selected).into_any_element(),
                    )
                    .state(ExampleState::Focused),
                    single_example(
                        "Disabled",
                        example(disabled, selected)
                            .disabled(true)
                            .into_any_element(),
                    ),
                ],
            )
        };
        let choices = v_flex()
            .id("choices")
            .role(Role::RadioGroup)
            .gap_2()
            .child(
                example("merge", true)
                    .label("Merge")
                    .description("Keeps every commit of both branches."),
            )
            .child(
                example("rebase", false)
                    .label("Rebase")
                    .description("Puts your commits after the ones of the other branch."),
            )
            .child(
                example("squash", false)
                    .label("Squash")
                    .description("Not possible while files have conflicts.")
                    .disabled(true),
            );
        v_flex()
            .gap_6()
            .children(vec![
                states(
                    "Not chosen",
                    [
                        "off",
                        "off-hover",
                        "off-pressed",
                        "off-focus",
                        "off-disabled",
                    ],
                    false,
                ),
                states(
                    "Chosen",
                    ["on", "on-hover", "on-pressed", "on-focus", "on-disabled"],
                    true,
                ),
                example_group_with_title(
                    "With explanations",
                    vec![single_example("A question", choices.into_any_element())],
                ),
            ])
            .into_any_element()
    }
}
