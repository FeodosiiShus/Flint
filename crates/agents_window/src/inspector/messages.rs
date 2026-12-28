use std::ops::Range;

use ui::{DENSE_ROW_HEIGHT, SIDEBAR_INSET, Spinner, TREE_INDENT, prelude::*};

pub(super) fn tree_indent(depth: usize) -> Pixels {
    SIDEBAR_INSET * 2. + TREE_INDENT * depth as f32
}

pub(super) fn tree_message(text: impl Into<SharedString>, depth: usize) -> impl IntoElement {
    h_flex()
        .flex_none()
        .w_full()
        .h(DENSE_ROW_HEIGHT)
        .items_center()
        .pl(tree_indent(depth))
        .child(
            Label::new(text.into())
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
}

pub(super) fn tree_loading(text: impl Into<SharedString>, depth: usize) -> impl IntoElement {
    h_flex()
        .flex_none()
        .w_full()
        .h(DENSE_ROW_HEIGHT)
        .items_center()
        .pl(tree_indent(depth))
        .gap(px(8.))
        .debug_selector(|| "inspector-tree-loading".into())
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new("inspector-tree-spinner")),
        )
        .child(
            Label::new(text.into())
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
}

pub(super) fn loading_message(text: impl Into<SharedString>) -> impl IntoElement {
    h_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(Spinner::new("inspector-file-spinner"))
        .child(
            Label::new(text.into())
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
}

pub(super) fn message(text: impl Into<SharedString>) -> impl IntoElement {
    h_flex()
        .size_full()
        .items_center()
        .justify_center()
        .px(px(16.))
        .child(Label::new(text.into()).size(LabelSize::Default))
}

pub(super) fn status_letter(status: Color) -> &'static str {
    match status {
        Color::Created => "A",
        Color::Deleted => "D",
        _ => "M",
    }
}

pub(super) fn status_label(status: Color) -> impl IntoElement {
    div().flex_none().w(px(12.)).flex().justify_center().child(
        Label::new(status_letter(status))
            .size(LabelSize::Small)
            .color(status),
    )
}

fn fold(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

pub(super) fn match_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let wanted = query
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(fold)
        .collect::<Vec<_>>();
    if wanted.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let characters = text.char_indices().collect::<Vec<_>>();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index + wanted.len() <= characters.len() {
        let matches = characters[index..index + wanted.len()]
            .iter()
            .zip(&wanted)
            .all(|((_, character), wanted)| fold(*character) == *wanted);
        if matches {
            let start = characters[index].0;
            let last = characters[index + wanted.len() - 1];
            ranges.push(start..last.0 + last.1.len_utf8());
            index += wanted.len();
        } else {
            index += 1;
        }
    }
    if !ranges.is_empty() {
        return ranges;
    }
    let mut cursor = 0;
    for wanted in wanted {
        let Some(offset) = characters[cursor..]
            .iter()
            .position(|(_, character)| fold(*character) == wanted)
        else {
            return Vec::new();
        };
        let at = cursor + offset;
        let start = characters[at].0;
        ranges.push(start..start + characters[at].1.len_utf8());
        cursor = at + 1;
    }
    ranges
}
