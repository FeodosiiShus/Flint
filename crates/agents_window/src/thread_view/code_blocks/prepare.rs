use std::ops::Range;

use super::{DiffRow, TAB_WIDTH};
use crate::thread::DiffLine;

pub(super) fn line_width(line: &str) -> usize {
    line.chars().fold(0, |column, character| {
        column + column_advance(character, column)
    })
}

fn column_advance(character: char, column: usize) -> usize {
    if character == '\t' {
        TAB_WIDTH - column % TAB_WIDTH
    } else if character.is_ascii() {
        1
    } else {
        2
    }
}

pub(super) fn expand_tabs(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\t') {
        return std::borrow::Cow::Borrowed(line);
    }
    let mut expanded = String::with_capacity(line.len());
    let mut column = 0;
    for character in line.chars() {
        let width = column_advance(character, column);
        if character == '\t' {
            for _ in 0..width {
                expanded.push(' ');
            }
        } else {
            expanded.push(character);
        }
        column += width;
    }
    std::borrow::Cow::Owned(expanded)
}

fn paired_line_text<'a>(rows: &[DiffRow], lines: &'a [DiffLine], index: usize) -> Option<&'a str> {
    let current = rows.get(index)?;
    let line = lines.get(current.line?)?;
    let other_row = match line {
        DiffLine::Added(_) => rows.get(index.checked_sub(1)?)?,
        DiffLine::Removed(_) => rows.get(index + 1)?,
        _ => return None,
    };
    let other = lines.get(other_row.line?)?;
    match (line, other) {
        (DiffLine::Added(_), DiffLine::Removed(text))
        | (DiffLine::Removed(_), DiffLine::Added(text)) => Some(text.as_str()),
        _ => None,
    }
}

fn changed_word_range(other: &str, current: &str) -> Option<Range<usize>> {
    let prefix = other
        .chars()
        .zip(current.chars())
        .take_while(|(a, b)| a == b)
        .map(|(character, _)| character.len_utf8())
        .sum::<usize>();
    let suffix = other
        .chars()
        .rev()
        .zip(current.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(character, _)| character.len_utf8())
        .sum::<usize>();
    let prefix = prefix.min(current.len());
    let suffix = suffix.min(current.len() - prefix);
    if prefix == 0 && suffix == 0 {
        return None;
    }
    let start = prefix;
    let end = current.len() - suffix;
    (start < end).then_some(start..end)
}

pub(super) fn fill_word_ranges(lines: &[DiffLine], rows: &mut [DiffRow]) {
    for index in 0..rows.len() {
        let Some(line_index) = rows[index].line else {
            continue;
        };
        let Some(line) = lines.get(line_index) else {
            continue;
        };
        let current = match line {
            DiffLine::Added(text) | DiffLine::Removed(text) => text.as_str(),
            DiffLine::Hunk(_) | DiffLine::Context(_) => continue,
        };
        let Some(other) = paired_line_text(rows, lines, index) else {
            continue;
        };
        let current = expand_tabs(current);
        let other = expand_tabs(other);
        let Some(range) = changed_word_range(&other, &current) else {
            continue;
        };
        rows[index].word_range = Some((range.start, range.end));
    }
}
