//! Where the formulas of a text are. Text that only looks like one stays text: prices, shell and
//! PHP variables, regular expressions. When in doubt it is text.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::parser::{
    MarkdownEvent, PARSE_OPTIONS, ParsedMarkdownData, parse_markdown_with_options,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MathSpan {
    /// The formula with its delimiters.
    pub(crate) range: Range<usize>,
    /// What is between them.
    pub(crate) tex: Range<usize>,
    pub(crate) is_display: bool,
}

/// As [`parse_markdown_with_options`], with a [`MarkdownEvent::Math`] for every formula.
///
/// What a formula is made of means other things in Markdown, such as `_` and `\\[`, so the parser
/// gets a text of the same length in which every formula is a word of letters.
pub(crate) fn parse_with_formulas(
    text: &str,
    parse_html: bool,
    parse_heading_slugs: bool,
    parse_metadata_blocks: bool,
) -> ParsedMarkdownData {
    let spans = find(text, PARSE_OPTIONS);
    let masked = mask(text, &spans);
    let mut data = parse_markdown_with_options(
        &masked,
        parse_html,
        parse_heading_slugs,
        parse_metadata_blocks,
    );
    if !spans.is_empty() {
        data.events = with_formulas(data.events, &spans);
    }
    data
}

fn mask(text: &str, spans: &[MathSpan]) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut end = 0;
    for span in spans {
        masked.push_str(text.get(end..span.range.start).unwrap_or_default());
        let formula = text.get(span.range.clone()).unwrap_or_default();
        for byte in formula.bytes() {
            masked.push(if byte == b'\n' { '\n' } else { 'x' });
        }
        end = span.range.end;
    }
    masked.push_str(text.get(end..).unwrap_or_default());
    masked
}

fn with_formulas(
    events: Vec<(Range<usize>, MarkdownEvent)>,
    spans: &[MathSpan],
) -> Vec<(Range<usize>, MarkdownEvent)> {
    let mut result = Vec::with_capacity(events.len() + spans.len());
    let mut spans = spans.iter().peekable();
    let mut pushed_up_to = 0;
    for (range, event) in events {
        let is_in_line = matches!(
            event,
            MarkdownEvent::Text | MarkdownEvent::SoftBreak | MarkdownEvent::HardBreak
        );
        if !is_in_line {
            result.push((range, event));
            continue;
        }
        let mut start = range.start.max(pushed_up_to);
        while let Some(span) = spans.peek()
            && span.range.start < range.end
        {
            if start < span.range.start {
                result.push((start..span.range.start, event.clone()));
            }
            if pushed_up_to <= span.range.start {
                let formula = MarkdownEvent::Math {
                    tex: span.tex.clone(),
                    is_display: span.is_display,
                };
                result.push((span.range.clone(), formula));
                pushed_up_to = span.range.end;
            }
            start = start.max(span.range.end);
            if span.range.end > range.end {
                break;
            }
            spans.next();
        }
        if start < range.end {
            result.push((start..range.end, event));
        }
    }
    result
}

/// The formulas of `text`, in their order.
pub(crate) fn find(text: &str, options: Options) -> Vec<MathSpan> {
    if !text.contains('$') && !text.contains("\\(") && !text.contains("\\[") {
        return Vec::new();
    }
    let verbatim = verbatim_ranges(text, options);
    let mut spans = Vec::new();
    let mut verbatim = verbatim.iter().peekable();
    let mut index = 0;
    while let Some(character) = text.get(index..).and_then(|rest| rest.chars().next()) {
        while verbatim.next_if(|range| range.end <= index).is_some() {}
        if let Some(range) = verbatim.peek()
            && range.start <= index
        {
            index = range.end;
            continue;
        }
        let limit = verbatim.peek().map_or(text.len(), |range| range.start);
        let found = match character {
            '$' | '\\' => span_at(text, index, limit),
            _ => None,
        };
        match found {
            Some(span) => {
                index = span.range.end;
                spans.push(span);
            }
            // An escaped character is not the start of anything.
            None if character == '\\' => {
                index += 1 + text
                    .get(index + 1..)
                    .and_then(|rest| rest.chars().next())
                    .map_or(0, char::len_utf8);
            }
            None if character == '$' => {
                index += text
                    .get(index..)
                    .map_or(1, |rest| rest.len() - rest.trim_start_matches('$').len());
            }
            None => index += character.len_utf8(),
        }
    }
    spans
}

/// The parts of `text` that are shown as they are written.
fn verbatim_ranges(text: &str, options: Options) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Code(_) | Event::Html(_) | Event::InlineHtml(_) => ranges.push(range),
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)) => {
                ranges.push(range)
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                // Only the address of a link, its words may have formulas.
                let link = text.get(range.clone()).unwrap_or_default();
                if let Some(address) = link.rfind("](") {
                    ranges.push(range.start + address..range.end);
                }
            }
            _ => {}
        }
    }
    ranges.sort_by_key(|range| range.start);
    ranges
}

/// The formula that starts at `start` and ends before `limit`.
fn span_at(text: &str, start: usize, limit: usize) -> Option<MathSpan> {
    let rest = text.get(start..limit)?;
    let (open, close, is_display) = if rest.starts_with("$$") {
        ("$$", "$$", true)
    } else if rest.starts_with("\\[") {
        ("\\[", "\\]", true)
    } else if rest.starts_with("\\(") {
        ("\\(", "\\)", false)
    } else if rest.starts_with('$') {
        ("$", "$", false)
    } else {
        return None;
    };
    let inside = rest.get(open.len()..)?;
    let length = if open == "$" {
        dollar_end(text.get(..start)?, inside)?
    } else {
        inside.find(close)?
    };
    let tex = inside.get(..length)?;
    let mut lines = tex.split('\n').skip(1).peekable();
    let mut has_blank_line = false;
    while let Some(line) = lines.next() {
        has_blank_line |= lines.peek().is_some() && line.trim().is_empty();
    }
    if has_blank_line || !is_formula(tex.trim()) {
        return None;
    }
    let tex_start = start + open.len();
    Some(MathSpan {
        range: start..tex_start + length + close.len(),
        tex: tex_start..tex_start + length,
        is_display,
    })
}

/// Where the `$` that closes a formula is, by the rules of Pandoc and a stricter one: no letter
/// or digit follows it, as in `$HOME/$USER`.
fn dollar_end(before: &str, inside: &str) -> Option<usize> {
    let opens_in_a_word = before
        .chars()
        .next_back()
        .is_some_and(|character| character.is_alphanumeric() || character == '\\');
    if opens_in_a_word || inside.starts_with(char::is_whitespace) {
        return None;
    }
    let mut escaped = false;
    for (index, character) in inside.char_indices() {
        if character == '\n' {
            return None;
        }
        if character == '$' && !escaped {
            let content = inside.get(..index)?;
            let followed_by = inside.get(index + 1..)?.chars().next();
            let closes = !content.is_empty()
                && !content.ends_with(char::is_whitespace)
                && !followed_by.is_some_and(|next| next.is_alphanumeric() || next == '$');
            return closes.then_some(index);
        }
        escaped = character == '\\' && !escaped;
    }
    None
}

fn is_formula(tex: &str) -> bool {
    let has_command = tex
        .split('\\')
        .skip(1)
        .any(|rest| rest.starts_with(|character: char| character.is_ascii_alphabetic()));
    if tex.is_empty() {
        return false;
    }
    if has_command {
        return true;
    }
    let is_code = ["$", "`", "&&", "||", "::", "//", ";", "->", "=>"]
        .iter()
        .any(|mark| tex.contains(mark));
    let is_cut = ['|', ',', '.', '/', ':', '=']
        .iter()
        .any(|mark| tex.starts_with(*mark) || tex.ends_with(*mark));
    let has_words = tex
        .split(|character: char| !character.is_alphabetic())
        .any(|word| word.chars().count() > 3);
    if is_code || is_cut || has_words {
        return false;
    }
    let has_operator = tex.contains(['^', '_', '{', '=', '<', '>', '+', '-', '*', '/', '(', '\'']);
    // A number alone is a footnote or a price, as in `\\[1\\]`.
    let is_one_name = tex.starts_with(char::is_alphabetic)
        && tex.chars().count() <= 2
        && tex.chars().all(char::is_alphanumeric);
    has_operator || is_one_name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formulas(text: &str) -> Vec<(&str, bool)> {
        find(text, PARSE_OPTIONS)
            .into_iter()
            .map(|span| (text.get(span.tex).unwrap_or_default(), span.is_display))
            .collect()
    }

    #[test]
    fn formulas_are_found_in_every_notation() {
        let cases: &[(&str, &[(&str, bool)])] = &[
            ("Energy is $E = mc^2$.", &[("E = mc^2", false)]),
            (
                "$x$ and $n+1$, or $O(n^2)$",
                &[("x", false), ("n+1", false), ("O(n^2)", false)],
            ),
            ("$$\\frac{a}{b}$$", &[("\\frac{a}{b}", true)]),
            ("$$\na_i + b_j\n$$", &[("\na_i + b_j\n", true)]),
            (
                "so \\(a^2\\) and\n\\[\n\\sum_i i\n\\]",
                &[("a^2", false), ("\\sum_i i", true)],
            ),
            ("Для $\\alpha_1$ — так", &[("\\alpha_1", false)]),
        ];
        for (text, expected) in cases {
            let found = formulas(text);
            let found: Vec<_> = found
                .iter()
                .map(|(tex, display)| (tex.trim(), *display))
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .map(|(tex, display)| (tex.trim(), *display))
                .collect();
            assert_eq!(found, expected, "{text}");
        }
    }

    #[test]
    fn a_formula_is_one_event_among_the_text() {
        let text = "a $x_1$ *b* $$\ny^2\n$$";
        let events = parse_with_formulas(text, false, false, false).events;
        let shown: Vec<_> = events
            .iter()
            .filter_map(|(range, event)| match event {
                MarkdownEvent::Text => Some(text.get(range.clone()).unwrap_or_default()),
                MarkdownEvent::Math { tex, .. } => text.get(tex.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["a ", "x_1", " ", "b", " ", "\ny^2\n"]);
    }

    #[test]
    fn what_only_looks_like_a_formula_stays_text() {
        for text in [
            "It costs $5 and $10.",
            "Between $5-$10 a month, $6/$7",
            "$HOME, $1 and $2",
            "export PATH=$HOME/bin:$PATH",
            "cd $HOME && echo $PATH",
            "`$a^2$` and\n```sh\necho $x^$y\n```",
            "    $x = 1$",
            "$this->name = $name;",
            "The regex ^a$|^b$ matches",
            "A citation \\[1\\] and \\(see below\\)",
            "escaped \\$x^2\\$",
            "[link](https://example.com/$a_1$)",
            "open $x^2 only",
            "two\n$$\n\nparagraphs\n\n$$",
        ] {
            assert_eq!(formulas(text), Vec::new(), "{text}");
        }
    }
}
