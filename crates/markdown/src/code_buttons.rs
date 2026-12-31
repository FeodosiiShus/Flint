use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, App, ClipboardItem, ElementId, Entity};
use ui::{CopyButton, IconButton, Tooltip, prelude::*};
use util::ResultExt;

use crate::{Markdown, MarkdownElement, MarkdownElementBuilder, ParsedMarkdown, parser};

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

impl MarkdownElement {
    /// What a code block has beside its code: the buttons at its top right, and the note that
    /// says why a diagram is shown as code.
    pub(crate) fn push_code_block_buttons(
        &self,
        builder: &mut MarkdownElementBuilder,
        parsed_markdown: &ParsedMarkdown,
        range: &Range<usize>,
        (copy_button_visibility, wrap_button_visibility): (
            CopyButtonVisibility,
            WrapButtonVisibility,
        ),
        cx: &App,
    ) {
        let Some(block) = parsed_markdown.source().get(range.clone()) else {
            return;
        };
        let inner = parser::extract_code_block_content_range(block);
        let Some(content_range) = range
            .start
            .checked_add(inner.start)
            .zip(range.start.checked_add(inner.end))
            .map(|(start, end)| start..end)
        else {
            return;
        };
        let Some(code) = parsed_markdown
            .source()
            .get(content_range)
            .map(ToString::to_string)
        else {
            return;
        };
        let note = self.diagram_note(&code, range.start, cx);

        let own_button = self.code_block_button.as_ref().and_then(|own| {
            let source = parsed_markdown.source();
            // From the start of its line, with what a quote puts there.
            let line_end = source
                .get(..range.start)
                .and_then(|before| before.rfind('\n'));
            let line_start = line_end.map_or(0, |end| end + 1);
            let line_text = source.get(line_start..).unwrap_or("");
            own(range.start, line_text, cx)
        });
        if copy_button_visibility != CopyButtonVisibility::Hidden
            || wrap_button_visibility != WrapButtonVisibility::Hidden
            || own_button.is_some()
        {
            let any_hover = copy_button_visibility == CopyButtonVisibility::VisibleOnHover
                || wrap_button_visibility == WrapButtonVisibility::VisibleOnHover;
            let any_always = copy_button_visibility == CopyButtonVisibility::AlwaysVisible
                || wrap_button_visibility == WrapButtonVisibility::AlwaysVisible;
            let use_hover = any_hover && !any_always;
            let toggle = self.source_toggle(range.start, cx);
            builder.modify_current_div(|element| {
                let button_row = h_flex()
                    .gap(px(2.))
                    .absolute()
                    .rounded(ui::GLASS_RADIUS_SMALL)
                    .bg(cx.theme().colors().elevated_surface_background)
                    .top(px(6.))
                    .right(px(6.))
                    .when(use_hover, |this| this.visible_on_hover("code_block"))
                    .children(toggle)
                    .when(
                        wrap_button_visibility != WrapButtonVisibility::Hidden,
                        |this| {
                            let is_wrapped =
                                self.markdown.read(cx).is_code_block_wrapped(range.start);
                            this.child(render_wrap_code_block_button(
                                range.start,
                                is_wrapped,
                                self.markdown.clone(),
                            ))
                        },
                    )
                    .children(own_button)
                    .when(
                        copy_button_visibility != CopyButtonVisibility::Hidden,
                        |this| {
                            this.child(render_copy_code_block_button(
                                range.end,
                                code,
                                self.markdown.clone(),
                            ))
                        },
                    );
                element.child(button_row)
            });
        }
        if let Some(note) = note {
            builder.modify_current_div(|element| element.child(note));
        }
    }
}

fn render_wrap_code_block_button(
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{TestAppContext, size};

    use super::*;
    use crate::{CodeBlockRenderer, MarkdownElement, MarkdownStyle};

    #[gpui::test]
    fn code_block_buttons_render_for_a_block_with_cyrillic_and_emoji(cx: &mut TestAppContext) {
        struct TestWindow;

        impl Render for TestWindow {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }

        cx.update(|cx| {
            if !cx.has_global::<settings::SettingsStore>() {
                settings::init(cx);
            }
            if !cx.has_global::<theme::GlobalTheme>() {
                theme_settings::init(theme::LoadThemes::JustBase, cx);
            }
        });

        let seen_lines = Rc::new(RefCell::new(Vec::<String>::new()));
        let (_, cx) = cx.add_window_view(|_, _| TestWindow);
        let source = "текст 💡\n```rust\nlet строка = \"привет 💡\";\n```\n";
        let markdown = cx.new(|cx| Markdown::new(source.to_string().into(), None, None, cx));
        cx.run_until_parked();
        let seen = seen_lines.clone();
        let (rendered, _) = cx.draw(
            Default::default(),
            size(px(600.0), px(600.0)),
            |_window, _cx| {
                MarkdownElement::new(markdown, MarkdownStyle::default())
                    .code_block_button(move |_start, line, _cx| {
                        seen.borrow_mut().push(line.to_string());
                        None
                    })
                    .code_block_renderer(CodeBlockRenderer::Default {
                        copy_button_visibility: CopyButtonVisibility::Hidden,
                        wrap_button_visibility: WrapButtonVisibility::Hidden,
                        border: false,
                    })
            },
        );
        let text = rendered
            .text
            .lines
            .iter()
            .map(|line| line.layout.wrapped_text())
            .collect::<Vec<_>>()
            .concat();
        assert!(text.contains("привет 💡"), "{text:?}");
        let seen = seen_lines.borrow();
        assert_eq!(seen.len(), 1, "the own button saw the block once");
        assert!(
            seen[0].starts_with("```rust"),
            "the own button got the line the block starts on: {:?}",
            seen[0]
        );
    }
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
