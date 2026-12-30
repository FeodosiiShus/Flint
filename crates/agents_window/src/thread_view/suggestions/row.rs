use gpui::{AnyElement, Context, SharedString, px};
use ui::{HighlightedLabel, LIST_ROW_HEIGHT, Label, LabelCommon, LabelSize, ListItem, prelude::*};

use super::{Completes, Suggestion};

fn hint_label(hint: SharedString) -> AnyElement {
    div()
        .max_w(px(160.))
        .min_w_0()
        .flex_none()
        .child(
            Label::new(hint)
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .truncate(),
        )
        .into_any_element()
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
    hint_inside_row: bool,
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
    let hint_on_line = if selected && hint_inside_row {
        None
    } else {
        hint.clone()
    };
    let line = h_flex()
        .h(LIST_ROW_HEIGHT)
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .child(label)
        .when_some(hint_on_line.clone(), |this, hint| {
            this.child(hint_label(hint))
        })
        .when_some(detail, |this, detail| this.child(detail_label(detail)));
    let mut row = ListItem::new(("composer-suggestion", index))
        .height(LIST_ROW_HEIGHT)
        .horizontal_padding(px(8.), px(8.))
        .rounded()
        .toggle_state(selected)
        .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
        .child(line)
        .on_click(
            cx.listener(move |this, _, window, cx| this.choose_suggestion(index, window, cx)),
        );
    if let Some(hint) = &hint_on_line {
        let hint = hint.clone();
        row = row.tooltip(move |_, cx| cx.new(|_| ui::Tooltip::new(hint.clone())).into());
    }
    let content: AnyElement = if selected && hint_inside_row {
        match &hint {
            Some(hint) => v_flex()
                .w_full()
                .min_w_0()
                .child(row)
                .child(
                    div()
                        .debug_selector(|| "suggestion-hint".into())
                        .px(px(8.))
                        .pb(px(8.))
                        .child(
                            Label::new(hint.clone())
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                )
                .into_any_element(),
            None => row.into_any_element(),
        }
    } else {
        row.into_any_element()
    };
    div()
        .debug_selector(move || format!("suggestion-{index}"))
        .w_full()
        .child(content)
        .into_any_element()
}
