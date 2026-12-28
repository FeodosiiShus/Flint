use crate::{
    BANNER_ACTION_GAP, BANNER_FILL_OPACITY, BANNER_PADDING_X, BANNER_PADDING_Y,
    GLASS_RADIUS_MEDIUM, danger_color, prelude::*, waiting_color,
};
use gpui::{AnyElement, IntoElement, ParentElement, Styled};

/// Banners provide informative and brief messages without interrupting the user.
/// This component offers four severity levels that can be used depending on the message.
///
/// # Usage Example
///
/// ```
/// use ui::prelude::*;
/// use ui::{Banner, Button, Icon, IconName, IconSize, Label, Severity};
///
/// Banner::new()
///     .severity(Severity::Success)
///     .children([Label::new("This is a success message")])
///     .action_slot(
///         Button::new("learn-more", "Learn More")
///             .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::Small)),
///     );
/// ```
#[derive(IntoElement, RegisterComponent)]
pub struct Banner {
    severity: Severity,
    children: Vec<AnyElement>,
    action_slot: Option<AnyElement>,
    wrap_content: bool,
}

impl Default for Banner {
    fn default() -> Self {
        Self::new()
    }
}

impl Banner {
    /// Creates a new `Banner` component with default styling.
    pub fn new() -> Self {
        Self {
            severity: Severity::Info,
            children: Vec::new(),
            action_slot: None,
            wrap_content: false,
        }
    }

    /// Sets the severity of the banner.
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// A slot for actions, such as CTA or dismissal buttons.
    pub fn action_slot(mut self, element: impl IntoElement) -> Self {
        self.action_slot = Some(element.into_any_element());
        self
    }

    /// Sets whether the banner content should wrap.
    pub fn wrap_content(mut self, wrap: bool) -> Self {
        self.wrap_content = wrap;
        self
    }
}

impl ParentElement for Banner {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Banner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (icon, color) = match self.severity {
            Severity::Info => (IconName::Info, cx.theme().colors().text_accent),
            Severity::Success => (IconName::Check, cx.theme().status().success),
            Severity::Warning => (IconName::Warning, waiting_color(cx).color(cx)),
            Severity::Error => (IconName::XCircle, danger_color(cx)),
        };

        h_flex()
            .min_w_0()
            .px(BANNER_PADDING_X)
            .py(BANNER_PADDING_Y)
            .gap(BANNER_ACTION_GAP)
            .when(self.wrap_content, |this| this.flex_wrap())
            .items_start()
            .justify_between()
            .rounded(GLASS_RADIUS_MEDIUM)
            .bg(color.opacity(BANNER_FILL_OPACITY))
            .child(
                h_flex()
                    .items_start()
                    .min_w_0()
                    .flex_1()
                    .when(self.wrap_content, |this| {
                        this.flex_basis(gpui::Length::Auto)
                    })
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .h(window.line_height())
                            .flex_shrink_0()
                            .child(Icon::new(icon).color(Color::Custom(color))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .when(self.wrap_content, |this| {
                                this.flex_basis(gpui::Length::Auto)
                            })
                            .children(self.children),
                    ),
            )
            // A control higher than the line must neither move the text nor make the
            // banner higher, so it is centered on the first line.
            .children(self.action_slot.map(|action| {
                h_flex()
                    .flex_shrink_0()
                    .when(!self.wrap_content, |this| this.h(window.line_height()))
                    .child(action)
            }))
    }
}

impl Component for Banner {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "A note on top of the content it is about. Its colour says how serious it is, its words \
        what happened and what to do."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let example = |name: &'static str, severity, text: &'static str| {
            single_example(
                name,
                Banner::new()
                    .severity(severity)
                    .child(Label::new(text))
                    .into_any_element(),
            )
        };
        v_flex()
            .child(
                example_group_with_title(
                    "Severities",
                    vec![
                        example(
                            "Info",
                            Severity::Info,
                            "This project has settings of its own",
                        ),
                        example("Success", Severity::Success, "All conflicts are resolved"),
                        example(
                            "Warning",
                            Severity::Warning,
                            "Some branches could not be loaded",
                        ),
                        example(
                            "Error",
                            Severity::Error,
                            "These keys already belong to another action",
                        ),
                    ],
                )
                .vertical(),
            )
            .child(
                example_group_with_title(
                    "With an action",
                    vec![
                        single_example(
                            "One line",
                            Banner::new()
                                .severity(Severity::Warning)
                                .child(Label::new("Your settings are out of date"))
                                .action_slot(
                                    Button::new("update", "Update").size(ButtonSize::Medium),
                                )
                                .into_any_element(),
                        ),
                        single_example(
                            "With an explanation",
                            Banner::new()
                                .severity(Severity::Error)
                                .child(Label::new("Failed to load your settings"))
                                .child(
                                    Label::new("Line 12: expected a comma")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                                .action_slot(
                                    Button::new("open", "Open settings.json")
                                        .style(ButtonStyle::Secondary)
                                        .size(ButtonSize::Medium),
                                )
                                .into_any_element(),
                        ),
                    ],
                )
                .vertical(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "banner_tests.rs"]
mod tests;
