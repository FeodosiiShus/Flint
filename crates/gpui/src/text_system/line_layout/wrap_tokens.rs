use super::{LineLayout, WrapBoundary, WrappedLineLayout};
use crate::{LineWrapper, Pixels, TextStyle, WhiteSpace, WrappedLine, px};
use smallvec::SmallVec;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

impl WrappedLine {
    /// Wraps the line again for text styled with [`WhiteSpace::KeepTokens`]. Shaped lines are
    /// cached for every kind of text, so this kind is wrapped on top of the cache, once for each
    /// cached line: a long answer is measured again for every piece that is written.
    pub(crate) fn keep_tokens_whole(&mut self, style: &TextStyle) {
        // A line that fits has no place to move.
        if style.white_space != WhiteSpace::KeepTokens
            || style.line_clamp.is_some()
            || self.layout.wrap_boundaries.is_empty()
        {
            return;
        }
        let Some(wrap_width) = self.layout.wrap_width else {
            return;
        };
        let kept_tokens = self.layout.kept_tokens.get_or_init(|| {
            let unwrapped_layout = self.layout.unwrapped_layout.clone();
            let wrap_boundaries = unwrapped_layout.compute_wrap_boundaries(
                &self.text,
                wrap_width,
                None,
                true,
                &self.layout.kept_ranges,
            );
            Arc::new(WrappedLineLayout {
                unwrapped_layout,
                wrap_boundaries,
                wrap_width: Some(wrap_width),
                kept_tokens: OnceLock::new(),
                kept_ranges: self.layout.kept_ranges.clone(),
            })
        });
        self.layout = kept_tokens.clone();
    }
}

/// A stretch of text without spaces, such as a word, a link or a path.
struct Token {
    boundary: WrapBoundary,
    x: Pixels,
    end: usize,
}

/// Spaces, and scripts that are written without them.
fn separates_tokens(character: char) -> bool {
    character.is_whitespace() && !LineWrapper::is_word_char(character)
        || !character.is_ascii() && !LineWrapper::is_word_char(character)
}

fn follows_separator(text: &str, index: usize) -> bool {
    text[..index]
        .chars()
        .next_back()
        .is_some_and(separates_tokens)
}

fn token_end(text: &str, start: usize) -> usize {
    text[start..]
        .find(separates_tokens)
        .map_or(text.len(), |length| start + length)
}

/// Where a token longer than a line may go on in the next one.
fn may_break_inside_token(text: &str, index: usize, character: char) -> bool {
    let before = &text[..index];
    let in_scheme =
        before.ends_with(":/") || before.ends_with(':') && text[index..].starts_with("//");
    let mut drive = before.strip_suffix(":\\").unwrap_or_default().chars().rev();
    let after_drive = drive
        .next()
        .is_some_and(|letter| letter.is_ascii_alphabetic())
        && !drive.next().is_some_and(char::is_alphanumeric);
    let in_drive = after_drive || before.ends_with(':') && character == '\\';
    if in_scheme || in_drive || character == '>' {
        return false;
    }
    let after_separator = before.ends_with(['/', '\\', '?', '&', '-', '_', '.'])
        || before.ends_with("::") && character != ':';
    after_separator
        || !LineWrapper::is_word_char(character) && !matches!(character, '/' | '\\' | '?' | '&')
}

impl LineLayout {
    pub(super) fn compute_wrap_boundaries(
        &self,
        text: &str,
        wrap_width: Pixels,
        max_lines: Option<usize>,
        keep_tokens: bool,
        kept_ranges: &[Range<usize>],
    ) -> SmallVec<[WrapBoundary; 1]> {
        let mut boundaries = SmallVec::new();
        let mut first_non_whitespace_ix = None;
        let mut last_candidate_ix = None;
        let mut last_candidate_x = px(0.);
        let mut last_boundary = WrapBoundary {
            run_ix: 0,
            glyph_ix: 0,
        };
        let mut last_boundary_x = px(0.);
        let mut prev_ch = '\0';
        let mut token: Option<Token> = None;
        let mut span_token: Option<Token> = None;
        let mut span_ix = 0;
        let mut glyphs = self
            .runs
            .iter()
            .enumerate()
            .flat_map(move |(run_ix, run)| {
                run.glyphs.iter().enumerate().map(move |(glyph_ix, glyph)| {
                    let character = text[glyph.index..]
                        .chars()
                        .next()
                        .expect("a glyph starts at a character of its text");
                    (
                        WrapBoundary { run_ix, glyph_ix },
                        character,
                        glyph.position.x,
                    )
                })
            })
            .peekable();

        while let Some((boundary, ch, x)) = glyphs.next() {
            if ch == '\n' {
                continue;
            }

            let index = self.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index;
            while span_ix < kept_ranges.len() && kept_ranges[span_ix].end <= index {
                span_ix += 1;
            }
            if keep_tokens
                && kept_ranges
                    .get(span_ix)
                    .is_some_and(|range| range.start == index)
            {
                span_token = Some(Token {
                    boundary,
                    x,
                    end: kept_ranges[span_ix].end,
                });
            }
            let starts_token = keep_tokens
                && !separates_tokens(ch)
                && (index == 0 || follows_separator(text, index));
            if starts_token {
                if span_token.as_ref().is_some_and(|span| index >= span.end) {
                    span_token = None;
                }
                token = Some(Token {
                    boundary,
                    x,
                    end: token_end(text, index),
                });
            }
            let in_token = keep_tokens && !starts_token && !separates_tokens(ch);

            // Here is very similar to `LineWrapper::wrap_line` to determine text wrapping,
            // but there are some differences, so we have to duplicate the code here.
            let is_candidate = if in_token && !ch.is_ascii() {
                false
            } else if in_token {
                may_break_inside_token(text, index, ch)
            } else if LineWrapper::is_word_char(ch) {
                prev_ch == ' ' && ch != ' '
            } else {
                ch != ' '
            };
            if is_candidate && first_non_whitespace_ix.is_some() {
                last_candidate_ix = Some(boundary);
                last_candidate_x = x;
            }

            if ch != ' ' && first_non_whitespace_ix.is_none() {
                first_non_whitespace_ix = Some(boundary);
            }

            let next_x = glyphs.peek().map_or(self.width, |(_, _, x)| *x);
            let width = next_x - last_boundary_x;

            if width > wrap_width && boundary > last_boundary {
                // When used line_clamp, we should limit the number of lines.
                if let Some(max_lines) = max_lines
                    && boundaries.len() >= max_lines.saturating_sub(1)
                {
                    break;
                }

                let fits_on_a_line = |token: &Token| {
                    token.boundary > last_boundary
                        && first_non_whitespace_ix.is_some_and(|first| first < token.boundary)
                        && self.x_for_index(token.end) - token.x <= wrap_width
                };
                // A link or path that fits on a line of its own moves there as a whole.
                if let Some(token) = span_token.as_ref().filter(|token| fits_on_a_line(token)) {
                    last_boundary = token.boundary;
                    last_boundary_x = token.x;
                    last_candidate_ix = None;
                } else if let Some(token) = token.as_ref().filter(|token| fits_on_a_line(token)) {
                    last_boundary = token.boundary;
                    last_boundary_x = token.x;
                    last_candidate_ix = None;
                } else if let Some(last_candidate_ix) = last_candidate_ix.take() {
                    last_boundary = last_candidate_ix;
                    last_boundary_x = last_candidate_x;
                } else {
                    last_boundary = boundary;
                    last_boundary_x = x;
                }
                boundaries.push(last_boundary);
            }
            prev_ch = ch;
        }

        boundaries
    }
}

// Combining marks (e.g. Thai vowel signs, Arabic diacritics) are shaped by
// HarfBuzz at the same x position as their base character. The force-width
// loop must not advance the cell counter for these zero-advance glyphs,
// otherwise they get displaced into the next cell. We detect them by checking
// whether shaped x has advanced by at least half a cell beyond the last base.
pub(super) fn apply_force_width_to_layout(layout: &mut LineLayout, force_width: Pixels) {
    let mut glyph_pos: usize = 0;
    // NEG_INFINITY ensures the first glyph is always classified as a base.
    let mut last_base_shaped_x = px(f32::NEG_INFINITY);
    let mut last_base_actual_x = px(0.);

    for run in layout.runs.iter_mut() {
        for glyph in run.glyphs.iter_mut() {
            let shaped_x = glyph.position.x;

            if shaped_x > last_base_shaped_x + force_width * 0.5 {
                let forced_x = glyph_pos * force_width;
                if (shaped_x - forced_x).abs() > px(1.) {
                    glyph.position.x = forced_x;
                }
                last_base_shaped_x = shaped_x;
                last_base_actual_x = glyph.position.x;
                glyph_pos += 1;
            } else {
                glyph.position.x = last_base_actual_x + (shaped_x - last_base_shaped_x);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, GlyphId, ShapedGlyph, ShapedRun, point};

    fn layout(text: &str) -> LineLayout {
        let glyphs = text
            .char_indices()
            .enumerate()
            .map(|(column, (index, _))| ShapedGlyph {
                id: GlyphId(0),
                position: point(px(10. * column as f32), px(0.)),
                index,
                is_emoji: false,
                is_rtl: false,
            })
            .collect();
        LineLayout {
            font_size: px(10.),
            width: px(10. * text.chars().count() as f32),
            ascent: px(8.),
            descent: px(2.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs,
            }],
            len: text.len(),
        }
    }

    #[test]
    fn test_links_and_paths_wrap_as_a_whole_or_after_a_separator() {
        #[track_caller]
        fn assert_lines(text: &str, characters_per_line: usize, expected: &[&str]) {
            let layout = layout(text);
            let mut starts = vec![0];
            starts.extend(
                layout
                    .compute_wrap_boundaries(
                        text,
                        px(10. * characters_per_line as f32),
                        None,
                        true,
                        &[],
                    )
                    .iter()
                    .map(|boundary| layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index),
            );
            starts.push(text.len());
            let lines = starts
                .windows(2)
                .map(|bounds| &text[bounds[0]..bounds[1]])
                .collect::<Vec<_>>();
            assert_eq!(lines, expected, "{text:?} at {characters_per_line}");
        }

        assert_lines(
            "see https://example.com/a",
            22,
            &["see ", "https://example.com/a"],
        );
        assert_lines(
            "https://example.com/aaa?b=1",
            18,
            &["https://example.", "com/aaa?b=1"],
        );
        assert_lines("open C:\\new\\test", 12, &["open ", "C:\\new\\test"]);
        assert_lines("in C:\\newer\\test", 9, &["in ", "C:\\newer\\", "test"]);
        assert_lines("aaaa <b> c", 7, &["aaaa ", "<b> c"]);
        assert_lines(
            "in crates/agents_window/src",
            12,
            &["in crates/", "agents_", "window/src"],
        );
        assert_lines(
            "Self::new_with_options",
            10,
            &["Self::new_", "with_", "options"],
        );
        assert_lines(
            "see https://example.com/aaaa",
            11,
            &["see ", "https://", "example.", "com/aaaa"],
        );
        assert_lines(
            "a/bbbb?cccc&dddd-eeee",
            8,
            &["a/bbbb?", "cccc&", "dddd-", "eeee"],
        );
        let text = "see https://example.com/a";
        let plain = layout(text).compute_wrap_boundaries(text, px(220.), None, false, &[]);
        assert_eq!(plain.first().map(|boundary| boundary.glyph_ix), Some(11));
        assert_lines("one two three", 8, &["one two ", "three"]);
        assert_lines("hello你好世界", 7, &["hello你好", "世界"]);
    }

    #[test]
    fn test_kept_ranges_move_as_a_whole_or_break_at_their_spaces() {
        #[track_caller]
        fn lines(text: &str, characters_per_line: usize, kept: &[Range<usize>]) -> Vec<String> {
            let layout = layout(text);
            let mut starts = vec![0];
            starts.extend(
                layout
                    .compute_wrap_boundaries(
                        text,
                        px(10. * characters_per_line as f32),
                        None,
                        true,
                        kept,
                    )
                    .iter()
                    .map(|boundary| layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index),
            );
            starts.push(text.len());
            starts
                .windows(2)
                .map(|bounds| text[bounds[0]..bounds[1]].to_string())
                .collect()
        }

        let short = lines("see git diff now", 10, &[4..12]);
        assert!(
            short.iter().any(|line| line.contains("git diff")),
            "the short span was broken: {short:?}"
        );

        let words = ["cargo", "build", "release", "candidate", "quietly"];
        let long_text = words.join(" ");
        let long = lines(&long_text, 12, &[0..long_text.len()]);
        assert!(long.len() > 1, "the long span did not wrap: {long:?}");
        for token in long.iter().flat_map(|line| line.split_whitespace()) {
            assert!(
                words.contains(&token),
                "the long span broke inside a word: {token:?} in {long:?}"
            );
        }

        let flag_text = "cargo build --release done";
        let flagged = lines(flag_text, 12, &[0..21]);
        for token in flagged.iter().flat_map(|line| line.split_whitespace()) {
            assert!(
                ["cargo", "build", "--release", "done"].contains(&token),
                "the flag was broken: {token:?} in {flagged:?}"
            );
        }
        assert!(
            flagged
                .iter()
                .flat_map(|line| line.split_whitespace())
                .any(|token| token == "--release"),
            "the flag is not whole anywhere: {flagged:?}"
        );
    }
}
