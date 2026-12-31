use std::cell::RefCell;
use std::ops::Range;

use gpui::{
    AbsoluteLength, FontId, Hsla, LineLayout, Pixels, ShapedGlyph, TextRun, TextStyleRefinement,
    Window, WrapBoundary, px,
};
use language::CharClassifier;
use ui::prelude::*;

use crate::{
    CodePadding, ListStackEntry, MarkdownElementBuilder, MarkdownEvent, MarkdownStyle,
    ReadingBlockKind, ReadingStyle, RenderedLine, RenderedText, list_marker,
};

thread_local! {
    static INLINE_CODE_PADDING_CACHE: RefCell<Option<(FontId, Pixels, Pixels, Option<SharedString>)>> =
        const { RefCell::new(None) };
}

impl MarkdownElementBuilder {
    pub(crate) fn push_list(
        &mut self,
        bullet_index: Option<u64>,
        events: &[(Range<usize>, MarkdownEvent)],
    ) {
        let last_bullet_number =
            bullet_index.map(|start| list_marker::last_bullet_number(start, events));
        self.list_stack.push(ListStackEntry {
            bullet_index,
            last_bullet_number,
            item_count: 0,
            item_block_count: 0,
            block_quote_box_depth: self.block_quote_box_depth,
        });
    }

    /// Whether a list starting now is nested in a list item rather than in
    /// a quote: a list opened inside a quote belongs to the quote, even
    /// when the quote itself sits in another list.
    pub(crate) fn is_nested_list(&self) -> bool {
        self.list_stack
            .last()
            .is_some_and(|entry| self.block_quote_box_depth <= entry.block_quote_box_depth)
    }

    pub(crate) fn reading_gap_before(
        &mut self,
        current: ReadingBlockKind,
        reading: &ReadingStyle,
        paragraph_spacing: Pixels,
    ) -> Option<Pixels> {
        if self.table.in_cell {
            return None;
        }
        // Inside a quote its own rules apply, inside a list its own: the
        // innermost of the two wins. A list remembers the quote depth when
        // it starts, so a quote opened inside it is the inner one, while a
        // list opened inside a quote leaves the quote depth unchanged.
        let quote_is_innermost = self
            .list_stack
            .last()
            .is_some_and(|entry| self.block_quote_box_depth > entry.block_quote_box_depth);
        if !quote_is_innermost && let Some(entry) = self.list_stack.last_mut() {
            let is_first_block = entry.item_block_count == 0;
            entry.item_block_count += 1;
            return if is_first_block {
                Some(px(0.))
            } else {
                Some(match current {
                    ReadingBlockKind::Code => reading.code_spacing,
                    _ => paragraph_spacing,
                })
            };
        }
        if self.block_quote_box_depth > 0 || self.footnote_definition_depth > 0 {
            return None;
        }
        let previous = self.last_reading_block;
        let gap = match (previous, current) {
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
        let gap = if matches!(
            previous,
            Some(ReadingBlockKind::BoxQuote | ReadingBlockKind::Code)
        ) {
            gap.max(reading.block_quote.margin)
        } else {
            gap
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
        self.modify_current_div(|el| el.mt(top).mb(spacing).gap(spacing));
        if self.list_stack.is_empty()
            && self.block_quote_box_depth == 0
            && self.footnote_definition_depth == 0
            && !self.table.in_cell
        {
            self.last_reading_block = Some(ReadingBlockKind::Image);
        }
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
                            .debug_selector(|| "markdown_footnote_label".into())
                            .min_w(reading.list_marker_width)
                            .flex_none()
                            .whitespace_nowrap()
                            .pr(px(4.))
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

    /// Adds the text of code with the room for its plate on both sides. Returns where the code
    /// itself is in the rendered line.
    pub(crate) fn push_padded_code_text(
        &mut self,
        text: &str,
        source_range: Range<usize>,
    ) -> Range<usize> {
        let padding = self
            .reading_inline_code_padding
            .clone()
            .filter(|padding| !padding.is_empty());
        if let Some(padding) = &padding {
            self.push_code_padding_text(padding, source_range.start);
        }
        let first_run = self.pending_line.runs.len();
        let start = self.pending_line.text.len();
        self.push_text(text, source_range);
        let end = self.pending_line.text.len();
        if let Some(padding) = &padding {
            self.push_code_padding_text(padding, self.current_source_index);
            if start == end {
                self.cover_padding_of_empty_code(first_run, 2 * padding.len());
            } else {
                self.extend_runs_over_padding(first_run, padding.len());
            }
        }
        start..end
    }

    fn push_code_padding_text(&mut self, padding: &str, source_index: usize) {
        let start = self.pending_line.text.len();
        self.pending_line.text.push_str(padding);
        let end = self.pending_line.text.len();
        self.pending_line.code_padding.push(CodePadding {
            rendered: start..end,
            source_index,
            copied_as: None,
        });
    }

    fn cover_padding_of_empty_code(&mut self, first_run: usize, length: usize) {
        let run = invisible_run(&self.text_style().to_run(0), length);
        self.pending_line.runs.truncate(first_run);
        self.pending_line.runs.push(run);
    }

    /// The padding is made of spaces, so it joins the runs of the code: every further run costs a
    /// text style and a font lookup in each frame. Only a run that draws something behind or
    /// through a space gets an invisible neighbor instead.
    fn extend_runs_over_padding(&mut self, first_run: usize, length: usize) {
        let runs = &mut self.pending_line.runs;
        if let Some(run) = runs.get_mut(first_run) {
            if marks_spaces(run) {
                let padding = invisible_run(run, length);
                runs.insert(first_run, padding);
            } else {
                run.len += length;
            }
        }
        if let Some(run) = runs.last_mut() {
            if marks_spaces(run) {
                let padding = invisible_run(run, length);
                runs.push(padding);
            } else {
                run.len += length;
            }
        }
    }
}

fn marks_spaces(run: &TextRun) -> bool {
    run.background_color.is_some() || run.underline.is_some() || run.strikethrough.is_some()
}

fn invisible_run(run: &TextRun, length: usize) -> TextRun {
    TextRun {
        len: length,
        color: gpui::transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        ..run.clone()
    }
}

impl RenderedLine {
    /// The substituted segment (shown differently than written, smart
    /// punctuation like `...` for `…`) containing `source_index` strictly
    /// inside it, as source range, if any. A segment shown as written maps
    /// its interior one to one, so it is no substituted segment.
    pub(crate) fn substituted_segment_containing(
        &self,
        source: &str,
        source_index: usize,
    ) -> Option<(usize, usize, usize)> {
        let ix = match self
            .source_mappings
            .binary_search_by_key(&source_index, |probe| probe.source_index)
        {
            Ok(_) | Err(0) => return None,
            Err(ix) => ix - 1,
        };
        let mapping = *self.source_mappings.get(ix)?;
        // The event's own spans, not the next mapping's starts: the gap
        // between them is unrendered syntax or code padding, which would
        // make plain and code segments look substituted.
        let (source_end, rendered_end) = (mapping.source_end, mapping.rendered_end);
        if !(mapping.source_index < source_index && source_index < source_end) {
            return None;
        }
        let shown = self.layout.text();
        let shown_part = shown.get(mapping.rendered_index..rendered_end)?;
        let written_part = source.get(mapping.source_index..source_end)?;
        (shown_part != written_part).then_some((mapping.source_index, source_end, rendered_end))
    }

    /// What a range starting inside a substituted segment covers of it, as written.
    pub(crate) fn written_before_range_start<'a>(
        &self,
        source: &'a str,
        range_start: usize,
    ) -> Option<&'a str> {
        let (_, end, _) = self.substituted_segment_containing(source, range_start)?;
        source.get(range_start..end)
    }

    /// What a range ending inside a substituted segment covers of it, as written.
    pub(crate) fn written_after_range_end<'a>(
        &self,
        source: &'a str,
        range_end: usize,
    ) -> Option<&'a str> {
        let (start, _, _) = self.substituted_segment_containing(source, range_end)?;
        source.get(start..range_end)
    }
}

impl RenderedText {
    pub(crate) fn surrounding_word_range(&self, source_index: usize) -> Range<usize> {
        for line in self.lines.iter() {
            if source_index > line.source_end {
                continue;
            }

            let mut rendered_index = line.rendered_index_for_source_index(source_index);
            let text = line.layout.text();
            while rendered_index > 0 && !text.is_char_boundary(rendered_index) {
                rendered_index -= 1;
            }

            let scope = line.language.as_ref().map(|l| l.default_scope());
            let classifier = CharClassifier::new(scope);

            let mut prev_chars = text
                .get(..rendered_index)
                .unwrap_or("")
                .chars()
                .rev()
                .peekable();
            let mut next_chars = text.get(rendered_index..).unwrap_or("").chars().peekable();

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

    pub(crate) fn utf16_index_for_source_index(&self, source_index: usize) -> usize {
        // An offset into the rendered text, as `text_for_utf16_range` and
        // `source_index_for_utf16_index` define it. Counting the copied
        // text instead would go backwards inside a substituted segment.
        let mut utf16_index = 0;
        for (line_index, line) in self.lines.iter().enumerate() {
            if source_index > line.source_end {
                utf16_index += line.layout.text().encode_utf16().count();
                if line_index + 1 < self.lines.len() {
                    utf16_index += 1;
                }
                continue;
            }
            let rendered_index = line.rendered_index_for_source_index(source_index);
            let text = line.layout.text();
            let prefix = text.get(..rendered_index).unwrap_or_default();
            return utf16_index + prefix.encode_utf16().count();
        }
        utf16_index
    }

    pub(crate) fn text_for_range(&self, range: Range<usize>) -> String {
        let mut accumulator = String::new();

        for line in self.lines.iter() {
            if range.start > line.source_end {
                continue;
            }
            let Some(first_mapping) = line.source_mappings.first() else {
                continue;
            };
            let line_source_start = first_mapping.source_index;
            if range.end < line_source_start {
                break;
            }

            let text = line.layout.text();

            let start = if range.start < line_source_start {
                0
            } else {
                line.rendered_index_for_source_index(range.start)
            };
            let mut end = if range.end > line.source_end {
                line.rendered_index_for_source_index(line.source_end)
            } else {
                line.rendered_index_for_source_index(range.end)
            }
            .min(text.len());

            // A boundary strictly inside one mapping's segment (smart
            // punctuation) covers only part of what is shown there, so the
            // covered part is copied as written instead of the whole glyph
            // or nothing. The written part stands in for the glyphs it
            // covers, so the rendered part excludes them: at the end it
            // stops at the segment's rendered start, at the start it begins
            // at the segment's rendered end.
            let written_at_start = line.written_before_range_start(&self.source, range.start);
            let start_segment = line.substituted_segment_containing(&self.source, range.start);
            let end_segment = line.substituted_segment_containing(&self.source, range.end);
            let written_at_end = line.written_after_range_end(&self.source, range.end);
            // Both ends inside one segment: only the covered part is copied,
            // as written, and the glyphs contribute nothing rendered.
            let single_segment = start_segment.is_some() && start_segment == end_segment;
            let written_at_start = if single_segment {
                self.source.get(range.start..range.end)
            } else {
                written_at_start
            };
            let written_at_end = if single_segment { None } else { written_at_end };
            if written_at_end.is_some()
                && let Some((source_start, _, _)) = end_segment
            {
                end = end.min(line.rendered_index_for_source_index(source_start));
            }
            let mut start = start;
            if let Some((_, _, rendered_end)) = start_segment {
                start = rendered_end.min(text.len());
            }

            if let Some(partial) = written_at_start {
                accumulator.push_str(partial);
            }
            if line.code_padding.is_empty() {
                accumulator.push_str(text.get(start..end).unwrap_or_default());
            } else {
                let mut cursor = start;
                for padding in &line.code_padding {
                    let padding_range = &padding.rendered;
                    if padding_range.end <= start || padding_range.start >= end {
                        continue;
                    }
                    let pad_start = padding_range.start.max(start);
                    let pad_end = padding_range.end.min(end);
                    if pad_start > cursor {
                        accumulator.push_str(text.get(cursor..pad_start).unwrap_or_default());
                    }
                    cursor = pad_end.max(cursor);
                    accumulator.extend(padding.copied_as.as_deref());
                }
                if cursor < end {
                    accumulator.push_str(text.get(cursor..end).unwrap_or_default());
                }
            }
            if let Some(partial) = written_at_end {
                accumulator.push_str(partial);
            }
            accumulator.push('\n');
        }
        // Remove trailing newline
        accumulator.pop();
        accumulator
    }
}

pub(crate) fn inline_code_padding(
    style: &MarkdownStyle,
    target: Pixels,
    window: &Window,
) -> Option<SharedString> {
    if f32::from(target) <= 0. {
        return None;
    }
    let mut text_style = style.base_text_style.clone();
    text_style.refine(&style.container_style.text);
    let font_size = text_style.font_size.to_pixels(window.rem_size());
    text_style.refine(&style.inline_code);
    text_style.font_size = AbsoluteLength::Pixels(font_size);
    let font_id = window.text_system().resolve_font(&text_style.font());
    if let Some(cached) = INLINE_CODE_PADDING_CACHE.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .filter(|(cached_font, cached_size, cached_target, _)| {
                *cached_font == font_id && *cached_size == font_size && *cached_target == target
            })
            .map(|(_, _, _, padding)| padding.clone())
    }) {
        return cached;
    }
    let target_width = f32::from(target);
    let mut best: Option<(SharedString, f32)> = None;
    for ch in [' ', '\u{2009}', '\u{200A}'] {
        let width = f32::from(window.text_system().layout_width(font_id, font_size, ch));
        if width <= 0. {
            continue;
        }
        for count in 1..=4 {
            let total = width * count as f32;
            if total + 0.25 < target_width {
                continue;
            }
            let diff = (total - target_width).abs();
            if best.as_ref().is_none_or(|(_, best_diff)| diff < *best_diff) {
                best = Some((SharedString::from(ch.to_string().repeat(count)), diff));
            }
        }
    }
    let padding = Some(best.map_or_else(|| SharedString::new_static(" "), |(padding, _)| padding));
    INLINE_CODE_PADDING_CACHE.with(|cache| {
        *cache.borrow_mut() = Some((font_id, font_size, target, padding.clone()));
    });
    padding
}

#[cfg(test)]
mod padding_tests {
    use super::*;
    use crate::MarkdownHighlights;
    use gpui::{HighlightStyle, StyleRefinement, TextStyle, UnderlineStyle};
    use std::{rc::Rc, sync::Arc};

    fn builder(highlights: Vec<(Range<usize>, HighlightStyle)>) -> MarkdownElementBuilder {
        let mut builder = MarkdownElementBuilder::new(
            &StyleRefinement::default(),
            TextStyle::default(),
            Arc::default(),
            MarkdownHighlights {
                search_highlights: Rc::default(),
                active_search_highlight: None,
                search_match_color: gpui::transparent_black(),
                active_search_match_color: gpui::transparent_black(),
                selection: None,
                next_search_highlight_ix: 0,
            },
            Arc::default(),
            highlights,
        );
        builder.reading_inline_code_padding = Some("\u{2009}".into());
        builder
    }

    /// The run lengths, after checking that they cover the text exactly.
    fn run_lengths(builder: &MarkdownElementBuilder) -> Vec<usize> {
        let lengths: Vec<_> = builder
            .pending_line
            .runs
            .iter()
            .map(|run| run.len)
            .collect();
        assert_eq!(
            lengths.iter().sum::<usize>(),
            builder.pending_line.text.len()
        );
        assert!(lengths.iter().all(|length| *length > 0));
        lengths
    }

    #[test]
    fn padding_joins_the_run_of_the_code() {
        for code in ["", "add"] {
            let mut builder = builder(Vec::new());
            let chip = builder.push_padded_code_text(code, 0..code.len());
            assert_eq!(chip, 3..3 + code.len());
            assert_eq!(run_lengths(&builder), [6 + code.len()]);
        }
    }

    #[test]
    fn underlined_or_highlighted_code_keeps_invisible_padding() {
        let mut linked = builder(Vec::new());
        linked.push_text_style(TextStyleRefinement {
            underline: Some(UnderlineStyle::default()),
            ..Default::default()
        });
        linked.push_padded_code_text("add", 0..3);
        assert_eq!(run_lengths(&linked), [3, 3, 3]);

        let mut empty_link = builder(Vec::new());
        empty_link.push_text_style(TextStyleRefinement {
            underline: Some(UnderlineStyle::default()),
            ..Default::default()
        });
        empty_link.push_padded_code_text("", 0..0);
        assert_eq!(run_lengths(&empty_link), [6]);

        let background = HighlightStyle {
            background_color: Some(gpui::red()),
            ..Default::default()
        };
        let mut found = builder(vec![(0..1, background)]);
        found.push_padded_code_text("add", 0..3);
        assert_eq!(run_lengths(&found), [3, 1, 5]);
    }
}

pub(crate) fn glyph_at<'a>(
    layout: &'a LineLayout,
    boundary: &WrapBoundary,
) -> Option<&'a ShapedGlyph> {
    layout
        .runs
        .get(boundary.run_ix)
        .and_then(|r| r.glyphs.get(boundary.glyph_ix))
}
pub(crate) fn glyph_at_x(layout: &LineLayout, boundary: &WrapBoundary) -> Option<Pixels> {
    glyph_at(layout, boundary).map(|g| g.position.x)
}

pub(crate) fn report_missing_glyph(boundary: &WrapBoundary) {
    debug_assert!(
        false,
        "wrap boundary {boundary:?} outside layout runs/glyphs"
    );
    log::warn!("wrap boundary {boundary:?} outside layout runs/glyphs");
}
pub(crate) fn glyph_at_x_or_log(layout: &LineLayout, boundary: &WrapBoundary) -> Option<Pixels> {
    match glyph_at_x(layout, boundary) {
        Some(x) => Some(x),
        None => {
            report_missing_glyph(boundary);
            None
        }
    }
}
pub(crate) fn glyph_at_or_log<'a>(
    layout: &'a LineLayout,
    boundary: &WrapBoundary,
) -> Option<&'a ShapedGlyph> {
    match glyph_at(layout, boundary) {
        Some(glyph) => Some(glyph),
        None => {
            report_missing_glyph(boundary);
            None
        }
    }
}
pub(crate) fn em_width_or_log(
    window: &mut gpui::Window,
    font_id: gpui::FontId,
    font_size: Pixels,
) -> Option<Pixels> {
    match window.text_system().em_width(font_id, font_size) {
        Ok(width) => Some(width),
        Err(_) => {
            log::warn!("autoscroll skipped: cannot measure em width");
            None
        }
    }
}
pub(crate) fn first_source_index(line: &RenderedLine) -> Option<usize> {
    line.source_mappings.first().map(|m| m.source_index)
}
pub(crate) fn div_element(entry: Option<crate::DivStackEntry>) -> gpui::AnyElement {
    entry.map_or_else(
        || gpui::div().into_any_element(),
        |e| e.div.into_any_element(),
    )
}
