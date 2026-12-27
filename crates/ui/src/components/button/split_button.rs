use gpui::AnyElement;

use crate::{GLASS_RADIUS_MEDIUM, OPEN_FILL_OPACITY, light_fill, prelude::*, separator_color};

use super::ButtonLike;

/// The line between the two parts, shorter than they are.
const LINE_HEIGHT: Pixels = px(16.);
const ON_ACCENT_MUTED: f32 = 0.62;

#[derive(Clone, Copy, PartialEq)]
pub enum SplitButtonStyle {
    Primary,
    Filled,
    Outlined,
    Transparent,
}

pub enum SplitButtonKind {
    ButtonLike(ButtonLike),
    IconButton(IconButton),
}

impl From<IconButton> for SplitButtonKind {
    fn from(icon_button: IconButton) -> Self {
        Self::IconButton(icon_button)
    }
}

impl From<ButtonLike> for SplitButtonKind {
    fn from(button_like: ButtonLike) -> Self {
        Self::ButtonLike(button_like)
    }
}

/// A button with two parts: a primary action on the left and a secondary action on the right.
///
/// The left side is a [`ButtonLike`] with the main action, while the right side can contain
/// any element (typically a dropdown trigger or similar).
///
/// The two sections are visually separated by a divider, but presented as a unified control.
#[derive(IntoElement, RegisterComponent)]
pub struct SplitButton {
    left: SplitButtonKind,
    right: AnyElement,
    style: SplitButtonStyle,
}

impl SplitButton {
    pub fn new(left: impl Into<SplitButtonKind>, right: AnyElement) -> Self {
        Self {
            left: left.into(),
            right,
            style: SplitButtonStyle::Filled,
        }
    }

    pub fn style(mut self, style: SplitButtonStyle) -> Self {
        self.style = style;
        self
    }
}

impl RenderOnce for SplitButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let left = match self.left {
            SplitButtonKind::ButtonLike(button) => button.into_any_element(),
            SplitButtonKind::IconButton(icon) => icon.into_any_element(),
        };
        let line_color = if self.style == SplitButtonStyle::Primary {
            gpui::white().opacity(ON_ACCENT_MUTED)
        } else {
            separator_color(cx)
        };
        let line = div().flex_none().w_px().h(LINE_HEIGHT).bg(line_color);

        h_flex()
            .rounded(GLASS_RADIUS_MEDIUM)
            .overflow_hidden()
            .map(|this| match self.style {
                SplitButtonStyle::Primary => this.bg(cx.theme().colors().text_accent),
                SplitButtonStyle::Transparent => this,
                SplitButtonStyle::Filled | SplitButtonStyle::Outlined => {
                    this.bg(light_fill(OPEN_FILL_OPACITY, cx))
                }
            })
            .child(div().flex_grow_1().child(left))
            .child(line)
            .child(self.right)
    }
}

impl Component for SplitButton {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn sort_name() -> &'static str {
        "ButtonSplit"
    }

    fn description() -> &'static str {
        "An action and, behind the arrow, its variants."
    }

    fn preview(_: &mut Window, _: &mut App) -> AnyElement {
        let button = |id: &'static str| {
            SplitButton::new(
                ButtonLike::new_rounded_left((id, 0usize))
                    .tab_index(0isize)
                    .child(Label::new("Push")),
                IconButton::new((id, 1usize), IconName::ChevronDown)
                    .icon_color(Color::Muted)
                    .into_any_element(),
            )
        };
        example_group(vec![
            single_example("Rest", button("rest").into_any_element()),
            single_example("Mouse over it", button("hovered").into_any_element())
                .state(ExampleState::Hovered),
            single_example("Keyboard focus", button("focused").into_any_element())
                .state(ExampleState::Focused),
        ])
        .into_any_element()
    }
}
