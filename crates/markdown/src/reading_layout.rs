use std::ops::Range;

use gpui::{AbsoluteLength, Hsla, TextStyleRefinement, Window};
use language::CharClassifier;
use ui::prelude::*;

use crate::{MarkdownElementBuilder, MarkdownStyle, ReadingBlockKind, ReadingStyle, RenderedText};

impl MarkdownElementBuilder {
    pub(crate) fn reading_gap_before(
        &mut self,
        current: ReadingBlockKind,
        reading: &ReadingStyle,
        paragraph_spacing: Pixels,
    ) -> Option<Pixels> {
        if self.block_quote_box_depth > 0
            || self.footnote_definition_depth > 0
            || !self.list_stack.is_empty()
            || self.table.in_cell
        {
            return None;
        }
        let gap = match (self.last_reading_block, current) {
            (None, _) => px(0.),
            (Some(ReadingBlockKind::Heading), ReadingBlockKind::Rule) => {
                (reading.rule_spacing - reading.after_heading_spacing).max(px(0.))
            }
            (Some(ReadingBlockKind::Image), ReadingBlockKind::Rule) => {
                (reading.rule_spacing - reading.image_spacing).max(px(0.))
            }
            (
                Some(ReadingBlockKind::Heading | ReadingBlockKind::Image | ReadingBlockKind::Rule),
                _,
            ) => px(0.),
            _ => match current {
                ReadingBlockKind::HeadingLarge => reading.large_heading_spacing,
                ReadingBlockKind::Heading => reading.heading_spacing,
                ReadingBlockKind::BoxQuote => reading.block_quote.margin,
                ReadingBlockKind::Code => reading.code_spacing,
                ReadingBlockKind::Rule => reading.rule_spacing,
                ReadingBlockKind::Image => reading.image_spacing,
                _ => paragraph_spacing,
            },
        };
        self.last_reading_block = Some(match current {
            ReadingBlockKind::HeadingLarge => ReadingBlockKind::Heading,
            other => other,
        });
        Some(gap)
    }

    pub(crate) fn mark_reading_image(&mut self, spacing: Pixels) -> bool {
        let Some(has_gap) = self.reading_paragraph_has_gap else {
            return false;
        };
        let top = if has_gap { spacing } else { px(0.) };
        self.modify_current_div(|el| el.mt(top).mb(spacing));
        self.last_reading_block = Some(ReadingBlockKind::Image);
        true
    }

    pub(crate) fn push_footnote_separator(
        &mut self,
        reading: Option<&ReadingStyle>,
        rule_color: Hsla,
        range: &Range<usize>,
        markdown_end: usize,
    ) {
        let separator = match reading {
            Some(reading) => div()
                .border_t_1()
                .my(reading.rule_spacing)
                .border_color(rule_color),
            None => div().border_t_1().mt_2().border_color(rule_color),
        };
        self.push_div(separator, range, markdown_end);
        self.pop_div();
    }

    pub(crate) fn push_footnote_definition(
        &mut self,
        reading: Option<&ReadingStyle>,
        label: &str,
        text_color: Hsla,
        range: &Range<usize>,
        markdown_end: usize,
    ) {
        if let Some(reading) = reading {
            self.footnote_definition_depth += 1;
            self.push_text_style(TextStyleRefinement {
                color: Some(text_color),
                ..Default::default()
            });
            self.push_div(
                div()
                    .mb(reading.list_item_spacing)
                    .line_height(relative(20. / 13.))
                    .text_size(rems(13. / 15.))
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(
                        div()
                            .w(reading.list_marker_width)
                            .flex_none()
                            .child(format!("{label}.")),
                    ),
                range,
                markdown_end,
            );
        } else {
            self.push_div(
                div()
                    .pt_1()
                    .mb_1()
                    .line_height(rems(1.3))
                    .text_size(rems(0.85))
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .child(div().text_size(rems(0.85)).child(format!("{label}."))),
                range,
                markdown_end,
            );
        }
    }

    pub(crate) fn push_reading_code_padding(&mut self, padding: &SharedString) {
        if padding.is_empty() {
            return;
        }
        let start = self.pending_line.text.len();
        self.pending_line.text.push_str(padding.as_ref());
        let end = self.pending_line.text.len();
        let mut style = self.text_style();
        style.color = gpui::transparent_black();
        style.background_color = None;
        style.underline = None;
        style.strikethrough = None;
        self.pending_line.runs.push(style.to_run(padding.len()));
        self.pending_line.code_padding_ranges.push(start..end);
    }
}

impl RenderedText {
    pub(crate) fn surrounding_word_range(&self, source_index: usize) -> Range<usize> {
        for line in self.lines.iter() {
            if source_index > line.source_end {
                continue;
            }

            let rendered_index = line.rendered_index_for_source_index(source_index);
            let text = line.layout.text();

            let scope = line.language.as_ref().map(|l| l.default_scope());
            let classifier = CharClassifier::new(scope);

            let mut prev_chars = text[..rendered_index].chars().rev().peekable();
            let mut next_chars = text[rendered_index..].chars().peekable();

            let word_kind = std::cmp::max(
                prev_chars.peek().map(|&c| classifier.kind(c)),
                next_chars.peek().map(|&c| classifier.kind(c)),
            );

            let mut start = rendered_index;
            for c in prev_chars {
                if Some(classifier.kind(c)) == word_kind {
                    start -= c.len_utf8();
                } else {
                    break;
                }
            }

            let mut end = rendered_index;
            for c in next_chars {
                if Some(classifier.kind(c)) == word_kind {
                    end += c.len_utf8();
                } else {
                    break;
                }
            }

            return line.source_index_for_rendered_index(start)
                ..line.source_index_for_exclusive_rendered_end(end);
        }

        source_index..source_index
    }
}

pub(crate) fn reading_inline_code_padding(
    style: &MarkdownStyle,
    reading: &ReadingStyle,
    window: &Window,
) -> Option<SharedString> {
    let target = f32::from(reading.inline_code_padding);
    if target <= 0. {
        return None;
    }
    let mut text_style = style.base_text_style.clone();
    text_style.refine(&style.container_style.text);
    let font_size = text_style.font_size.to_pixels(window.rem_size());
    text_style.refine(&style.inline_code);
    text_style.font_size = AbsoluteLength::Pixels(font_size);
    let font_id = window.text_system().resolve_font(&text_style.font());
    let mut best: Option<(SharedString, f32)> = None;
    for ch in [' ', '\u{2009}', '\u{200A}'] {
        let width = f32::from(window.text_system().layout_width(font_id, font_size, ch));
        if width <= 0. {
            continue;
        }
        for count in 1..=4 {
            let total = width * count as f32;
            if total + 0.25 < target {
                continue;
            }
            let diff = (total - target).abs();
            if best.as_ref().is_none_or(|(_, best_diff)| diff < *best_diff) {
                best = Some((SharedString::from(ch.to_string().repeat(count)), diff));
            }
        }
    }
    Some(best.map_or_else(|| SharedString::new_static(" "), |(padding, _)| padding))
}
