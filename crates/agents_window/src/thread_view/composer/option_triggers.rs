use std::collections::HashSet;

use gpui::{AnyElement, App, Entity, Pixels, SharedString, TextRun, WeakEntity, Window};
use ui::{
    Button, ButtonSize, ButtonStyle, Color, ContextMenu, ContextMenuEntry, IconName, IconSize,
    Tooltip, prelude::*,
};

use crate::{
    design,
    text_style::AgentText,
    thread::{AgentThread, OptionCategory, ThreadOption},
    thread_view::model_picker::model_button_label,
};

pub(crate) type Controls = (Vec<AnyElement>, Vec<AnyElement>);

pub(crate) struct OptionTriggers {
    compact: HashSet<SharedString>,
}

impl OptionTriggers {
    pub(crate) fn new(
        composer: &super::ComposerArea,
        window: &Window,
        cx: &App,
        options: &[&ThreadOption],
    ) -> Self {
        let Some(room) = composer
            .column_width()
            .map(|column| column - (px(1.) + super::CONTROL_INSET) * 2.)
        else {
            return Self {
                compact: HashSet::new(),
            };
        };
        let rem_size = window.rem_size();
        let min_width = super::MIN_OPTION_WIDTH.to_pixels(rem_size);
        let compact_width = compact_trigger_width(window);
        let mut model_count = 0usize;
        let mut effort_count = 0usize;
        let mut entries: Vec<(&ThreadOption, Pixels)> = Vec::new();
        for option in options {
            match option.category {
                OptionCategory::Model => model_count += 1,
                OptionCategory::Thinking => {
                    effort_count += 1;
                    entries.push((*option, trigger_width(option, window, cx)));
                }
                OptionCategory::Mode | OptionCategory::Other => {
                    entries.push((*option, trigger_width(option, window, cx)));
                }
            }
        }
        let available = available_width(
            window,
            room,
            composer.context_usage(cx).is_some(),
            options.len(),
        );
        let mut compact_indices = HashSet::new();
        loop {
            let total = option_width_total(
                &entries,
                &compact_indices,
                model_count,
                effort_count,
                min_width,
                compact_width,
            );
            if total <= available {
                break;
            }
            let mut widest: Option<usize> = None;
            for (index, (_, width)) in entries.iter().enumerate() {
                if compact_indices.contains(&index) {
                    continue;
                }
                if widest.is_none_or(|best| *width > entries[best].1) {
                    widest = Some(index);
                }
            }
            let Some(index) = widest else {
                break;
            };
            compact_indices.insert(index);
        }
        let compact = compact_indices
            .into_iter()
            .filter_map(|index| entries.get(index).map(|(option, _)| option.id.clone()))
            .collect();
        Self { compact }
    }

    pub(crate) fn is_compact(&self, option: &ThreadOption) -> bool {
        self.compact.contains(&option.id)
    }
}

fn option_width_total(
    entries: &[(&ThreadOption, Pixels)],
    compact: &HashSet<usize>,
    model_count: usize,
    effort_count: usize,
    min_width: Pixels,
    compact_width: Pixels,
) -> Pixels {
    let mut left = px(0.);
    let mut left_count = 0usize;
    let mut right = px(0.);
    let mut right_count = model_count;
    if model_count > 1 {
        right += super::CONTROL_GAP * (model_count - 1) as f32;
    }
    for (index, (option, width)) in entries.iter().enumerate() {
        let width = if compact.contains(&index) {
            compact_width
        } else {
            *width
        };
        match option.category {
            OptionCategory::Thinking => {
                if right_count > 0 {
                    right += super::CONTROL_GAP;
                }
                right += width;
                right_count += 1;
            }
            OptionCategory::Mode | OptionCategory::Other => {
                if left_count > 0 {
                    left += super::CONTROL_GAP;
                }
                left += width;
                left_count += 1;
            }
            OptionCategory::Model => {}
        }
    }
    right += min_width * model_count as f32;
    right += design::EFFORT_PULL * effort_count as f32;
    right = right.max(min_width * (model_count + effort_count) as f32);
    left + right
}

fn available_width(
    window: &Window,
    room: Pixels,
    has_context: bool,
    option_count: usize,
) -> Pixels {
    let rem_size = window.rem_size();
    let options_width = super::MIN_OPTION_WIDTH.to_pixels(rem_size) * option_count as f32;
    let controls_width =
        super::COMPOSER_CONTROL_WIDTH.to_pixels(rem_size) * (1 + super::TRAILING_CONTROLS) as f32;
    if option_count > 0 && controls_width + options_width > room {
        return room - px(16.) - super::CONTROL_GAP * 2.;
    }
    let mut width = design::ROUND_BUTTON_SIDE + px(16.) + design::ROUND_BUTTON_SIDE;
    let mut items = 5usize;
    if has_context {
        width += design::ROUND_BUTTON_SIDE;
        items += 1;
    }
    width += super::CONTROL_GAP * (items - 1) as f32;
    room - width
}

pub(crate) fn option_trigger_name(option_name: &str, value: SharedString) -> SharedString {
    if option_name.is_empty() || !ambiguous_value(&value) {
        return value;
    }
    let prefix = option_name.split_whitespace().next().unwrap_or(option_name);
    format!("{prefix}: {value}").into()
}

pub(crate) fn option_trigger_label(option: &ThreadOption) -> SharedString {
    option_trigger_name(&option.name, option.current_name())
}

fn ambiguous_value(value: &str) -> bool {
    ["on", "off", "default", "standard"]
        .into_iter()
        .any(|word| value.eq_ignore_ascii_case(word))
}

pub(crate) fn option_menu_trigger(option: &ThreadOption, compact: bool, color: Color) -> Button {
    let label = option_trigger_label(option);
    if compact {
        let icon = match option.category {
            OptionCategory::Mode => IconName::Control,
            OptionCategory::Thinking => IconName::ToolThink,
            OptionCategory::Model | OptionCategory::Other => IconName::Sparkle,
        };
        Button::new("option-menu-trigger", "")
            .style(ButtonStyle::Ghost)
            .size(ButtonSize::Medium)
            .horizontal_padding(px(8.), px(8.))
            .natural_width()
            .aria_label(label)
            .icon_gap(px(0.))
            .start_icon(Icon::new(icon).size(IconSize::Medium).color(color))
    } else {
        option_trigger_colored("option-menu-trigger", label, color)
    }
}

pub(crate) fn stored_model_trigger(thread: &AgentThread) -> Option<AnyElement> {
    let model = thread.stored_model()?;
    let full = model_button_label(&model.choices, &model.current).text();
    let shown = super::without_claude_prefix(full.clone());
    Some(
        div()
            .min_w_0()
            .debug_selector(|| "stored-model".into())
            .child(
                option_trigger("stored-model", shown)
                    .disabled(true)
                    .tooltip(Tooltip::text(full)),
            )
            .into_any_element(),
    )
}

pub(super) fn find_option<'a>(thread: &'a AgentThread, id: &str) -> Option<&'a ThreadOption> {
    thread.options.iter().find(|option| option.id == id)
}

pub(super) fn without_claude_prefix(label: SharedString) -> SharedString {
    match label.strip_prefix("Claude ") {
        Some(rest) => rest.to_string().into(),
        None => label,
    }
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
    text + px(8.) * 2. + design::CHEVRON_GAP + icon + px(2.)
}

fn compact_trigger_width(window: &Window) -> Pixels {
    let icon = IconSize::Medium.rems().to_pixels(window.rem_size());
    px(16.) + icon + px(2.)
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

pub(crate) fn option_menu(
    thread: &WeakEntity<AgentThread>,
    option_id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ContextMenu>> {
    let option = thread
        .read_with(cx, |thread, _| find_option(thread, option_id).cloned())
        .ok()
        .flatten()?;
    let thread = thread.clone();
    let option_id = option.id.clone();
    Some(choices_menu(
        option,
        move |value, cx| {
            thread
                .update(cx, |thread, cx| thread.set_option(&option_id, value, cx))
                .ok();
        },
        window,
        cx,
    ))
}

/// The list of an option's choices, with the current one marked.
pub(crate) fn choices_menu(
    option: ThreadOption,
    on_pick: impl Fn(SharedString, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    ContextMenu::build(window, cx, move |mut menu, _, _| {
        let mut group = None;
        for choice in option.choices {
            if choice.group.is_some() && choice.group != group {
                if group.is_some() {
                    menu = menu.separator();
                }
                group = choice.group.clone();
                if let Some(group) = &group {
                    menu = menu.header(group.clone());
                }
            }
            let on_pick = on_pick.clone();
            let is_current = choice.value == option.current;
            let mut entry = ContextMenuEntry::new(choice.name)
                .toggle(ui::IconPosition::Start, is_current)
                .handler(move |_, cx| on_pick(choice.value.clone(), cx));
            if let Some(description) = choice.description {
                entry = entry.detail(description);
            }
            menu = menu.item(entry);
        }
        menu
    })
}
