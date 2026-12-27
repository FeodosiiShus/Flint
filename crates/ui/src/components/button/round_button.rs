use gpui::{AnyView, ClickEvent};

use crate::{ROUND_BUTTON_SIDE, prelude::*};

/// The round button at the end of a message field: [`ButtonStyle::Primary`] to send,
/// [`ButtonStyle::Secondary`] to stop.
#[derive(IntoElement, RegisterComponent)]
pub struct RoundButton {
    button: IconButton,
}

impl RoundButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            button: IconButton::new(id, icon)
                .aria_label(label)
                .style(ButtonStyle::Primary)
                .box_size(ROUND_BUTTON_SIDE)
                .corner_radius(ROUND_BUTTON_SIDE / 2.),
        }
    }

    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.button = self.button.style(style);
        self
    }

    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.button = self.button.tab_index(tab_index);
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.button = self.button.tooltip(tooltip);
        self
    }
}

impl Disableable for RoundButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.button = self.button.disabled(disabled);
        self
    }
}

impl Clickable for RoundButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.button = self.button.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.button = self.button.cursor_style(cursor_style);
        self
    }
}

impl RenderOnce for RoundButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.button
    }
}

impl Component for RoundButton {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn sort_name() -> &'static str {
        "ButtonRound"
    }

    fn description() -> &'static str {
        "The round button of a message field, 28 px wide."
    }

    fn preview(_: &mut Window, _: &mut App) -> AnyElement {
        let states = |name: &'static str, icon: IconName, style: ButtonStyle| {
            let button = move |state: &'static str| {
                RoundButton::new(example_id(name, state), icon, name)
                    .style(style)
                    .tab_index(0)
            };
            let example =
                move |state: &'static str| single_example(state, button(state).into_any_element());
            example_group_with_title(
                name,
                vec![
                    example("Rest"),
                    example("Mouse over it").state(ExampleState::Hovered),
                    example("Pressed").state(ExampleState::Pressed),
                    example("Keyboard focus").state(ExampleState::Focused),
                    single_example(
                        "Can't be used",
                        button("Can't be used").disabled(true).into_any_element(),
                    ),
                ],
            )
        };
        v_flex()
            .child(states("Send", IconName::ArrowUp, ButtonStyle::Primary))
            .child(states("Stop", IconName::Stop, ButtonStyle::Secondary))
            .into_any_element()
    }
}
