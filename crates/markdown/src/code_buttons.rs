use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, ClipboardItem, ElementId, Entity};
use ui::{CopyButton, IconButton, Tooltip, prelude::*};
use util::ResultExt;

use crate::{Markdown, MarkdownElement};

/// A button of the view's own for a code block, given where the block starts and the Markdown from
/// the line it starts on.
pub(crate) type CodeBlockButton = Box<dyn Fn(usize, &str, &App) -> Option<AnyElement>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CopyButtonVisibility {
    Hidden,
    AlwaysVisible,
    VisibleOnHover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapButtonVisibility {
    Hidden,
    AlwaysVisible,
    VisibleOnHover,
}

impl MarkdownElement {
    /// Puts what `button` makes beside the copy button of each code block.
    pub fn code_block_button(
        mut self,
        button: impl Fn(usize, &str, &App) -> Option<AnyElement> + 'static,
    ) -> Self {
        self.code_block_button = Some(Box::new(button));
        self
    }
}

pub(crate) fn render_wrap_code_block_button(
    id: usize,
    is_wrapped: bool,
    markdown: Entity<Markdown>,
) -> impl IntoElement {
    let (icon, tooltip) = if is_wrapped {
        (IconName::TextUnwrap, "Unwrap Content")
    } else {
        (IconName::TextWrap, "Wrap Content")
    };
    let button_id = ElementId::NamedChild(
        Arc::new(ElementId::from(("wrap-code-block", markdown.entity_id()))),
        id.to_string().into(),
    );

    IconButton::new(button_id, icon)
        .icon_size(IconSize::Small)
        .icon_color(Color::Muted)
        .tooltip(Tooltip::text(tooltip))
        .on_click(move |_event, _window, cx| {
            markdown.update(cx, |markdown, cx| {
                markdown.toggle_code_block_wrap(id);
                cx.notify();
            });
        })
}

pub(crate) fn render_code_block_fold_row(
    id: usize,
    line_count: usize,
    visible_lines: usize,
    folded: bool,
    markdown: Entity<Markdown>,
) -> impl IntoElement {
    let (icon, label) = if folded {
        (
            IconName::ChevronDown,
            format!(
                "Show {} more lines",
                line_count.saturating_sub(visible_lines)
            ),
        )
    } else {
        (IconName::ChevronUp, "Show less".to_string())
    };

    h_flex()
        .id(("code-block-fold", id))
        .debug_selector(move || format!("markdown-code-block-fold-{id}"))
        .h(px(28.))
        .gap(px(6.))
        .items_center()
        .line_height(relative(18. / 12.))
        .cursor_pointer()
        .child(
            Icon::new(icon)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
        .child(
            Label::new(label)
                .size(LabelSize::Custom(rems(12. / 15.)))
                .color(Color::Placeholder),
        )
        .on_click(move |_, _window, cx| {
            markdown.update(cx, |markdown, cx| {
                markdown.toggle_code_block_expanded(id);
                cx.notify();
            });
        })
}

pub(crate) fn render_copy_code_block_button(
    id: usize,
    code: String,
    markdown: Entity<Markdown>,
) -> impl IntoElement {
    let id = ElementId::NamedChild(
        Arc::new(ElementId::from((
            "copy-markdown-code",
            markdown.entity_id(),
        ))),
        id.to_string().into(),
    );

    CopyButton::new(id.clone(), code.clone()).custom_on_click({
        let markdown = markdown;
        move |_window, cx| {
            let id = id.clone();
            markdown.update(cx, |this, cx| {
                this.copied_code_blocks.insert(id.clone());

                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));

                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;

                    cx.update(|cx| {
                        this.update(cx, |this, cx| {
                            this.copied_code_blocks.remove(&id);
                            cx.notify();
                        })
                    })
                    .log_err();
                })
                .detach();
            });
        }
    })
}
