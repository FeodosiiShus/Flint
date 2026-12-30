use gpui::{AnyElement, Context, Pixels, SharedString, px};
use ui::{
    HighlightedLabel, LIST_ROW_HEIGHT, Label, LabelCommon, LabelSize, ListItem, TALL_ROW_HEIGHT,
    prelude::*,
};

use super::{Completes, Suggestion};

fn hint_label(hint: SharedString, tall: bool) -> Label {
    let label = Label::new(hint)
        .size(LabelSize::Small)
        .color(Color::Placeholder);
    if tall {
        label.line_clamp(2)
    } else {
        label.truncate()
    }
}

fn detail_label(detail: SharedString) -> Div {
    div().flex_1().min_w_0().child(
        Label::new(detail)
            .size(LabelSize::Small)
            .color(Color::Muted)
            .truncate(),
    )
}

pub(super) fn render_suggestion<T: Completes>(
    index: usize,
    item: &Suggestion,
    selected: bool,
    row_height: Pixels,
    cx: &mut Context<T>,
) -> AnyElement {
    let (icon, label, detail, hint): (
        IconName,
        AnyElement,
        Option<SharedString>,
        Option<SharedString>,
    ) = match item {
        Suggestion::Command(command) | Suggestion::CommandHint(command) => (
            IconName::Terminal,
            Label::new(command.invocation()).into_any_element(),
            Some(command.description.clone()).filter(|description| !description.is_empty()),
            command.hint.clone(),
        ),
        Suggestion::CommandOption(value) => (
            IconName::Terminal,
            Label::new(value.clone()).into_any_element(),
            None,
            None,
        ),
        Suggestion::Language(language) => (
            IconName::Code,
            Label::new(language.name.clone()).into_any_element(),
            Some(language.word.clone()),
            None,
        ),
        Suggestion::File { path, positions } => {
            let label = HighlightedLabel::new(path.clone(), positions.clone()).truncate_middle();
            let icon = if path.ends_with('/') {
                IconName::Folder
            } else {
                IconName::File
            };
            (icon, label.into_any_element(), None, None)
        }
        Suggestion::Model { value, name } => (
            IconName::Sparkle,
            Label::new(format!("^{value}")).into_any_element(),
            Some(name.clone()),
            None,
        ),
    };
    let tall = row_height == TALL_ROW_HEIGHT;
    let line = h_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .child(label)
        .when_some(hint.clone().filter(|_| !tall), |this, hint| {
            this.child(hint_label(hint, tall))
        })
        .when_some(detail, |this, detail| this.child(detail_label(detail)));
    let content: AnyElement = if tall {
        v_flex()
            .w_full()
            .min_w_0()
            .child(line)
            .when_some(hint.clone(), |this, hint| {
                this.child(hint_label(hint, tall))
            })
            .into_any_element()
    } else {
        line.h(LIST_ROW_HEIGHT).into_any_element()
    };
    let mut row = ListItem::new(("composer-suggestion", index))
        .height(row_height)
        .horizontal_padding(px(8.), px(8.))
        .rounded()
        .toggle_state(selected)
        .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
        .child(content)
        .on_click(
            cx.listener(move |this, _, window, cx| this.choose_suggestion(index, window, cx)),
        );
    if let Some(hint) = &hint {
        let hint = hint.clone();
        row = row.tooltip(move |_, cx| cx.new(|_| ui::Tooltip::new(hint.clone())).into());
    }
    div()
        .debug_selector(move || format!("suggestion-{index}"))
        .w_full()
        .child(row)
        .into_any_element()
}
