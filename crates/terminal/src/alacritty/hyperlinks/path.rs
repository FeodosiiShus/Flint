use alacritty_terminal::{
    event::EventListener,
    grid::Dimensions,
    index::Direction as AlacDirection,
    term::{Term, cell::Flags, search::Match},
};
use log::{info, warn};
use regex::Regex;
use std::{ops::RangeInclusive, time::Instant};

use super::*;

#[derive(Clone, Copy)]
pub(super) struct PathSearch {
    pub(super) start: AlacPoint,
    pub(super) end: AlacPoint,
    pub(super) hovered: AlacPoint,
}

impl RegexSearches {
    pub(super) fn path_match<T: EventListener>(
        &mut self,
        term: &Term<T>,
        search: PathSearch,
    ) -> Option<(String, Match)> {
        if self.path_hyperlink_regexes.is_empty() || self.path_hyperlink_timeout.as_millis() == 0 {
            return None;
        }
        debug_assert!(search.start <= search.hovered);
        debug_assert!(search.end >= search.hovered);
        let search_start_time = Instant::now();
        let (line, hovered_point_byte_offset) = line_with_hovered_offset(term, search)?;
        let geometry = LineGeometry {
            term,
            line: &line,
            line_start: search.start,
            hovered: search.hovered,
            hovered_byte_offset: hovered_point_byte_offset,
        };

        for regex in &self.path_hyperlink_regexes {
            match geometry.find_match(regex) {
                LineMatchResult::Found(found) => return Some(found),
                LineMatchResult::MatchedNoHyperlink => return None,
                LineMatchResult::NoMatch => {}
            }
            if let Some((elapsed_time, timeout)) =
                timed_out(search_start_time, self.path_hyperlink_timeout)
            {
                warn!(
                    "Timed out processing path hyperlink regexes after {}ms",
                    elapsed_time.as_millis()
                );
                info!(
                    "{}ms time out specified in `terminal.path_hyperlink_timeout_ms`",
                    timeout.as_millis()
                );
                return None;
            }
        }

        None
    }
}

fn timed_out(start: Instant, timeout: Duration) -> Option<(Duration, Duration)> {
    let elapsed_time = Instant::now().saturating_duration_since(start);
    (elapsed_time > timeout).then_some((elapsed_time, timeout))
}

fn line_with_hovered_offset<T: EventListener>(
    term: &Term<T>,
    search: PathSearch,
) -> Option<(String, usize)> {
    let (mut line, hovered_point_byte_offset) = build_terminal_line(term, search);
    let hovered_point_byte_offset = hovered_point_byte_offset?;
    let line_len = line.trim_ascii_end().len();
    line.truncate(line_len);
    if line.len() <= hovered_point_byte_offset {
        return None;
    }
    Some((line, hovered_point_byte_offset))
}

fn build_terminal_line<T: EventListener>(
    term: &Term<T>,
    search: PathSearch,
) -> (String, Option<usize>) {
    // This used to be: `let line = term.bounds_to_string(line_start, line_end)`, however, that
    // api compresses tab characters into a single space, whereas we require a cell accurate
    // string representation of the line. The below algorithm does this, but seems a bit odd.
    // Maybe there is a clean api for doing this, but I couldn't find it.
    let mut line = String::with_capacity(
        (search.end.line.0 - search.start.line.0 + 1) as usize * term.grid().columns(),
    );
    let Some(first_cell) = cell_at(term.grid(), search.start) else {
        return (line, None);
    };
    let mut prev_len = 0;
    line.push(first_cell.c);
    let mut hovered_point_byte_offset = None;

    if search.start == search.hovered {
        hovered_point_byte_offset = Some(0);
    }

    for cell in term.grid().iter_from(search.start) {
        if cell.point > search.end {
            break;
        }

        if !cell.flags.intersects(WIDE_CHAR_SPACERS) {
            prev_len = line.len();
            match cell.c {
                ' ' | '\t' => line.push(' '),
                c => line.push(c),
            }
        }

        if cell.point == search.hovered {
            debug_assert!(hovered_point_byte_offset.is_none());
            hovered_point_byte_offset = Some(prev_len);
        }
    }
    (line, hovered_point_byte_offset)
}

struct LineGeometry<'a, T> {
    term: &'a Term<T>,
    line: &'a str,
    line_start: AlacPoint,
    hovered: AlacPoint,
    hovered_byte_offset: usize,
}

enum LineMatchResult {
    Found((String, Match)),
    MatchedNoHyperlink,
    NoMatch,
}

struct CapturedMatch {
    path_range: StdRange<usize>,
    link_range: StdRange<usize>,
    position: Option<(u32, Option<u32>)>,
}

impl<T: EventListener> LineGeometry<'_, T> {
    fn find_match(&self, regex: &Regex) -> LineMatchResult {
        let mut path_found = false;

        for captures in regex.captures_iter(self.line) {
            path_found = true;
            let Some(captured) = captured_match(&captures, self.line) else {
                continue;
            };
            if !captured.link_range.contains(&self.hovered_byte_offset) {
                continue;
            }
            if let Some(found) =
                self.found_from_range(captured.path_range, captured.link_range, captured.position)
                && found.1.contains(&self.hovered)
            {
                return LineMatchResult::Found(found);
            }
        }

        if path_found {
            LineMatchResult::MatchedNoHyperlink
        } else {
            LineMatchResult::NoMatch
        }
    }

    fn advance_point_by_str(&self, mut point: AlacPoint, s: &str) -> AlacPoint {
        for _ in s.chars() {
            point = self.term.expand_wide(point, AlacDirection::Right).add(
                self.term,
                Boundary::Grid,
                1,
            );
        }

        // There does not appear to be an alacritty api that is
        // "move to start of current wide char", so we have to do it ourselves.
        let Some(flags) = cell_at(self.term.grid(), point).map(|cell| cell.flags) else {
            return point;
        };
        if flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            AlacPoint::new(point.line + 1, Column(0))
        } else if flags.contains(Flags::WIDE_CHAR_SPACER) {
            AlacPoint::new(point.line, point.column - 1)
        } else {
            point
        }
    }

    fn found_from_range(
        &self,
        path_range: StdRange<usize>,
        link_range: StdRange<usize>,
        position: Option<(u32, Option<u32>)>,
    ) -> Option<(String, RangeInclusive<AlacPoint>)> {
        let link_start =
            self.advance_point_by_str(self.line_start, self.line.get(..link_range.start)?);
        let link_end = self.advance_point_by_str(link_start, self.line.get(link_range)?);
        let link_match = link_start
            ..=self.term.expand_wide(link_end, AlacDirection::Left).sub(
                self.term,
                Boundary::Grid,
                1,
            );

        let mut path = self.line.get(path_range)?.to_string();
        position.inspect(|(line, column)| {
            path += &format!(":{line}");
            column.inspect(|column| path += &format!(":{column}"));
        });
        Some((path, link_match))
    }
}

fn captured_match(captures: &regex::Captures<'_>, line: &str) -> Option<CapturedMatch> {
    let match_range = captures.get(0)?.range();
    let (mut path_range, position) = if let Some(path) = captures.name("path") {
        let parse = |name: &str| {
            captures
                .name(name)
                .and_then(|capture| capture.as_str().parse().ok())
        };

        (
            path.range(),
            parse("line").map(|line| (line, parse("column"))),
        )
    } else {
        (match_range.clone(), None)
    };
    let mut link_range = captures
        .name("link")
        .map_or_else(|| match_range.clone(), |link| link.range());

    // Strip prefix up to the first unbalanced `(` in the matched path.
    // This handles delimiter parens like `Update(.claude/SKILL.md)` while
    // preserving balanced parens in filenames like `file(copy).txt`.
    // Analogous to `sanitize_url_punctuation` which strips unbalanced
    // trailing `)` from URLs.
    if let Some(trim) = first_unbalanced_open_paren(line.get(path_range.clone())?) {
        path_range.start += trim;
        link_range.start = link_range.start.max(path_range.start);
    }

    Some(CapturedMatch {
        path_range,
        link_range,
        position,
    })
}

/// Returns the byte offset just past the first unbalanced `(` in `s`, or `None`
/// if all parentheses are balanced. Used to strip prefixes like `Update(` from
/// path matches while preserving balanced parens in filenames like `file(copy).txt`.
fn first_unbalanced_open_paren(s: &str) -> Option<usize> {
    let mut balance: i32 = 0;
    let mut first_unmatched = None;
    for (i, c) in s.char_indices() {
        match c {
            '(' => {
                if balance == 0 {
                    first_unmatched = Some(i + c.len_utf8());
                }
                balance += 1;
            }
            ')' => {
                balance -= 1;
                if balance <= 0 {
                    balance = 0;
                    first_unmatched = None;
                }
            }
            _ => {}
        }
    }
    first_unmatched.filter(|_| balance > 0)
}
