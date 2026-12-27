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
        .w_full()
        .pt(px(4.))
        .px(px(16.))
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new("inspector-file-spinner")),
        )
        .child(
            Label::new(text.into())
                .size(LabelSize::Default)
                .color(Color::Muted),
        )
}

pub(super) fn message(text: impl Into<SharedString>) -> impl IntoElement {
    h_flex().w_full().pt(px(4.)).px(px(16.)).child(
        Label::new(text.into())
            .size(LabelSize::Default)
            .color(Color::Muted),
    )
}
