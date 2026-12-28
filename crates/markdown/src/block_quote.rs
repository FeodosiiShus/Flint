use std::ops::Range;

use gpui::{FontWeight, Hsla, TextStyleRefinement, px, rems};
use pulldown_cmark::BlockQuoteKind;
use ui::prelude::*;

use crate::{MarkdownElement, MarkdownElementBuilder, ReadingBlockKind, ReadingStyle};

pub(crate) fn push_markdown_block_quote(
    element: &MarkdownElement,
    builder: &mut MarkdownElementBuilder,
    kind: Option<BlockQuoteKind>,
    range: &Range<usize>,
    markdown_end: usize,
) {
    let color = element
        .style
        .block_quote_kind_colors
        .for_kind(kind, element.style.block_quote_border_color);
    if let Some(reading) = &element.style.reading {
        push_reading_block_quote(element, builder, kind, color, reading, range, markdown_end);
        return;
    }

    let header = kind.map(|kind| {
        let (icon_name, label) = callout_icon_and_label(kind, false);
        h_flex()
            .gap(px(6.))
            .items_center()
            .mb(px(4.))
            .line_height(element.style.paragraph_line_height)
            .child(
                Icon::new(icon_name)
                    .size(IconSize::Medium)
                    .color(Color::Custom(color)),
            )
            .child(
                Label::new(label)
                    .size(LabelSize::Custom(rems(1.0)))
                    .color(Color::Custom(color))
                    .weight(FontWeight::SEMIBOLD),
            )
            .into_any_element()
    });

    let start = range.start;
    let block_div = div()
        .debug_selector(move || format!("markdown-quote-{start}"))
        .pl(element.style.block_quote_text_gap)
        .mb(element.style.paragraph_spacing)
        .border_l(element.style.block_quote_bar_width)
        .border_color(color);
    let block_div = match header {
        Some(header) => block_div.child(header),
        None => block_div,
    };

    let mut text_style = element.style.block_quote.clone();
    if kind.is_some() {
        text_style.color = None;
    }
    builder.push_text_style(text_style);
    builder.push_div(block_div, range, markdown_end);
}

fn push_reading_block_quote(
    element: &MarkdownElement,
    builder: &mut MarkdownElementBuilder,
    kind: Option<BlockQuoteKind>,
    color: Hsla,
    reading: &ReadingStyle,
    range: &Range<usize>,
    markdown_end: usize,
) {
    let quote = &reading.block_quote;
    let (fill, gap) = match kind {
        Some(BlockQuoteKind::Important) => (
            color.opacity(quote.important_fill_opacity),
            quote.callout_gap,
        ),
        Some(_) => (color.opacity(quote.fill_opacity), quote.callout_gap),
        None => (quote.quote_fill, quote.quote_gap),
    };
    let top = builder
        .reading_gap_before(
            ReadingBlockKind::BoxQuote,
            reading,
            element.style.paragraph_spacing,
        )
        .unwrap_or(px(0.));
    let mut block = div()
        .flex()
        .flex_col()
        .px(quote.padding)
        .py(quote.padding)
        .gap(gap)
        .mt(top)
        .mb(px(0.))
        .rounded(quote.corner_radius)
        .bg(fill);
    if let Some(kind) = kind {
        let (icon_name, label) = callout_icon_and_label(kind, true);
        block = block.child(
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .line_height(element.style.paragraph_line_height)
                .child(
                    Icon::new(icon_name)
                        .size(IconSize::Medium)
                        .color(Color::Custom(color)),
                )
                .child(
                    Label::new(label)
                        .size(LabelSize::Custom(rems(1.0)))
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Custom(color)),
                ),
        );
    }
    let mut text_style: TextStyleRefinement = element.style.block_quote.clone();
    if kind.is_some() {
        text_style.color = None;
    }
    builder.block_quote_box_depth += 1;
    builder.push_text_style(text_style);
    builder.push_div(block, range, markdown_end);
}

fn callout_icon_and_label(kind: BlockQuoteKind, reading: bool) -> (IconName, &'static str) {
    match kind {
        BlockQuoteKind::Note => (IconName::Info, "Note"),
        BlockQuoteKind::Tip => (IconName::Sparkle, "Tip"),
        BlockQuoteKind::Important => {
            let icon = if reading {
                IconName::Bell
            } else {
                IconName::Chat
            };
            (icon, "Important")
        }
        BlockQuoteKind::Warning => (IconName::Warning, "Warning"),
        BlockQuoteKind::Caution => {
            let icon = if reading {
                IconName::XCircle
            } else {
                IconName::Stop
            };
            (icon, "Caution")
        }
    }
}
