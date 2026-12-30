use gpui::{AnyView, ClickEvent};

use crate::{
    ActionGroup, ActionGroupButton, ButtonLike, IslandMetrics, SIDEBAR_INSET,
    TITLE_ROW_ITEM_HEIGHT, TITLE_ROW_ITEM_RADIUS, TITLE_ROW_MIN_GAP, TITLE_ROW_PLAIN_ICON_SIDE,
    exact_icon_size, prelude::*, strong_text,
};

const DETAIL_SHRINK_FACTOR: f32 = 0.01;

/// What a window or a panel shows, at the left of its title row: larger and stronger than the
/// text around it. It gets as narrow as its icon, so that the actions beside it always stay.
#[derive(IntoElement, RegisterComponent)]
pub struct RowTitle {
    base: ButtonLike,
    icon: IconName,
    title: SharedString,
    detail: Option<SharedString>,
    detail_selector: Option<SharedString>,
    disabled: bool,
}

impl RowTitle {
    pub fn new(id: impl Into<ElementId>, icon: IconName, title: impl Into<SharedString>) -> Self {
        let title = title.into();
        Self {
            base: ButtonLike::new(id)
                .height(TITLE_ROW_ITEM_HEIGHT.into())
                .corner_radius(TITLE_ROW_ITEM_RADIUS)
                .horizontal_padding(SIDEBAR_INSET, SIDEBAR_INSET)
                .shrinkable()
                .tab_index(0isize)
                .aria_label(title.clone()),
            icon,
            title,
            detail: None,
            detail_selector: None,
            disabled: false,
        }
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.base = self.base.tooltip(tooltip);
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn detail_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.detail_selector = Some(selector.into());
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.base = self.base.aria_label(label);
        self
    }
}

impl Toggleable for RowTitle {
    /// Whether the list that the title opens is open.
    fn toggle_state(mut self, open: bool) -> Self {
        self.base = self.base.toggle_state(open);
        self
    }
}

impl Disableable for RowTitle {
    /// Nothing is chosen that could have a title.
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.base = self.base.disabled(disabled);
        self
    }
}

impl Clickable for RowTitle {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.base = self.base.cursor_style(cursor_style);
        self
    }
}

impl RenderOnce for RowTitle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (icon_color, title_color) = if self.disabled {
            (Color::Disabled, Color::Disabled)
        } else {
            (Color::Default, Color::Custom(strong_text(cx)))
        };
        let icon_side = TITLE_ROW_PLAIN_ICON_SIDE;
        let title = Label::new(self.title).color(title_color).truncate();
        let detail_color = if self.disabled {
            Color::Disabled
        } else {
            Color::Muted
        };
        self.base.child(
            h_flex()
                .min_w_0()
                .gap(SIDEBAR_INSET)
                .child(
                    div().flex_none().child(
                        Icon::new(self.icon)
                            .size(exact_icon_size(icon_side, window.rem_size()))
                            .color(icon_color),
                    ),
                )
                .child(div().min_w_0().child(title))
                .when_some(self.detail, |this, detail| {
                    this.child(
                        div()
                            .min_w_0()
                            .flex_shrink(DETAIL_SHRINK_FACTOR)
                            .ml(SIDEBAR_INSET)
                            .when_some(self.detail_selector.clone(), |this, selector| {
                                this.debug_selector(move || selector.to_string())
                            })
                            .child(
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(detail_color)
                                    .truncate(),
                            ),
                    )
                }),
        )
    }
}

/// How a title row stands in its window, drawn by the preview only.
#[derive(Clone, Copy)]
struct Sample {
    name: &'static str,
    width: Pixels,
    title: &'static str,
    detail: Option<&'static str>,
    traffic_lights: bool,
    sidebar: bool,
    panel_open: bool,
    files_open: bool,
    session: bool,
}

impl Sample {
    fn draw(self, cx: &App) -> AnyElement {
        let button = |id: &'static str, icon, label: &'static str| {
            ActionGroupButton::new(example_id(id, self.name), icon, label).disabled(!self.session)
        };
        let actions = ActionGroup::new()
            .child(
                button("review", IconName::FileDiff, "Review Changes")
                    .count(if self.session { 5 } else { 0 })
                    .toggle_state(self.panel_open),
            )
            .child(
                button("browse", IconName::FolderOpen, "Browse Files")
                    .toggle_state(self.files_open),
            )
            .child(button("open", IconName::ArrowUpRight, "Open in Editor"))
            .child(button("close", IconName::Close, "Close Session"));
        let window_buttons = h_flex().gap(px(9.)).pl(px(6.)).pr(px(10.)).children(
            [0xff5f57, 0xfebc2e, 0x28c840]
                .map(|color| div().size(px(14.)).rounded_full().bg(gpui::rgb(color))),
        );
        let start = h_flex()
            .flex_none()
            .h_full()
            .pl(SIDEBAR_INSET)
            .gap_1()
            .when(self.sidebar, |this| this.w(px(200.)))
            .when(self.traffic_lights, |this| this.child(window_buttons))
            .child(
                IconButton::new(
                    example_id("sidebar", self.name),
                    IconName::ThreadsSidebarLeftOpen,
                )
                .icon_color(Color::Muted),
            )
            .child(
                IconButton::new(example_id("new", self.name), IconName::Plus)
                    .icon_color(Color::Muted),
            );
        let row = h_flex()
            .h(px(40.))
            .pr(SIDEBAR_INSET)
            .child(start)
            .child(
                div()
                    .flex_initial()
                    .min_w_0()
                    .pl(IslandMetrics::current(cx).gap)
                    .child({
                        let mut title = RowTitle::new(
                            example_id("title", self.name),
                            IconName::Terminal,
                            self.title,
                        )
                        .disabled(!self.session);
                        if let Some(detail) = self.detail {
                            title = title.detail(detail);
                        }
                        title
                    }),
            )
            .child(div().flex_1().min_w(TITLE_ROW_MIN_GAP))
            .child(actions);
        let island = div()
            .flex_1()
            .h_full()
            .rounded_t(IslandMetrics::current(cx).corner_radius)
            .border_1()
            .border_b_0()
            .border_color(crate::separator_color(cx))
            .bg(cx.theme().colors().editor_background);
        single_example(
            self.name,
            v_flex()
                .w(self.width)
                .h(px(112.))
                .overflow_hidden()
                .bg(cx.theme().colors().title_bar_background)
                .child(row)
                .child(
                    h_flex()
                        .flex_1()
                        .px(IslandMetrics::current(cx).gap)
                        .when(self.sidebar, |this| {
                            this.child(div().w(px(194.)).flex_none())
                        })
                        .child(island),
                )
                .into_any_element(),
        )
        .into_any_element()
    }
}

impl Component for RowTitle {
    fn scope() -> ComponentScope {
        ComponentScope::Navigation
    }

    fn sort_name() -> &'static str {
        "TitleRow"
    }

    fn description() -> &'static str {
        "The title row of a session: its title at the left, its actions in a group at the right."
    }

    fn preview(_: &mut Window, cx: &mut App) -> AnyElement {
        let wide = Sample {
            name: "On macOS, the window buttons at the left",
            width: px(896.),
            title: "Pull latest main branch",
            detail: None,
            traffic_lights: true,
            sidebar: true,
            panel_open: false,
            files_open: false,
            session: true,
        };
        let samples = [
            wide,
            Sample {
                name: "On Ubuntu, Changes and the files are open beside the conversation",
                traffic_lights: false,
                panel_open: true,
                files_open: true,
                ..wide
            },
            Sample {
                name: "Narrow and without the sidebar: the title is cut off, the actions stay",
                width: px(460.),
                title: "Compare the forecast of the two weather services for next week",
                sidebar: false,
                ..wide
            },
            Sample {
                name: "The agent is named beside the title",
                detail: Some("Claude Code"),
                ..wide
            },
            Sample {
                name: "No session is chosen",
                title: "No session",
                session: false,
                ..wide
            },
        ];
        let title = |state: &'static str| {
            RowTitle::new(
                example_id("state", state),
                IconName::Terminal,
                "Pull latest main",
            )
        };
        v_flex()
            .child(
                v_flex()
                    .gap_6()
                    .pb_6()
                    .children(samples.map(|sample| sample.draw(cx))),
            )
            .child(
                example_group_with_title(
                    "Title",
                    vec![
                        single_example("Rest", title("rest").into_any_element()),
                        single_example("Mouse over it", title("hovered").into_any_element())
                            .state(ExampleState::Hovered),
                        single_example("Pressed", title("pressed").into_any_element())
                            .state(ExampleState::Pressed),
                        single_example(
                            "The list of sessions is open",
                            title("open").toggle_state(true).into_any_element(),
                        ),
                        single_example("Keyboard focus", title("focused").into_any_element())
                            .state(ExampleState::Focused),
                    ],
                )
                .description("32 px high, 15 px semibold, icon 18 px."),
            )
            .child(
                example_group_with_title(
                    "Panel beside the conversation",
                    vec![
                        single_example(
                            "Find a file, expand, close",
                            panel_buttons("panel", IconName::Maximize, cx),
                        ),
                        single_example(
                            "Expanded: the same place brings it back",
                            panel_buttons("panel-expanded", IconName::Minimize, cx),
                        ),
                    ],
                )
                .description("In its row of tabs, 28 px each."),
            )
            .into_any_element()
    }
}

/// The end of the row of tabs of a panel, drawn by the preview only.
fn panel_buttons(id: &'static str, size_icon: IconName, cx: &App) -> AnyElement {
    let button = |name: &'static str, icon| {
        crate::tab_row_button(IconButton::new(example_id(id, name), icon), cx)
    };
    h_flex()
        .w(px(300.))
        .gap_1()
        .child(
            crate::PillTab::new(id)
                .toggle_state(true)
                .child(Icon::new(IconName::FileDiff).size(IconSize::Small))
                .child(Label::new("Changes")),
        )
        .child(button("find", IconName::Plus))
        .child(div().flex_1())
        .child(button("size", size_icon))
        .child(crate::CloseButton::new(
            example_id(id, "close"),
            crate::CloseButtonSize::Header,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TITLE_ROW_BUTTON_SIDE;
    use gpui::{Bounds, Context, Render, TestAppContext, VisualTestContext, size};

    struct Row;

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            h_flex()
                .w_full()
                .child(
                    div()
                        .debug_selector(|| "TITLE".into())
                        .flex_initial()
                        .min_w_0()
                        .child(RowTitle::new(
                            "title",
                            IconName::Terminal,
                            "A title that is far too long for a window as narrow as this one",
                        )),
                )
                .child(div().flex_1().min_w(TITLE_ROW_MIN_GAP))
                .child(
                    div().debug_selector(|| "ACTIONS".into()).flex_none().child(
                        ActionGroup::new()
                            .child(
                                ActionGroupButton::new("review", IconName::FileDiff, "Review")
                                    .count(12),
                            )
                            .child(ActionGroupButton::new(
                                "browse",
                                IconName::FolderOpen,
                                "Browse",
                            )),
                    ),
                )
        }
    }

    fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"))
    }

    #[gpui::test]
    fn a_narrow_row_cuts_the_title_and_keeps_the_actions(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| Row);
        let mut actions_width = None;
        for width in [900., 400., 220.] {
            cx.simulate_resize(size(px(width), px(200.)));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let title = bounds(cx, "TITLE");
            let actions = bounds(cx, "ACTIONS");
            assert_eq!(actions.right(), px(width), "the actions end the row");
            assert_eq!(actions.size.height, TITLE_ROW_BUTTON_SIDE);
            assert_eq!(title.size.height, TITLE_ROW_ITEM_HEIGHT);
            assert_eq!(
                *actions_width.get_or_insert(actions.size.width),
                actions.size.width,
                "the actions keep their width at {width}"
            );
            assert!(
                actions.left() - title.right() >= TITLE_ROW_MIN_GAP,
                "there is room to move the window by at {width}"
            );
        }
    }
}
