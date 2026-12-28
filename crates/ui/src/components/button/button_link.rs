use gpui::{AnyView, ClickEvent, ElementId, IntoElement, Role, Window, prelude::*};

use crate::{ButtonLike, IconName, IconSize, link_color, prelude::*};

const FOCUS_PADDING: Pixels = px(4.);
const HEIGHT: Pixels = px(20.);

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
    id: Option<ElementId>,
    label: SharedString,
    label_size: LabelSize,
    label_color: Option<Color>,
    link: Option<String>,
    icon: Option<IconName>,
    no_icon: bool,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
    tab_index: Option<isize>,
    disabled: bool,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl ButtonLink {
    pub fn new(label: impl Into<SharedString>, link: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            label_size: LabelSize::Default,
            label_color: None,
            link: Some(link.into()),
            icon: None,
            no_icon: false,
            tooltip: None,
            tab_index: None,
            disabled: false,
            on_click: None,
        }
    }

    pub fn action(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: Some(id.into()),
            label: label.into(),
            label_size: LabelSize::Default,
            label_color: None,
            link: None,
            icon: None,
            no_icon: true,
            tooltip: None,
            tab_index: None,
            disabled: false,
            on_click: Some(Box::new(on_click)),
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
        self.label_color = Some(label_color);
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    pub fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.tab_index = Some(tab_index.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for ButtonLink {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.unwrap_or_else(|| {
            let link = self.link.as_deref().unwrap_or_default();
            SharedString::from(format!("{}-{}", self.label, link)).into()
        });
        let color = if self.disabled {
            Color::Disabled.color(cx)
        } else {
            self.label_color
                .map(|color| color.color(cx))
                .unwrap_or_else(|| link_color(cx))
        };

        let mut button = ButtonLike::new(id);
        // Room for the focus ring around the words, which stay where they are.
        button.base = button.base.mx(-FOCUS_PADDING);
        let link = button
            .horizontal_padding(FOCUS_PADDING, FOCUS_PADDING)
            .height(HEIGHT.into())
            .size(ButtonSize::None)
            .style(ButtonStyle::Transparent)
            .aria_role(Role::Link)
            .aria_label(self.label.clone())
            .tab_index(self.tab_index.unwrap_or(0isize))
            .disabled(self.disabled)
            .when_some(self.tooltip, |this, tooltip| this.tooltip(tooltip))
            .child(
                h_flex()
                    .gap(px(4.))
                    .when_some(self.icon, |this, icon| {
                        this.child(
                            Icon::new(icon)
                                .size(IconSize::Small)
                                .color(Color::Custom(color)),
                        )
                    })
                    .child(
                        Label::new(self.label)
                            .size(self.label_size)
                            .color(Color::Custom(color)),
                    )
                    .when(!self.no_icon, |this| {
                        this.child(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::Small)
                                .color(Color::Custom(color)),
                        )
                    }),
            )
            .when_some(self.link, |this, link| {
                this.on_click(move |_, _, cx| cx.open_url(&link))
            })
            .when_some(self.on_click, |this, on_click| this.on_click(on_click));
        div()
            // In a row, the negative margin of the focus ring leaves a link that is a flex item
            // of that row, or of a row in it, no width. A column measures it right.
            .debug_selector(|| "BUTTON_LINK".into())
            .flex()
            .flex_col()
            .flex_none()
            .child(link)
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
            single_example(
                "Small",
                link("Restore defaults")
                    .label_size(LabelSize::Small)
                    .into_any_element(),
            ),
            single_example(
                "Acts",
                ButtonLink::action("open-settings", "Open settings", |_, _, _| {})
                    .icon(IconName::Settings)
                    .into_any_element(),
            ),
        ])
        .into_any_element()
    }
}
