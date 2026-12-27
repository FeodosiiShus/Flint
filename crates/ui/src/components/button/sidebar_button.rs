use gpui::{Action, AnyView, ClickEvent};

use crate::{
    SIDEBAR_BUTTON_HEIGHT, SIDEBAR_BUTTON_RADIUS, SIDEBAR_INSET, TOOLBAR_ICON_SIDE, danger_color,
    exact_icon_size, prelude::*, strong_text,
};

/// The button at the foot of a sidebar, as wide as the sidebar: `Tool windows`, `History`.
#[derive(IntoElement, RegisterComponent)]
pub struct SidebarButton {
    base: crate::ButtonLike,
    icon: IconName,
    label: SharedString,
    errors: usize,
    open: bool,
}

impl SidebarButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            base: crate::ButtonLike::new(id)
                .size(ButtonSize::Large)
                .height(SIDEBAR_BUTTON_HEIGHT.into())
                .corner_radius(SIDEBAR_BUTTON_RADIUS)
                .horizontal_padding(SIDEBAR_INSET, SIDEBAR_INSET)
                .full_width()
                .tab_index(0isize)
                .aria_label(label.clone()),
            icon,
            label,
            errors: 0,
            open: false,
        }
    }

    /// The red number at the right. Zero shows none.
    pub fn errors(mut self, errors: usize) -> Self {
        self.errors = errors;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.base = self.base.tooltip(tooltip);
        self
    }

    pub fn dispatches(self, action: Box<dyn Action>) -> Self {
        self.on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
    }
}

impl Toggleable for SidebarButton {
    fn toggle_state(mut self, open: bool) -> Self {
        self.open = open;
        self.base = self.base.toggle_state(open);
        self
    }
}

impl Clickable for SidebarButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.base = self.base.cursor_style(cursor_style);
        self
    }
}

/// The colour of what stands on a button at the foot of a sidebar. Dark themes say that what it
/// opens is open with the strong text colour, not by the fill alone, which hardly shows over a
/// background picture.
pub fn sidebar_button_color(open: bool, cx: &App) -> Color {
    if open && !cx.theme().appearance().is_light() {
        Color::Custom(strong_text(cx))
    } else {
        Color::Muted
    }
}

impl RenderOnce for SidebarButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let errors = (self.errors > 0).then(|| {
            Label::new(self.errors.to_string())
                .size(LabelSize::Small)
                .color(Color::Custom(danger_color(cx)))
        });
        let color = sidebar_button_color(self.open, cx);
        self.base.child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(SIDEBAR_INSET)
                .child(
                    Icon::new(self.icon)
                        .size(exact_icon_size(TOOLBAR_ICON_SIDE, window.rem_size()))
                        .color(color),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(self.label).color(color).truncate()),
                )
                .children(errors),
        )
    }
}

impl Component for SidebarButton {
    fn scope() -> ComponentScope {
        ComponentScope::Navigation
    }

    fn sort_name() -> &'static str {
        "ButtonSidebar"
    }

    fn description() -> &'static str {
        "The button at the foot of a sidebar, 32 px high."
    }

    fn preview(_: &mut Window, _: &mut App) -> AnyElement {
        let button = |id| SidebarButton::new(id, IconName::ToolWindows, "Tool windows");
        let example = |name: &'static str, button: SidebarButton| {
            single_example(name, button.into_any_element())
                .width(crate::SIDEBAR_WIDTH - SIDEBAR_INSET * 2.)
        };
        example_group(vec![
            example("Closed", button("closed")),
            example(
                "Closed, 2 errors in the project",
                button("errors").errors(2),
            ),
            example("Open", button("open").toggle_state(true).errors(2)),
            example("Mouse over it", button("hovered")).state(ExampleState::Hovered),
            example("Pressed", button("pressed")).state(ExampleState::Pressed),
            example("Keyboard focus", button("focused")).state(ExampleState::Focused),
        ])
        .into_any_element()
    }
}
