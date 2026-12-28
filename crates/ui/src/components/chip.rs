use crate::{CHIP_HEIGHT, GLASS_RADIUS_XSMALL, OPEN_FILL_OPACITY, light_fill, prelude::*};
use gpui::{AnyElement, AnyView, Hsla, IntoElement, ParentElement, Styled};

/// Chips provide a container for an informative label.
///
/// # Usage Example
///
/// ```
/// use ui::Chip;
///
/// let chip = Chip::new("This Chip");
/// ```
#[derive(IntoElement, RegisterComponent)]
pub struct Chip {
    label: SharedString,
    label_color: Color,
    label_size: LabelSize,
    icon: Option<IconName>,
    icon_color: Color,
    bg_color: Option<Hsla>,
    border_color: Option<Hsla>,
    truncate: bool,
    monospace: bool,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
}

impl Chip {
    /// Creates a new `Chip` component with the specified label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            label_color: Color::Muted,
            label_size: LabelSize::Small,
            icon: None,
            icon_color: Color::Default,
            bg_color: None,
            border_color: None,
            truncate: false,
            monospace: false,
            tooltip: None,
        }
    }

    /// Sets the color of the label.
    pub fn label_color(mut self, color: Color) -> Self {
        self.label_color = color;
        self
    }

    /// Sets the size of the label.
    pub fn label_size(mut self, size: LabelSize) -> Self {
        self.label_size = size;
        self
    }

    /// Sets an icon to display before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Sets the color of the icon.
    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = color;
        self
    }

    /// Sets a custom background color for the chip.
    pub fn bg_color(mut self, color: Hsla) -> Self {
        self.bg_color = Some(color);
        self
    }

    /// Sets a custom border color for the chip.
    pub fn border_color(mut self, color: Hsla) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Allows the chip to shrink and truncate its label when space is limited.
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }

    /// Draws the text in the font of the editor, for a hash or a piece of code.
    pub fn monospace(mut self) -> Self {
        self.monospace = true;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let bg_color = self
            .bg_color
            .unwrap_or_else(|| light_fill(OPEN_FILL_OPACITY, cx));

        h_flex()
            .h(CHIP_HEIGHT)
            .when(self.truncate, |this| this.min_w_0())
            .when(!self.truncate, |this| this.flex_none())
            .gap(px(4.))
            .px(px(6.))
            .rounded(GLASS_RADIUS_XSMALL)
            .when_some(self.border_color, |this, color| {
                this.border_1().border_color(color)
            })
            .bg(bg_color)
            .overflow_hidden()
            .when_some(self.icon, |this, icon| {
                this.child(
                    Icon::new(icon)
                        .size(IconSize::XSmall)
                        .color(self.icon_color),
                )
            })
            .child(
                Label::new(self.label.clone())
                    .size(self.label_size)
                    .color(self.label_color)
                    .when(self.monospace, |label| label.buffer_font(cx))
                    .truncate(),
            )
            .id(self.label.clone())
            .when_some(self.tooltip, |this, tooltip| this.tooltip(tooltip))
    }
}

impl Component for Chip {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "A small fact beside a name, such as a version, a tag or a branch."
    }

    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        v_flex()
            .child(example_group_with_title(
                "On its own",
                vec![
                    single_example("Text", Chip::new("v1.2.0").into_any_element()),
                    single_example(
                        "With an icon",
                        Chip::new("main").icon(IconName::Check).into_any_element(),
                    ),
                    single_example(
                        "Waits",
                        Chip::new("Conflict")
                            .label_color(Color::Custom(crate::waiting_color(cx).color(cx)))
                            .bg_color(crate::waiting_color(cx).color(cx).opacity(0.1))
                            .into_any_element(),
                    ),
                    single_example(
                        "Failed",
                        Chip::new("Failed")
                            .label_color(Color::Custom(crate::danger_color(cx)))
                            .bg_color(crate::danger_color(cx).opacity(0.1))
                            .into_any_element(),
                    ),
                    single_example(
                        "A hash or code",
                        Chip::new("7df1ac1").monospace().into_any_element(),
                    ),
                    single_example(
                        "Too long",
                        h_flex()
                            .w(px(120.))
                            .child(Chip::new("feature/a-very-long-name").truncate())
                            .into_any_element(),
                    ),
                    single_example(
                        "In the colour of a branch",
                        Chip::new("feature/login")
                            .bg_color(cx.theme().colors().text_accent.opacity(0.08))
                            .border_color(cx.theme().colors().text_accent.opacity(0.25))
                            .into_any_element(),
                    ),
                ],
            ))
            .child(example_group_with_title(
                "Beside a name",
                vec![single_example(
                    "Two facts",
                    h_flex()
                        .gap_1p5()
                        .child(Label::new("Sunset"))
                        .child(Chip::new("Theme"))
                        .child(Chip::new("Icons"))
                        .into_any_element(),
                )],
            ))
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "chip_tests.rs"]
mod tests;
