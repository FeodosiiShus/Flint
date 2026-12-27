//! The line that says what the agent is doing.

use super::*;

pub(in crate::thread_view) fn activity_line(
    id: impl Into<ElementId>,
    icon: AnyElement,
    label: SharedString,
    trailing: Option<AnyElement>,
    expanded: Option<bool>,
    command: bool,
    cx: &App,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .gap(px(8.))
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(if command {
            Label::new(label)
                .size(LabelSize::Small)
                .buffer_font(cx)
                .color(Color::Muted)
                .flex_1()
                .truncate()
        } else {
            Label::new(label)
                .size(LabelSize::Default)
                .color(Color::Muted)
                .flex_1()
                .truncate()
        })
        .children(trailing)
        .children(expanded.map(|expanded| {
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::Medium)
            .color(Color::Placeholder)
        }))
}
