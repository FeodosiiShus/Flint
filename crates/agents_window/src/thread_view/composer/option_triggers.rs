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
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Compact)
        .truncate(true)
        .color(color)
        .icon_gap(design::CHEVRON_GAP)
        .end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
}

pub(super) fn model_trigger(id: &'static str, label: SharedString, with_chevron: bool) -> Button {
    let button = Button::new(id, label)
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Compact)
        .truncate(true)
        .color(Color::Default)
        .icon_gap(design::CHEVRON_GAP);
    if with_chevron {
        button.end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
    } else {
        button
    }
}
