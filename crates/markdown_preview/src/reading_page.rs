//! The page a Markdown preview is read on.

use gpui::{InteractiveElement as _, IntoElement, ParentElement as _, div};

pub(crate) fn page(content: impl IntoElement) -> impl IntoElement {
    div()
        .debug_selector(|| "markdown-preview-page".into())
        .child(
            div()
                .debug_selector(|| "markdown-preview-text".into())
                .child(content),
        )
}
