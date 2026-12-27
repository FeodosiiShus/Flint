use gpui::SharedString;
use ui::{Button, ButtonSize, ButtonStyle, Color, IconName, IconSize, prelude::*};

use crate::design;

pub(super) fn option_trigger(id: &'static str, label: SharedString) -> Button {
    option_trigger_colored(id, label, Color::Default)
}

pub(crate) fn option_trigger_colored(
    id: &'static str,
    label: SharedString,
    color: Color,
) -> Button {
    Button::new(id, label)
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Medium)
        .horizontal_padding(px(8.), px(8.))
        .natural_width()
        .truncate(true)
        .color(color)
        .icon_gap(design::CHEVRON_GAP)
        .end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
}

pub(crate) fn model_trigger(id: &'static str, label: SharedString, with_chevron: bool) -> Button {
    let button = Button::new(id, label)
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Medium)
        .horizontal_padding(px(8.), if with_chevron { px(8.) } else { px(0.) })
        .natural_width()
        .truncate(true)
        .color(Color::Default)
        .icon_gap(design::CHEVRON_GAP);
    if with_chevron {
        button.end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
    } else {
        button
    }
}
