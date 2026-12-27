use crate::{PopupRowMetrics, PopupRowStyle, prelude::*, window_fills};
use component::{Component, ComponentScope, example_group, single_example};

#[derive(IntoElement, RegisterComponent)]
pub struct ListSubHeader {
    label: SharedString,
    start_slot: Option<IconName>,
    end_slot: Option<AnyElement>,
    inset: bool,
    selected: bool,
}

impl ListSubHeader {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            start_slot: None,
            end_slot: None,
            inset: false,
            selected: false,
        }
    }

    pub fn left_icon(mut self, left_icon: Option<IconName>) -> Self {
        self.start_slot = left_icon;
        self
    }

    pub fn end_slot(mut self, end_slot: AnyElement) -> Self {
        self.end_slot = Some(end_slot);
        self
    }

    pub fn inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }
}

impl Toggleable for ListSubHeader {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for ListSubHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Inset like the rows below it, so that it stands above their content.
        let row = PopupRowMetrics::for_style(PopupRowStyle::List);
        h_flex()
            .flex_1()
            .w_full()
            .relative()
            .pb(DynamicSpacing::Base04.rems(cx))
            .map(|this| match self.inset {
                true => this.px(row.pill_inset_x),
                false => this.px(DynamicSpacing::Base02.rems(cx)),
            })
            .child(
                h_flex()
                    .h_5()
                    .flex_1()
                    .w_full()
                    .gap_1()
                    .justify_between()
                    .when(self.inset, |this| this.px(row.content_padding_x))
                    .when(self.selected, |this| {
                        this.rounded(row.pill_radius).bg(window_fills(cx).open)
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .children(
                                self.start_slot.map(|i| {
                                    Icon::new(i).color(Color::Muted).size(IconSize::Small)
                                }),
                            )
                            .child(
                                Label::new(self.label.clone())
                                    .color(Color::Muted)
                                    .size(LabelSize::Small),
                            ),
                    )
                    .children(self.end_slot),
            )
    }
}

impl Component for ListSubHeader {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "A sub-header component for organizing list content into subsections \
        with optional icons and end slots."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let header = || ListSubHeader::new("Recent").inset(true);
        let example = |name: &'static str, header: ListSubHeader| {
            single_example(
                name,
                v_flex()
                    .w_full()
                    .child(header)
                    .child(
                        crate::ListItem::new(name)
                            .inset(true)
                            .child(Label::new("web-app")),
                    )
                    .into_any_element(),
            )
            .width(px(200.))
        };
        example_group(vec![
            example("Above its rows", header()),
            example("With an icon", header().left_icon(Some(IconName::Folder))),
            example(
                "With a number",
                header().end_slot(
                    Label::new("3")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ),
            ),
            example("Selected", header().toggle_state(true)),
        ])
        .into_any_element()
    }
}
