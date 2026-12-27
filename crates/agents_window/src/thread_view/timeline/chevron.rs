use gpui::{AnyElement, Hsla, SharedString, div, px};
use ui::prelude::*;

pub(super) fn step_chevron(
    group: SharedString,
    icon: IconName,
    muted: Hsla,
    active: Hsla,
) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .size(px(16.))
        .child(
            Icon::new(icon)
                .size(IconSize::Medium)
                .color(Color::Custom(muted)),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .child(
                    Icon::new(icon)
                        .size(IconSize::Medium)
                        .color(Color::Custom(active)),
                ),
        )
        .into_any_element()
}
