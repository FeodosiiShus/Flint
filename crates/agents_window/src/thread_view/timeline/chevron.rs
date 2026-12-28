use gpui::{AnyElement, Hsla, SharedString, px, svg};
use ui::prelude::*;

pub(super) fn step_chevron(
    group: SharedString,
    icon: IconName,
    muted: Hsla,
    active: Hsla,
) -> AnyElement {
    svg()
        .path(icon.path())
        .size(px(16.))
        .flex_none()
        .text_color(muted)
        .group_hover(group, |style| style.text_color(active))
        .into_any_element()
}
