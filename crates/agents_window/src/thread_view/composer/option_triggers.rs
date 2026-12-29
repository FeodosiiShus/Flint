use gpui::{AnyElement, App, Pixels, SharedString, TextRun, Window};
use ui::{Button, ButtonSize, ButtonStyle, Color, IconName, IconSize, prelude::*};

use crate::{
    design,
    text_style::AgentText,
    thread::{OptionCategory, ThreadOption},
};

pub(crate) type Controls = (Vec<AnyElement>, Vec<AnyElement>);

pub(crate) fn option_trigger_name(option_name: &str, value: SharedString) -> SharedString {
    if option_name.is_empty() || !ambiguous_value(&value) {
        return value;
    }
    format!("{option_name}: {value}").into()
}

pub(crate) fn option_trigger_label(option: &ThreadOption) -> SharedString {
    if option.name == option.id {
        option.current_name()
    } else {
        option_trigger_name(&option.name, option.current_name())
    }
}

fn ambiguous_value(value: &str) -> bool {
    ["on", "off", "default", "standard"]
        .into_iter()
        .any(|word| value.eq_ignore_ascii_case(word))
}

pub(crate) fn effort_has_room(
    window: &Window,
    cx: &App,
    column: Option<Pixels>,
    options: &[&ThreadOption],
) -> bool {
    let Some(room) = column.map(|column| column - (px(1.) + super::CONTROL_INSET) * 2.) else {
        return true;
    };
    let mut left_width = px(0.);
    let mut left_count = 0usize;
    let mut right_count = 0usize;
    for option in options {
        match option.category {
            OptionCategory::Model | OptionCategory::Thinking => right_count += 1,
            OptionCategory::Mode | OptionCategory::Other => {
                if left_count > 0 {
                    left_width += super::CONTROL_GAP;
                }
                left_width += trigger_width(option, window, cx);
                left_count += 1;
            }
        }
    }
    let right_min = super::MIN_OPTION_WIDTH.to_pixels(window.rem_size()) * right_count as f32;
    left_width + right_min <= room
}

fn trigger_width(option: &ThreadOption, window: &Window, cx: &App) -> Pixels {
    let label = option_trigger_label(option);
    let run = TextRun {
        len: label.len(),
        font: AgentText::Body.font(cx),
        ..TextRun::default()
    };
    let text = window
        .text_system()
        .shape_line(label, AgentText::Body.size(cx), &[run], None)
        .width;
    let icon = IconSize::Medium.rems().to_pixels(window.rem_size());
    text + px(8.) * 2. + design::CHEVRON_GAP + icon
}

pub(crate) fn effort_trigger(menu: AnyElement) -> AnyElement {
    div()
        .min_w_0()
        .ml(design::EFFORT_PULL)
        .child(menu)
        .into_any_element()
}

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
