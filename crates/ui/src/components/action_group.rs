use gpui::{AnyElement, AnyView, BoxShadow, ClickEvent};
use smallvec::SmallVec;

use crate::{
    ACTION_GROUP_INSET, ButtonLike, HOVER_FILL_OPACITY, OPEN_FILL_OPACITY, PRESSED_FILL_OPACITY,
    TITLE_ROW_ICON_SIDE, TITLE_ROW_ITEM_HEIGHT, TITLE_ROW_ITEM_RADIUS, ToolbarWidgetColors,
    concentric_radius, exact_icon_size, glass_highlight, light_fill, prelude::*,
};

const BUTTON_PADDING: Pixels = px(7.);
const BUTTON_GAP: Pixels = px(2.);
const COUNT_GAP: Pixels = px(5.);
const LINE_HEIGHT: Pixels = px(16.);
const LINE_MARGIN: Pixels = px(2.);

/// The actions of a window or a panel as one piece of glass on the frame. The frame behind it is
/// blurred already, so the group needs a fill, a hairline and the light along its upper edge,
/// but no blur of its own.
#[derive(IntoElement, RegisterComponent)]
pub struct ActionGroup {
    children: SmallVec<[AnyElement; 4]>,
}

impl ActionGroup {
    pub fn new() -> Self {
        Self {
            children: SmallVec::new(),
        }
    }

    /// A line before the action that ends what the others work on, such as closing it.
    pub fn line(self) -> Self {
        self.child(
            div()
                .flex_none()
                .w_px()
                .h(LINE_HEIGHT)
                .mx(LINE_MARGIN)
                .child(GroupLine),
        )
    }
}

impl Default for ActionGroup {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(IntoElement)]
struct GroupLine;

impl RenderOnce for GroupLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div().size_full().bg(light_fill(PRESSED_FILL_OPACITY, cx))
    }
}

impl ParentElement for ActionGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for ActionGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let light = BoxShadow::new(px(0.), px(1.), glass_highlight()).inset();
        h_flex()
            .flex_none()
            .h(TITLE_ROW_ITEM_HEIGHT)
            // The border lies inside the inset.
            .px(ACTION_GROUP_INSET - px(1.))
            .gap(BUTTON_GAP)
            .rounded(TITLE_ROW_ITEM_RADIUS)
            .border_1()
            .border_color(ToolbarWidgetColors::on_frame(cx).hairline)
            .bg(light_fill(HOVER_FILL_OPACITY, cx))
            .shadow(vec![light])
            .children(self.children)
    }
}

/// An action in an [`ActionGroup`]: an icon of 18 px in a box of 32 × 28 px, with a number beside
/// it if there is something to count.
#[derive(IntoElement)]
pub struct ActionGroupButton {
    base: ButtonLike,
    icon: IconName,
    count: usize,
    disabled: bool,
    selected: bool,
}

impl ActionGroupButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        let height = TITLE_ROW_ITEM_HEIGHT - ACTION_GROUP_INSET * 2.;
        Self {
            base: ButtonLike::new(id)
                .height(height.into())
                .corner_radius(concentric_radius(TITLE_ROW_ITEM_RADIUS, ACTION_GROUP_INSET))
                .horizontal_padding(BUTTON_PADDING, BUTTON_PADDING)
                .tab_index(0isize)
                .aria_label(label),
            icon,
            count: 0,
            disabled: false,
            selected: false,
        }
    }

    /// The number beside the icon. Zero shows none.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.base = self.base.tooltip(tooltip);
        self
    }
}

impl Toggleable for ActionGroupButton {
    /// Whether what the action shows is open.
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self.base = self.base.toggle_state(selected);
        self
    }
}

impl Disableable for ActionGroupButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.base = self.base.disabled(disabled);
        self
    }
}

impl Clickable for ActionGroupButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.base = self.base.cursor_style(cursor_style);
        self
    }
}

impl RenderOnce for ActionGroupButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = if self.disabled {
            Color::Disabled
        } else if self.selected {
            Color::Default
        } else {
            Color::Muted
        };
        // One step stronger than elsewhere, because the group has a fill already.
        self.base
            .hover_background(light_fill(OPEN_FILL_OPACITY, cx))
            .open_background(light_fill(PRESSED_FILL_OPACITY, cx))
            .child(
                h_flex()
                    .gap(COUNT_GAP)
                    .child(
                        Icon::new(self.icon)
                            .size(exact_icon_size(TITLE_ROW_ICON_SIDE, window.rem_size()))
                            .color(color),
                    )
                    .when(self.count > 0, |this| {
                        this.child(Label::new(self.count.to_string()).color(color))
                    }),
            )
    }
}

impl Component for ActionGroup {
    fn scope() -> ComponentScope {
        ComponentScope::Navigation
    }

    fn description() -> &'static str {
        "The actions of a window or a panel, as one piece of glass at the right of its title."
    }

    fn preview(_: &mut Window, _: &mut App) -> AnyElement {
        let group = |state: &'static str, button: fn(ActionGroupButton) -> ActionGroupButton| {
            let review = ActionGroupButton::new(
                example_id("review", state),
                IconName::FileDiff,
                "Review Changes",
            )
            .count(5);
            ActionGroup::new()
                .child(button(review))
                .child(ActionGroupButton::new(
                    example_id("browse", state),
                    IconName::FolderOpen,
                    "Browse Files",
                ))
        };
        let one = |state: &'static str| {
            ActionGroup::new().child(ActionGroupButton::new(
                example_id("one", state),
                IconName::FolderOpen,
                "Browse Files",
            ))
        };
        v_flex()
            .child(
                example_group_with_title(
                    "States",
                    vec![
                        single_example("Rest", one("rest").into_any_element()),
                        single_example("Mouse over it", one("hovered").into_any_element())
                            .state(ExampleState::Hovered),
                        single_example("Pressed", one("pressed").into_any_element())
                            .state(ExampleState::Pressed),
                        single_example("Keyboard focus", one("focused").into_any_element())
                            .state(ExampleState::Focused),
                    ],
                )
                .description("Icon 18 px, box 32 × 28 px."),
            )
            .child(example_group_with_title(
                "With a number",
                vec![
                    single_example("Rest", group("rest", |button| button).into_any_element()),
                    single_example(
                        "Its panel is open",
                        group("open", |button| button.toggle_state(true)).into_any_element(),
                    ),
                    single_example(
                        "Can't be used",
                        group("disabled", |button| button.disabled(true)).into_any_element(),
                    ),
                    single_example(
                        "Nothing to count",
                        group("none", |button| button.count(0)).into_any_element(),
                    ),
                ],
            ))
            .into_any_element()
    }
}
