use gpui::{IntoElement, Window, prelude::*};

use crate::{ButtonLike, prelude::*};

const FOCUS_PADDING: Pixels = px(4.);
const HEIGHT: Pixels = px(22.);

/// Text that opens a page, with an arrow because it leaves the app.
///
/// # Usage Example
///
/// ```
/// use ui::ButtonLink;
///
/// let button_link = ButtonLink::new("Click me", "https://example.com");
/// ```
#[derive(IntoElement, RegisterComponent)]
pub struct ButtonLink {
    label: SharedString,
    label_size: LabelSize,
    label_color: Color,
    link: String,
    no_icon: bool,
}

impl ButtonLink {
    pub fn new(label: impl Into<SharedString>, link: impl Into<String>) -> Self {
        Self {
            link: link.into(),
            label: label.into(),
            label_size: LabelSize::Default,
            label_color: Color::Accent,
            no_icon: false,
        }
    }

    pub fn no_icon(mut self, no_icon: bool) -> Self {
        self.no_icon = no_icon;
        self
    }

    pub fn label_size(mut self, label_size: LabelSize) -> Self {
        self.label_size = label_size;
        self
    }

    pub fn label_color(mut self, label_color: Color) -> Self {
        self.label_color = label_color;
        self
    }
}

impl RenderOnce for ButtonLink {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = SharedString::from(format!("{}-{}", self.label, self.link));

        let mut button = ButtonLike::new(id.clone());
        // Room for the focus ring around the words, which stay where they are.
        button.base = button.base.mx(-FOCUS_PADDING);
        button
            .horizontal_padding(FOCUS_PADDING, FOCUS_PADDING)
            .height(HEIGHT.into())
            .size(ButtonSize::None)
            .style(ButtonStyle::Transparent)
            .aria_role(gpui::Role::Link)
            .aria_label(self.label.clone())
            .tab_index(0isize)
            .child(
                h_flex()
                    .group(id.clone())
                    .gap_0p5()
                    .child(
                        div()
                            .border_b_1()
                            .border_color(gpui::transparent_black())
                            .group_hover(id, |this| this.border_color(self.label_color.color(cx)))
                            .child(
                                Label::new(self.label)
                                    .size(self.label_size)
                                    .color(self.label_color),
                            ),
                    )
                    .when(!self.no_icon, |this| {
                        this.child(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::Small)
                                .color(self.label_color),
                        )
                    }),
            )
            .on_click(move |_, _, cx| cx.open_url(&self.link))
            .into_any_element()
    }
}

impl Component for ButtonLink {
    fn scope() -> ComponentScope {
        ComponentScope::Navigation
    }

    fn sort_name() -> &'static str {
        "ButtonLink"
    }

    fn description() -> &'static str {
        "Opens a page. The arrow says that it leaves the app."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let link = |label: &'static str| ButtonLink::new(label, "https://example.com");
        example_group(vec![
            single_example("Rest", link("Read the documentation").into_any_element()),
            single_example("Mouse over it", link("Release notes").into_any_element())
                .state(ExampleState::Hovered),
            single_example(
                "Keyboard focus",
                link("Report a problem").into_any_element(),
            )
            .state(ExampleState::Focused),
            single_example(
                "Stays in the app",
                link("Open settings").no_icon(true).into_any_element(),
            ),
        ])
        .into_any_element()
    }
}
