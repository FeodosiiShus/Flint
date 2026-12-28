use super::*;
use gpui::{FontWeight, StyleRefinement, TextStyleRefinement};
use markdown::MarkdownStyle;
use theme_settings::ThemeSettings;
use ui::{TextSize, link_color, separator_color};

pub fn hover_markdown_style(window: &Window, cx: &App) -> MarkdownStyle {
    let settings = ThemeSettings::get_global(cx);
    let ui_font_family = settings.ui_font.family.clone();
    let ui_font_features = settings.ui_font.features.clone();
    let ui_font_fallbacks = settings.ui_font.fallbacks.clone();
    let buffer_font_family = settings.buffer_font.family.clone();
    let buffer_font_features = settings.buffer_font.features.clone();
    let buffer_font_fallbacks = settings.buffer_font.fallbacks.clone();
    let buffer_font_weight = settings.buffer_font.weight;

    let mut base_text_style = window.text_style();
    base_text_style.refine(&TextStyleRefinement {
        font_family: Some(ui_font_family),
        font_features: Some(ui_font_features),
        font_fallbacks: ui_font_fallbacks,
        font_size: Some(TextSize::Default.pixels(cx).into()),
        line_height: Some(px(20.).into()),
        color: Some(cx.theme().colors().text_muted),
        ..Default::default()
    });
    MarkdownStyle {
        base_text_style,
        code_block: StyleRefinement::default()
            .mt(px(0.))
            .mb(px(8.))
            .font_buffer(cx)
            .font_features(buffer_font_features.clone())
            .font_weight(buffer_font_weight)
            .text_size(TextSize::Default.pixels(cx))
            .line_height(px(20.))
            .text_color(cx.theme().colors().editor_foreground),
        inline_code: TextStyleRefinement {
            background_color: Some(cx.theme().colors().background),
            font_family: Some(buffer_font_family),
            font_features: Some(buffer_font_features),
            font_fallbacks: buffer_font_fallbacks,
            font_weight: Some(buffer_font_weight),
            ..Default::default()
        },
        paragraph_line_height: px(20.).into(),
        rule_color: separator_color(cx),
        block_quote_border_color: Color::Muted.color(cx),
        block_quote: TextStyleRefinement {
            color: Some(Color::Muted.color(cx)),
            ..Default::default()
        },
        link: TextStyleRefinement {
            color: Some(link_color(cx)),
            underline: Some(gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(link_color(cx)),
                wavy: false,
            }),
            ..Default::default()
        },
        syntax: cx.theme().syntax().clone(),
        selection_background_color: cx.theme().colors().element_selection_background,
        heading: StyleRefinement::default()
            .font_weight(FontWeight::BOLD)
            .text_ui_lg(cx)
            .mt(rems(1.))
            .mb_0(),
        table_columns_min_size: true,
        ..Default::default()
    }
}

pub fn diagnostics_markdown_style(window: &Window, cx: &App) -> MarkdownStyle {
    let settings = ThemeSettings::get_global(cx);
    let ui_font_family = settings.ui_font.family.clone();
    let ui_font_fallbacks = settings.ui_font.fallbacks.clone();
    let ui_font_features = settings.ui_font.features.clone();
    let buffer_font_family = settings.buffer_font.family.clone();
    let buffer_font_features = settings.buffer_font.features.clone();
    let buffer_font_fallbacks = settings.buffer_font.fallbacks.clone();

    let mut base_text_style = window.text_style();
    base_text_style.refine(&TextStyleRefinement {
        font_family: Some(ui_font_family),
        font_features: Some(ui_font_features),
        font_fallbacks: ui_font_fallbacks,
        font_size: Some(TextSize::Default.pixels(cx).into()),
        line_height: Some(px(20.).into()),
        color: Some(cx.theme().colors().text),
        ..Default::default()
    });
    MarkdownStyle {
        base_text_style,
        code_block: StyleRefinement::default().my(rems(1.)).font_buffer(cx),
        inline_code: TextStyleRefinement {
            background_color: Some(cx.theme().colors().editor_background.opacity(0.5)),
            font_family: Some(buffer_font_family),
            font_features: Some(buffer_font_features),
            font_fallbacks: buffer_font_fallbacks,
            ..Default::default()
        },
        rule_color: cx.theme().colors().border,
        block_quote_border_color: Color::Muted.color(cx),
        block_quote: TextStyleRefinement {
            color: Some(Color::Muted.color(cx)),
            ..Default::default()
        },
        link: TextStyleRefinement {
            color: Some(link_color(cx)),
            underline: Some(gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(link_color(cx)),
                wavy: false,
            }),
            ..Default::default()
        },
        syntax: cx.theme().syntax().clone(),
        selection_background_color: cx.theme().colors().element_selection_background,
        height_is_multiple_of_line_height: true,
        heading: StyleRefinement::default()
            .font_weight(FontWeight::BOLD)
            .text_ui_lg(cx)
            .mb_0(),
        table_columns_min_size: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        Bounds, Entity, Pixels, Render, TestAppContext, VisualTestContext, Window, px, size,
    };

    fn bounds_named(
        cx: &mut VisualTestContext,
        prefix: &str,
        name: &str,
    ) -> Option<Bounds<Pixels>> {
        cx.debug_bounds_with_prefix(prefix)
            .into_iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, bounds)| bounds)
    }

    struct HoverMarkdownView {
        markdown: Entity<Markdown>,
    }

    impl Render for HoverMarkdownView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            MarkdownElement::new(self.markdown.clone(), hover_markdown_style(window, cx))
                .code_block_renderer(markdown::CodeBlockRenderer::Default {
                    copy_button_visibility: markdown::CopyButtonVisibility::Hidden,
                    wrap_button_visibility: markdown::WrapButtonVisibility::Hidden,
                    border: false,
                })
        }
    }

    #[gpui::test]
    fn hover_code_blocks_stand_eight_px_apart(cx: &mut TestAppContext) {
        cx.update(|cx| {
            if !cx.has_global::<settings::SettingsStore>() {
                settings::init(cx);
            }
            if !cx.has_global::<theme::GlobalTheme>() {
                theme_settings::init(theme::LoadThemes::JustBase, cx);
            }
        });
        let source =
            "```rust\nfn first() {}\n```\n\n```rust\nfn second() {}\n```\n\nAfter the blocks.";
        let markdown = cx.new(|cx| Markdown::new(source.into(), None, None, cx));
        cx.run_until_parked();
        let (_, cx) = cx.add_window_view(|_, _| HoverMarkdownView { markdown });
        cx.simulate_resize(size(px(440.), px(400.)));
        cx.run_until_parked();

        let first_start = 0;
        let second_start = source
            .find("```rust\nfn second")
            .expect("the second code block starts there");
        let after_start = source
            .find("After the blocks")
            .expect("the paragraph starts there");
        let first = bounds_named(
            cx,
            "markdown-code-block-",
            &format!("markdown-code-block-{first_start}"),
        )
        .expect("the first code block is rendered");
        let second = bounds_named(
            cx,
            "markdown-code-block-",
            &format!("markdown-code-block-{second_start}"),
        )
        .expect("the second code block is rendered");
        let after = bounds_named(
            cx,
            "markdown-paragraph-",
            &format!("markdown-paragraph-{after_start}"),
        )
        .expect("the paragraph is rendered");

        assert!(
            (second.top() - first.bottom() - px(8.)).abs() <= px(0.5),
            "between two code blocks: {:?}",
            second.top() - first.bottom()
        );
        assert!(
            (after.top() - second.bottom() - px(8.)).abs() <= px(0.5),
            "between code and the text after it: {:?}",
            after.top() - second.bottom()
        );
    }
}
