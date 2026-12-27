use std::ops::Range;

use git::repository::LogTextFilter;
use gpui::{Font, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window};

const SUBJECT_ELLIPSIS: &str = "\u{2026}";

pub(super) struct ShapedSubject {
    pub(super) shape: ShapedLine,
    pub(super) match_ranges: Vec<Range<usize>>,
}

pub(super) fn shape_subject(
    subject: SharedString,
    max_width: Pixels,
    font: &Font,
    font_size: Pixels,
    color: Hsla,
    text_filter: Option<&LogTextFilter>,
    window: &Window,
) -> ShapedSubject {
    let text_system = window.text_system();
    let full_match_ranges = text_filter
        .map(|text_filter| text_filter.matching_ranges(&subject))
        .unwrap_or_default();
    let full_runs = subject_runs(&subject, font, color, &full_match_ranges);
    let full = text_system.shape_line(subject.clone(), font_size, &full_runs, None);
    if full.width() <= max_width {
        return ShapedSubject {
            shape: full,
            match_ranges: full_match_ranges,
        };
    }
    let ellipsis = SharedString::new_static(SUBJECT_ELLIPSIS);
    let ellipsis_run = TextRun {
        len: ellipsis.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let ellipsis_width = text_system
        .shape_line(ellipsis, font_size, &[ellipsis_run], None)
        .width();
    let prefix_end = prefix_end_for_width(
        &subject,
        &full,
        (max_width - ellipsis_width).max(Pixels::ZERO),
    );
    let mut text = String::with_capacity(prefix_end + SUBJECT_ELLIPSIS.len());
    text.push_str(&subject[..prefix_end]);
    text.push_str(SUBJECT_ELLIPSIS);
    let truncated: SharedString = text.into();
    let match_ranges = text_filter
        .map(|text_filter| text_filter.matching_ranges(&truncated))
        .unwrap_or_default();
    let runs = subject_runs(&truncated, font, color, &match_ranges);
    let shape = text_system.shape_line(truncated, font_size, &runs, None);
    ShapedSubject {
        shape,
        match_ranges,
    }
}

fn prefix_end_for_width(text: &str, shape: &ShapedLine, budget: Pixels) -> usize {
    let mut prefix_end = 0;
    for run in &shape.runs {
        for glyph in &run.glyphs {
            if glyph.position.x > budget {
                return prefix_end;
            }
            prefix_end = glyph.index.min(text.len());
        }
    }
    prefix_end
}

pub(super) fn text_width(text: &str, font: &Font, font_size: Pixels, window: &Window) -> Pixels {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(
            SharedString::from(text.to_string()),
            font_size,
            &[run],
            None,
        )
        .width()
}

fn subject_runs(
    subject: &str,
    font: &Font,
    color: Hsla,
    match_ranges: &[Range<usize>],
) -> Vec<TextRun> {
    let run = |len: usize| TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = Vec::new();
    let mut position = 0;
    for range in match_ranges {
        if range.start < position || range.end > subject.len() || range.start >= range.end {
            continue;
        }
        if range.start > position {
            runs.push(run(range.start - position));
        }
        runs.push(run(range.end - range.start));
        position = range.end;
    }
    if position < subject.len() {
        runs.push(run(subject.len() - position));
    }
    runs
}
