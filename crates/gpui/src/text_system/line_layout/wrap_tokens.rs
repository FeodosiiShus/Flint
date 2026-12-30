use super::{LineLayout, WrapBoundary};
use crate::{LineWrapper, Pixels, px};
use smallvec::SmallVec;

impl LineLayout {
    pub(super) fn compute_wrap_boundaries(
        &self,
        text: &str,
        wrap_width: Pixels,
        max_lines: Option<usize>,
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

            // Here is very similar to `LineWrapper::wrap_line` to determine text wrapping,
            // but there are some differences, so we have to duplicate the code here.
            if LineWrapper::is_word_char(ch) {
                if prev_ch == ' ' && ch != ' ' && first_non_whitespace_ix.is_some() {
                    last_candidate_ix = Some(boundary);
                    last_candidate_x = x;
                }
            } else {
                if ch != ' ' && first_non_whitespace_ix.is_some() {
                    last_candidate_ix = Some(boundary);
                    last_candidate_x = x;
                }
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

                if let Some(last_candidate_ix) = last_candidate_ix.take() {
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
                    .compute_wrap_boundaries(text, px(10. * characters_per_line as f32), None)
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
            &["Self::", "new_with_", "options"],
        );
        assert_lines("one two three", 8, &["one two ", "three"]);
        assert_lines("hello你好世界", 7, &["hello你好", "世界"]);
    }
}
