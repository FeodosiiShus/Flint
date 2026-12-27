use std::rc::Rc;

use gpui::{AnyView, ClickEvent, relative};

use crate::{
    ButtonLike, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, IconSize, prelude::*, raised_fill,
    strong_text,
};

const PART_GAP: Pixels = px(6.);
const FORM_TOOLBAR_HEIGHT: Pixels = px(22.);
const FORM_FIELD_HEIGHT: Pixels = px(28.);
const LARGE_FIELD_HEIGHT: Pixels = px(32.);
const TOOLBAR_SIDE_PADDING: Pixels = px(8.);
const FORM_SIDE_PADDING: Pixels = px(12.);

pub struct ButtonConfiguration {
    label: SharedString,
    icon: Option<IconName>,
    on_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    selected: bool,
    tooltip: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyView>>,
}

mod private {
    pub trait ToggleButtonStyle {}
}

pub trait ButtonBuilder: 'static + private::ToggleButtonStyle {
    fn into_configuration(self) -> ButtonConfiguration;
}

pub struct ToggleButtonSimple {
    label: SharedString,
    on_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    selected: bool,
    tooltip: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyView>>,
}

impl ToggleButtonSimple {
    pub fn new(
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            on_click: Box::new(on_click),
            selected: false,
            tooltip: None,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Rc::new(tooltip));
        self
    }
}

impl private::ToggleButtonStyle for ToggleButtonSimple {}

impl ButtonBuilder for ToggleButtonSimple {
    fn into_configuration(self) -> ButtonConfiguration {
        ButtonConfiguration {
            label: self.label,
            icon: None,
            on_click: self.on_click,
            selected: self.selected,
            tooltip: self.tooltip,
        }
    }
}

pub struct ToggleButtonWithIcon {
    label: SharedString,
    icon: IconName,
    on_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    selected: bool,
    tooltip: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyView>>,
}

impl ToggleButtonWithIcon {
    pub fn new(
        label: impl Into<SharedString>,
        icon: IconName,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon,
            on_click: Box::new(on_click),
            selected: false,
            tooltip: None,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Rc::new(tooltip));
        self
    }
}

impl private::ToggleButtonStyle for ToggleButtonWithIcon {}

impl ButtonBuilder for ToggleButtonWithIcon {
    fn into_configuration(self) -> ButtonConfiguration {
        ButtonConfiguration {
            label: self.label,
            icon: Some(self.icon),
            on_click: self.on_click,
            selected: self.selected,
            tooltip: self.tooltip,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum ToggleButtonGroupStyle {
    Transparent,
    Filled,
    Outlined,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ToggleButtonGroupSize {
    Default,
    Medium,
    Large,
    Custom(Rems),
}

#[derive(IntoElement)]
pub struct ToggleButtonGroup<T, const COLS: usize = 3, const ROWS: usize = 1>
where
    T: ButtonBuilder,
{
    group_name: SharedString,
    rows: [[T; COLS]; ROWS],
    style: ToggleButtonGroupStyle,
    size: ToggleButtonGroupSize,
    label_size: LabelSize,
    group_width: Option<DefiniteLength>,
    auto_width: bool,
    selected_index: usize,
    tab_index: Option<isize>,
}

impl<T: ButtonBuilder, const COLS: usize> ToggleButtonGroup<T, COLS> {
    pub fn single_row(group_name: impl Into<SharedString>, buttons: [T; COLS]) -> Self {
        Self {
            group_name: group_name.into(),
            rows: [buttons],
            style: ToggleButtonGroupStyle::Transparent,
            size: ToggleButtonGroupSize::Default,
            label_size: LabelSize::Small,
            group_width: None,
            auto_width: false,
            selected_index: 0,
            tab_index: None,
        }
    }
}

impl<T: ButtonBuilder, const COLS: usize> ToggleButtonGroup<T, COLS, 2> {
    pub fn two_rows(
        group_name: impl Into<SharedString>,
        first_row: [T; COLS],
        second_row: [T; COLS],
    ) -> Self {
        Self {
            group_name: group_name.into(),
            rows: [first_row, second_row],
            style: ToggleButtonGroupStyle::Transparent,
            size: ToggleButtonGroupSize::Default,
            label_size: LabelSize::Small,
            group_width: None,
            auto_width: false,
            selected_index: 0,
            tab_index: None,
        }
    }
}

impl<T: ButtonBuilder, const COLS: usize, const ROWS: usize> ToggleButtonGroup<T, COLS, ROWS> {
    pub fn style(mut self, style: ToggleButtonGroupStyle) -> Self {
        self.style = style;
        self
    }

    pub fn size(mut self, size: ToggleButtonGroupSize) -> Self {
        self.size = size;
        self
    }

    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    /// Makes the button group size itself to fit the content of the buttons,
    /// rather than filling the full width of its parent.
    pub fn auto_width(mut self) -> Self {
        self.auto_width = true;
        self
    }

    pub fn label_size(mut self, label_size: LabelSize) -> Self {
        self.label_size = label_size;
        self
    }

    /// Sets the tab index for the toggle button group.
    /// The tab index is set to the initial value provided, then the
    /// value is incremented by the number of buttons in the group.
    pub fn tab_index(mut self, tab_index: &mut isize) -> Self {
        self.tab_index = Some(*tab_index);
        *tab_index += (COLS * ROWS) as isize;
        self
    }
}

impl<T: ButtonBuilder, const COLS: usize, const ROWS: usize> FixedWidth
    for ToggleButtonGroup<T, COLS, ROWS>
{
    fn width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.group_width = Some(width.into());
        self
    }

    fn full_width(mut self) -> Self {
        self.group_width = Some(relative(1.));
        self
    }
}

#[derive(Clone, Copy)]
struct ToggleGroupMetrics {
    height: Pixels,
    corner_radius: Pixels,
    horizontal_padding: Pixels,
}

fn toggle_group_metrics(size: ToggleButtonGroupSize, rem_size: Pixels) -> ToggleGroupMetrics {
    match size {
        ToggleButtonGroupSize::Default => ToggleGroupMetrics {
            height: FORM_TOOLBAR_HEIGHT,
            corner_radius: GLASS_RADIUS_SMALL,
            horizontal_padding: TOOLBAR_SIDE_PADDING,
        },
        ToggleButtonGroupSize::Medium => ToggleGroupMetrics {
            height: FORM_FIELD_HEIGHT,
            corner_radius: GLASS_RADIUS_MEDIUM,
            horizontal_padding: FORM_SIDE_PADDING,
        },
        ToggleButtonGroupSize::Large => ToggleGroupMetrics {
            height: LARGE_FIELD_HEIGHT,
            corner_radius: GLASS_RADIUS_MEDIUM,
            horizontal_padding: FORM_SIDE_PADDING,
        },
        ToggleButtonGroupSize::Custom(height) => ToggleGroupMetrics {
            height: height.to_pixels(rem_size),
            corner_radius: GLASS_RADIUS_MEDIUM,
            horizontal_padding: FORM_SIDE_PADDING,
        },
    }
}

struct ToggleGroupRender {
    group_name: SharedString,
    label_size: LabelSize,
    auto_width: bool,
    selected_index: usize,
    tab_index: Option<isize>,
    group_width: Option<DefiniteLength>,
    metrics: ToggleGroupMetrics,
    columns: usize,
}

fn render_toggle_group<R, E>(
    render: ToggleGroupRender,
    _style: ToggleButtonGroupStyle,
    rows: R,
    cx: &App,
) -> AnyElement
where
    R: IntoIterator<Item = E>,
    E: IntoIterator<Item = ButtonConfiguration>,
{
    let ToggleGroupRender {
        group_name,
        label_size,
        auto_width,
        selected_index,
        tab_index,
        group_width,
        metrics,
        columns,
    } = render;
    let part_height = DefiniteLength::from(metrics.height);

    v_flex()
        .map(|this| {
            if let Some(width) = group_width {
                this.w(width)
            } else if auto_width {
                this
            } else {
                this.w_full()
            }
        })
        .rounded(metrics.corner_radius)
        .bg(raised_fill(cx))
        .children(rows.into_iter().enumerate().map(|(row_index, row)| {
            h_flex().children(row.into_iter().enumerate().map(|(col_index, button)| {
                let ButtonConfiguration {
                    label,
                    icon,
                    on_click,
                    selected,
                    tooltip,
                } = button;

                let entry_index = row_index * columns + col_index;
                let chosen = entry_index == selected_index || selected;
                let color = if chosen {
                    Color::Custom(strong_text(cx))
                } else {
                    Color::Muted
                };
                let entry = ButtonLike::new((group_name.clone(), entry_index))
                    .fades_selection()
                    .when(!auto_width, |this| this.full_width())
                    .horizontal_padding(px(0.), px(0.))
                    .corner_radius(metrics.corner_radius)
                    .height(part_height)
                    .when_some(tab_index, |this, tab_index| {
                        this.tab_index(tab_index + entry_index as isize)
                    })
                    .toggle_state(chosen)
                    .child(
                        h_flex()
                            .w_full()
                            .px(metrics.horizontal_padding)
                            .gap(PART_GAP)
                            .justify_center()
                            .flex_none()
                            .when_some(icon, |this, icon| {
                                this.child(Icon::new(icon).size(IconSize::Medium).color(color))
                            })
                            .child(Label::new(label).size(label_size).color(color)),
                    )
                    .when_some(tooltip, |this, tooltip| {
                        this.tooltip(move |window, cx| tooltip(window, cx))
                    })
                    .on_click(on_click);
                div()
                    .when(!auto_width, |this| this.flex_1().min_w_0())
                    .child(entry)
                    .into_any_element()
            }))
        }))
        .into_any_element()
}

impl<T: ButtonBuilder, const COLS: usize, const ROWS: usize> RenderOnce
    for ToggleButtonGroup<T, COLS, ROWS>
{
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rows = self
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(ButtonBuilder::into_configuration));
        render_toggle_group(
            ToggleGroupRender {
                group_name: self.group_name,
                label_size: self.label_size,
                auto_width: self.auto_width,
                selected_index: self.selected_index,
                tab_index: self.tab_index,
                group_width: self.group_width,
                metrics: toggle_group_metrics(self.size, window.rem_size()),
                columns: COLS,
            },
            self.style,
            rows,
            cx,
        )
    }
}

#[derive(IntoElement)]
pub struct DynamicToggleButtonGroup {
    group_name: SharedString,
    buttons: Vec<ToggleButtonSimple>,
    style: ToggleButtonGroupStyle,
    size: ToggleButtonGroupSize,
    label_size: LabelSize,
    group_width: Option<DefiniteLength>,
    auto_width: bool,
    selected_index: usize,
    tab_index: Option<isize>,
}

impl DynamicToggleButtonGroup {
    pub fn new(group_name: impl Into<SharedString>, buttons: Vec<ToggleButtonSimple>) -> Self {
        Self {
            group_name: group_name.into(),
            buttons,
            style: ToggleButtonGroupStyle::Transparent,
            size: ToggleButtonGroupSize::Default,
            label_size: LabelSize::Small,
            group_width: None,
            auto_width: false,
            selected_index: 0,
            tab_index: None,
        }
    }

    pub fn style(mut self, style: ToggleButtonGroupStyle) -> Self {
        self.style = style;
        self
    }

    pub fn size(mut self, size: ToggleButtonGroupSize) -> Self {
        self.size = size;
        self
    }

    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    pub fn auto_width(mut self) -> Self {
        self.auto_width = true;
        self
    }

    pub fn label_size(mut self, label_size: LabelSize) -> Self {
        self.label_size = label_size;
        self
    }

    pub fn tab_index(mut self, tab_index: &mut isize) -> Self {
        self.tab_index = Some(*tab_index);
        *tab_index += self.buttons.len() as isize;
        self
    }
}

impl FixedWidth for DynamicToggleButtonGroup {
    fn width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.group_width = Some(width.into());
        self
    }

    fn full_width(mut self) -> Self {
        self.group_width = Some(relative(1.));
        self
    }
}

impl RenderOnce for DynamicToggleButtonGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let columns = self.buttons.len();
        let rows = std::iter::once(
            self.buttons
                .into_iter()
                .map(ButtonBuilder::into_configuration),
        );
        render_toggle_group(
            ToggleGroupRender {
                group_name: self.group_name,
                label_size: self.label_size,
                auto_width: self.auto_width,
                selected_index: self.selected_index,
                tab_index: self.tab_index,
                group_width: self.group_width,
                metrics: toggle_group_metrics(self.size, window.rem_size()),
                columns,
            },
            self.style,
            rows,
            cx,
        )
    }
}

fn register_toggle_button_group() {
    component::register_component::<ToggleButtonGroup<ToggleButtonSimple>>();
}

component::__private::inventory::submit! {
    component::ComponentFn::new(register_toggle_button_group)
}

impl<T: ButtonBuilder, const COLS: usize, const ROWS: usize> Component
    for ToggleButtonGroup<T, COLS, ROWS>
{
    fn name() -> &'static str {
        "ToggleButtonGroup"
    }

    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "One of a few choices, all of them visible. The chosen one has a fill."
    }

    fn sort_name() -> &'static str {
        "ButtonToggle"
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let simple = |id: &'static str, chosen| {
            ToggleButtonGroup::single_row(
                id,
                ["File", "Project", "Everywhere"]
                    .map(|label| ToggleButtonSimple::new(label, |_, _, _| {})),
            )
            .selected_index(chosen)
            .size(ToggleButtonGroupSize::Medium)
            .label_size(LabelSize::Default)
            .auto_width()
        };
        let mut tab_index = 0;
        v_flex()
            .child(example_group_with_title(
                "Words",
                vec![
                    single_example("First chosen", simple("first", 0).into_any_element()),
                    single_example("Last chosen", simple("last", 2).into_any_element()),
                    single_example("Mouse over one", simple("hovered", 0).into_any_element())
                        .state(ExampleState::Hovered),
                    single_example(
                        "Keyboard focus",
                        simple("focused", 0)
                            .tab_index(&mut tab_index)
                            .into_any_element(),
                    )
                    .state(ExampleState::Focused),
                ],
            ))
            .child(example_group_with_title(
                "With icons",
                vec![
                    single_example(
                        "28 px",
                        ToggleButtonGroup::single_row(
                            "icons",
                            [
                                ToggleButtonWithIcon::new("List", IconName::ListTree, |_, _, _| {}),
                                ToggleButtonWithIcon::new("Text", IconName::File, |_, _, _| {}),
                            ],
                        )
                        .size(ToggleButtonGroupSize::Medium)
                        .label_size(LabelSize::Default)
                        .auto_width()
                        .into_any_element(),
                    ),
                    single_example(
                        "22 px, in a toolbar",
                        ToggleButtonGroup::single_row(
                            "small",
                            ["Unified", "Split"]
                                .map(|label| ToggleButtonSimple::new(label, |_, _, _| {})),
                        )
                        .auto_width()
                        .into_any_element(),
                    ),
                ],
            ))
            .child(example_group_with_title(
                "Two rows",
                vec![
                    single_example(
                        "As wide as its place",
                        ToggleButtonGroup::two_rows(
                            "rows",
                            ["Monday", "Tuesday", "Wednesday"]
                                .map(|label| ToggleButtonSimple::new(label, |_, _, _| {})),
                            ["Thursday", "Friday", "Weekend"]
                                .map(|label| ToggleButtonSimple::new(label, |_, _, _| {})),
                        )
                        .selected_index(4)
                        .size(ToggleButtonGroupSize::Medium)
                        .into_any_element(),
                    )
                    .width(px(320.)),
                ],
            ))
            .into_any_element()
    }
}
