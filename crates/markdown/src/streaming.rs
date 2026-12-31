//! Text that is still being written ends anywhere, also in the middle of its markup. Read as it
//! is, `Changes:\n-` is a heading until the space of the list item comes, and `**bo` shows its
//! asterisks until the closing ones do. This works out what to parse instead.

use std::{borrow::Cow, ops::Range};

fn suffix_from(text: &str, index: usize) -> &str {
    text.get(index..).unwrap_or("")
}

fn prefix_to(text: &str, index: usize) -> &str {
    text.get(..index).unwrap_or("")
}

fn slice_range(text: &str, range: Range<usize>) -> &str {
    text.get(range).unwrap_or("")
}

/// `source` without the markup at its end that can still become something else, and with the ends
/// of the markup that is open. Once all of the text is there, it has to be parsed as it is.
pub(crate) fn complete(source: &str) -> Cow<'_, str> {
    let Tail {
        block_start,
        open_fence,
    } = tail_of(source);
    let last_line_start = source.rfind('\n').map_or(0, |newline| newline + 1);
    let last_line = suffix_from(source, last_line_start);
    if let Some(fence) = open_fence {
        let line = last_line.trim();
        let is_partial_end =
            !line.is_empty() && line.len() < fence.length && is_run_of(line, fence.character);
        return if is_partial_end && block_start < last_line_start {
            Cow::Borrowed(prefix_to(source, last_line_start))
        } else {
            Cow::Borrowed(source)
        };
    }

    let mut lines = line_ranges(source, block_start);
    if let Some(table) = lines
        .iter()
        .position(|line| is_table_row(slice_range(source, line.clone())))
        && let Some(table_lines) = lines.get(table..)
        && let Some(completed) = complete_table_head(source, table_lines)
    {
        return Cow::Owned(completed);
    }
    let mut end = source.len();
    if is_unfinished_marker(last_line) {
        end = last_line_start;
        lines.pop();
    }
    let mut completed = prefix_to(source, end).to_string();
    if let Some(inline_start) = inline_start(source, &lines) {
        let inline = completed.split_off(inline_start);
        complete_inline(&inline, &mut completed);
    }
    if completed == source {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(completed)
    }
}

struct Fence {
    character: char,
    length: usize,
}

struct Tail {
    /// Where the block the text ends in starts, which is after the last empty line.
    block_start: usize,
    /// The fence of the code block the text ends in.
    open_fence: Option<Fence>,
}

fn tail_of(source: &str) -> Tail {
    let mut tail = Tail {
        block_start: 0,
        open_fence: None,
    };
    for line in line_ranges(source, 0) {
        let text = slice_range(source, line.clone());
        match &tail.open_fence {
            Some(fence) => {
                let text = text.trim();
                if text.len() >= fence.length && is_run_of(text, fence.character) {
                    tail.open_fence = None;
                    tail.block_start = line.end;
                }
            }
            None => {
                if text.trim().is_empty() {
                    tail.block_start = line.end;
                } else if let Some(fence) = opening_fence(suffix_from(text, marker_length(text))) {
                    // A line of only a fence may yet be the start of an inline code span, but
                    // then it is not shown either.
                    let is_whole = text.ends_with('\n') || !is_run_of(text.trim(), fence.character);
                    if is_whole {
                        tail.open_fence = Some(fence);
                        tail.block_start = line.start;
                    }
                }
            }
        }
    }
    tail
}

/// The lines of `source` from `start` on, each with its newline.
fn line_ranges(source: &str, start: usize) -> Vec<Range<usize>> {
    suffix_from(source, start)
        .split_inclusive('\n')
        .scan(start, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some(start..*offset)
        })
        .collect()
}

fn is_run_of(text: &str, character: char) -> bool {
    !text.is_empty() && text.chars().all(|other| other == character)
}

fn opening_fence(text: &str) -> Option<Fence> {
    let character = text
        .chars()
        .next()
        .filter(|first| matches!(first, '`' | '~'))?;
    let length = run_length(text, character);
    let info = suffix_from(text, length);
    (length >= 3 && !(character == '`' && info.contains('`')))
        .then_some(Fence { character, length })
}

fn run_length(text: &str, character: char) -> usize {
    text.chars().take_while(|other| *other == character).count() * character.len_utf8()
}

/// How much of a line is its indentation and the markers of the quotes and list items it is in.
fn marker_length(line: &str) -> usize {
    let mut length = 0;
    loop {
        let Some(rest) = line.get(length..) else {
            return length;
        };
        let trimmed = rest.trim_start_matches([' ', '\t']);
        length += rest.len() - trimmed.len();
        let marker = if trimmed.starts_with('>') {
            1
        } else {
            list_marker_length(trimmed)
        };
        if marker == 0 {
            return length;
        }
        length += marker;
    }
}

/// The length of `- ` or `1. ` at the start of `text`, 0 when there is none.
fn list_marker_length(text: &str) -> usize {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let marker = if digits > 0 {
        match text.as_bytes().get(digits) {
            Some(b'.' | b')') if digits <= 9 => digits + 1,
            _ => return 0,
        }
    } else if text.starts_with(['-', '*', '+']) {
        1
    } else {
        return 0;
    };
    match text.as_bytes().get(marker) {
        Some(b' ' | b'\t') => marker + 1,
        _ => 0,
    }
}

/// Whether the last line has nothing but markup so far: a `-` can become a list item, the
/// underline of a heading or a rule.
fn is_unfinished_marker(line: &str) -> bool {
    if line.is_empty() || line.ends_with('\n') {
        return false;
    }
    let rest = suffix_from(line, marker_length(line)).trim();
    if rest.is_empty() {
        return true;
    }
    let is_task_box =
        marker_length(line) > 0 && matches!(rest, "[" | "[ " | "[x" | "[X" | "[ ]" | "[x]" | "[X]");
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let is_number =
        (1..=9).contains(&digits) && matches!(suffix_from(rest, digits), "" | "." | ")");
    is_task_box
        || is_number
        || rest.chars().all(|character| {
            matches!(
                character,
                '-' | '*' | '+' | '=' | '#' | '`' | '|' | '>' | '_' | '~' | ' '
            )
        })
}

fn is_table_row(line: &str) -> bool {
    let line = line.trim();
    line.len() > 1 && line.starts_with('|')
}

/// The text with a whole line under the head of its last table, which only that line makes a
/// table. `None` when the line is there, or cannot become one.
fn complete_table_head(source: &str, table: &[Range<usize>]) -> Option<String> {
    let (head, delimiters) = match table {
        [head] => (head, ""),
        [head, delimiters] => (head, slice_range(source, delimiters.clone())),
        _ => return None,
    };
    if delimiters.ends_with('\n')
        || !delimiters
            .chars()
            .all(|character| matches!(character, '|' | '-' | ':' | ' '))
    {
        return None;
    }
    let mut completed = prefix_to(source, head.end).trim_end().to_string();
    if delimiters.is_empty() && !slice_range(source, head.clone()).ends_with('\n') {
        let last_cell = last_cell_start(slice_range(source, head.clone())) + head.start;
        let cell = completed.split_off(last_cell.min(completed.len()));
        complete_inline(&cell, &mut completed);
    }
    let column_count = cells(suffix_from(&completed, head.start)).len();
    let given = cells(delimiters);
    if given.len() > column_count {
        return None;
    }
    completed.push_str("\n|");
    for column in 0..column_count {
        let given = given
            .get(column)
            .map(|cell| cell.trim())
            .filter(|cell| is_delimiter(cell));
        completed.push_str(given.unwrap_or("---"));
        completed.push('|');
    }
    Some(completed)
}

fn is_delimiter(cell: &str) -> bool {
    let dashes = cell.strip_prefix(':').unwrap_or(cell);
    is_run_of(dashes.strip_suffix(':').unwrap_or(dashes), '-')
}

fn cells(row: &str) -> Vec<&str> {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let mut cells = Vec::new();
    let mut start = 0;
    for separator in separators(row) {
        cells.push(slice_range(row, start..separator));
        start = separator + 1;
    }
    let rest = suffix_from(row, start);
    if !rest.trim().is_empty() {
        cells.push(rest);
    }
    cells
}

/// Where the `|` between the cells of a row are.
fn separators(row: &str) -> impl Iterator<Item = usize> + '_ {
    row.match_indices('|')
        .map(|(index, _)| index)
        .filter(|index| !prefix_to(row, *index).ends_with('\\'))
}

fn last_cell_start(row: &str) -> usize {
    separators(row).last().map_or(0, |separator| separator + 1)
}

/// Where the text starts in which emphasis, code and links at the end of `lines` can be open.
fn inline_start(source: &str, lines: &[Range<usize>]) -> Option<usize> {
    let mut start = lines.first()?.start;
    let mut follows_heading = false;
    for line in lines {
        let text = slice_range(source, line.clone());
        let marker = marker_length(text);
        let content = suffix_from(text, marker);
        let heading_marker = run_length(content, '#');
        let is_heading = (1..=6).contains(&heading_marker)
            && suffix_from(content, heading_marker).starts_with(' ');
        if is_table_row(content) {
            start = line.start + last_cell_start(text);
        } else if is_heading {
            start = line.start + marker + heading_marker + 1;
        } else if follows_heading || marker > text.len() - text.trim_start().len() {
            start = line.start + marker;
        }
        follows_heading = is_heading;
    }
    Some(start)
}

struct OpenEmphasis {
    character: char,
    length: usize,
    /// Where it starts in the completed text.
    start: usize,
}

/// Adds `text` to `completed` with its open emphasis, code and links closed, and without what
/// can still become the start or the end of one.
fn complete_inline(text: &str, completed: &mut String) {
    let mut open: Vec<OpenEmphasis> = Vec::new();
    let mut code_end = None;
    let mut index = 0;
    while let Some(rest) = text.get(index..)
        && let Some(character) = rest.chars().next()
    {
        let previous = prefix_to(text, index).chars().next_back();
        let follows_word = previous.is_some_and(char::is_alphanumeric);
        let follows_space = previous.is_none_or(char::is_whitespace);
        let run = run_length(rest, character);
        let after_run = suffix_from(rest, run);
        let mut taken = character.len_utf8();
        match character {
            '\\' => match after_run.chars().next() {
                Some(escaped) if run == 1 => taken += escaped.len_utf8(),
                Some(_) => {}
                None if run % 2 == 1 => break,
                None => {}
            },
            '`' => {
                taken = match closing_ticks(after_run, run) {
                    Some(end) => run + end,
                    None => {
                        let content = without_end_of(after_run, '`', run);
                        if !content.trim().is_empty() {
                            completed.push_str(prefix_to(rest, run));
                            completed.push_str(content);
                            code_end = Some(prefix_to(rest, run));
                        }
                        break;
                    }
                }
            }
            '*' | '_' | '~' if character != '~' || run == 2 || after_run.is_empty() => {
                let closes =
                    !follows_space && open.iter().any(|emphasis| emphasis.character == character);
                if after_run.trim().is_empty() && !closes {
                    break;
                }
                taken = run;
                let mut left = run;
                if closes {
                    let needed = open
                        .iter()
                        .rfind(|emphasis| emphasis.character == character)
                        .map_or(0, |emphasis| emphasis.length);
                    if after_run.is_empty() && left < needed {
                        // The rest of its end is still to come.
                        break;
                    }
                    while left > 0
                        && let Some(position) = open
                            .iter()
                            .rposition(|emphasis| emphasis.character == character)
                    {
                        open.truncate(position + 1);
                        if let Some(emphasis) = open.last_mut() {
                            let closed = emphasis.length.min(left);
                            left -= closed;
                            emphasis.length -= closed;
                            if emphasis.length == 0 {
                                open.pop();
                            }
                        }
                    }
                }
                let opens = left > 0
                    && !follows_word
                    && after_run
                        .chars()
                        .next()
                        .is_some_and(|next| !next.is_whitespace());
                if opens {
                    open.push(OpenEmphasis {
                        character,
                        length: left,
                        start: completed.len() + run - left,
                    });
                }
            }
            '!' if after_run.starts_with('[') => match link_end(after_run) {
                LinkEnd::At(end) => taken = run + end,
                LinkEnd::None => {}
                LinkEnd::OpenText | LinkEnd::Undecided(_) | LinkEnd::OpenAddress(_) => break,
            },
            '[' => match link_end(rest) {
                LinkEnd::At(_) | LinkEnd::None => {}
                LinkEnd::OpenText => {
                    if after_run.starts_with('^') || after_run.is_empty() {
                        break;
                    }
                    // Most brackets become links, which show only their text.
                    index += taken;
                    continue;
                }
                LinkEnd::Undecided(text) => {
                    completed.push_str(text);
                    break;
                }
                LinkEnd::OpenAddress(address_start) => {
                    let address = suffix_from(rest, address_start);
                    let address = address.split_whitespace().next().unwrap_or_default();
                    completed.push_str(prefix_to(rest, address_start));
                    completed.push_str(address);
                    completed.push(')');
                    break;
                }
            },
            ']' if after_run.starts_with('(') => {
                if let Some(close) = after_run.find(')') {
                    taken = run + close + 1;
                }
            }
            '<' => {
                let is_open_tag = !rest.contains(['>', ' ', '\n'])
                    && after_run
                        .chars()
                        .next()
                        .is_none_or(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!'));
                if is_open_tag {
                    break;
                }
            }
            // These become dashes and curly quotes with what follows.
            '-' if after_run.is_empty() && (follows_space || run > 1) => break,
            '-' => taken = run,
            '"' | '\'' if after_run.is_empty() && follows_space => break,
            _ => {}
        }
        completed.push_str(prefix_to(rest, taken));
        index += taken;
    }

    let space = completed.split_off(completed.trim_end().len());
    if let Some(ticks) = code_end {
        completed.push_str(ticks);
    }
    while let Some(emphasis) = open.pop() {
        if completed.len() <= emphasis.start + emphasis.length {
            completed.truncate(emphasis.start);
            completed.truncate(completed.trim_end().len());
        } else {
            completed.extend(std::iter::repeat_n(emphasis.character, emphasis.length));
        }
    }
    completed.push_str(&space);
}

/// Where the code span that `length` backticks start ends in the text after them.
fn closing_ticks(text: &str, length: usize) -> Option<usize> {
    let mut index = 0;
    while let Some(text_at_index) = text.get(index..)
        && let Some(ticks) = text_at_index.find('`')
    {
        index += ticks;
        let Some(at_ticks) = text.get(index..) else {
            break;
        };
        let run = run_length(at_ticks, '`');
        index += run;
        if run == length {
            return Some(index);
        }
    }
    None
}

/// `text` without the run of `character` at its end, when that is shorter than `length`.
fn without_end_of(text: &str, character: char, length: usize) -> &str {
    let content = text.trim_end_matches(character);
    if text.len() - content.len() < length {
        content
    } else {
        text
    }
}

enum LinkEnd<'a> {
    /// The brackets are those of a whole link, which ends here.
    At(usize),
    /// The brackets are only brackets.
    None,
    OpenText,
    /// The text ends with the brackets around this, which may still become a link.
    Undecided(&'a str),
    /// The address starts here and has no end.
    OpenAddress(usize),
}

fn link_end(text: &str) -> LinkEnd<'_> {
    let mut depth = 0;
    let mut end = None;
    for (index, character) in text.char_indices() {
        match character {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(index);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(end) = end else {
        return LinkEnd::OpenText;
    };
    let after = suffix_from(text, end + 1);
    if after.is_empty() {
        LinkEnd::Undecided(slice_range(text, 1..end))
    } else if after.starts_with('(') {
        match after.find(')') {
            Some(close) => LinkEnd::At(end + 1 + close + 1),
            None => LinkEnd::OpenAddress(end + 2),
        }
    } else {
        LinkEnd::None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd, parse_markdown_with_options};

    /// The letters `source` shows, each with what makes it look the way it does.
    fn shown(source: &str) -> Vec<(char, Vec<&'static str>)> {
        let parsed = parse_markdown_with_options(source, false, false, false);
        let mut looks = Vec::new();
        let mut letters = Vec::new();
        let look_of = |tag: &MarkdownTag| match tag {
            MarkdownTag::Heading { .. } => "heading",
            MarkdownTag::Strong => "strong",
            MarkdownTag::Emphasis => "emphasis",
            MarkdownTag::Strikethrough => "strikethrough",
            MarkdownTag::CodeBlock { .. } => "code block",
            MarkdownTag::Item => "item",
            MarkdownTag::TableCell => "cell",
            MarkdownTag::BlockQuote(_) => "quote",
            _ => "",
        };
        let mut show = |text: &str, looks: &[&'static str], is_code: bool| {
            let mut look = looks
                .iter()
                .copied()
                .filter(|look| !look.is_empty())
                .collect::<Vec<_>>();
            if is_code {
                look.push("code");
            }
            letters.extend(
                // Dots become an ellipsis in the place where they already were.
                text.replace('…', "...")
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .map(|character| (character, look.clone())),
            );
        };
        for (range, event) in &parsed.events {
            match event {
                MarkdownEvent::Start(tag) => looks.push(look_of(tag)),
                MarkdownEvent::End(MarkdownTagEnd::Image) | MarkdownEvent::End(_) => {
                    looks.pop();
                }
                MarkdownEvent::Text => show(&source[range.clone()], &looks, false),
                MarkdownEvent::SubstitutedText(text) => show(text, &looks, false),
                MarkdownEvent::Code => show(source[range.clone()].trim_matches('`'), &looks, true),
                MarkdownEvent::Rule => show("—", &["rule"], false),
                _ => {}
            }
        }
        letters
    }

    pub(crate) const TEXTS: [&str; 14] = [
        "Changes:\n- one\n- two\n  - nested\n\n1. first\n2. next\n\nEnd.",
        "Text\n\n---\n\nMore - with dashes -- and more.",
        "A **bold** word, *one* more, ***both*** and `code` here, __too__ and _this_.",
        "**Bold *with emphasis* inside** and `a **literal** b`.",
        "See [the docs](https://a.dev/b_c) and [`code`](src/main.rs) now.",
        "**[a link](https://a.dev)** and **`code`**: done.",
        "| In | **Out** |\n|:---|---:|\n| `1` | 2 |\n| 3 | *4* |\n\nAfter.",
        "Results:\n| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n",
        "Run:\n```rust\nlet a = b[1] * c;\n// **not bold**\n```\nDone **now**.",
        "- item\n  ```sh\n  ls -la\n  ```\n- [ ] open\n- [x] closed\n",
        "# Title\nText with 2 * 3 * 4 and snake_case_name.\n## Second **bold**\n> A *quote*\n",
        "~~gone~~ and ~5 minutes, \"quoted\" text... and it's fine.",
        "Ответ: **жирный** текст, `код` и [ссылка](https://a.dev).\n- пункт\n",
        "```\nplain\n```\n\n```\nsecond\n```",
    ];

    #[test]
    fn every_beginning_of_a_text_shows_the_beginning_of_all_of_it() {
        let mut problems = Vec::new();
        for text in TEXTS {
            let all = shown(text);
            for (end, _) in text.char_indices() {
                let beginning = &text[..end];
                let completed = complete(beginning);
                let shown = shown(&completed);
                if !all.starts_with(&shown) {
                    problems.push(format!("{beginning:?} is read as {completed:?}: {shown:?}"));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// How many letters of `text` may wait at once: those of a word whose marker is not decided.
    const WAITING_LETTERS: usize = 3;

    #[test]
    fn only_markers_wait_for_what_follows() {
        for text in TEXTS {
            for (end, _) in text.char_indices() {
                let beginning = &text[..end];
                let letters = |letters: Vec<(char, Vec<&'static str>)>| {
                    letters
                        .iter()
                        .filter(|(character, _)| character.is_alphabetic())
                        .count()
                };
                let completed = letters(shown(&complete(beginning)));
                let as_it_is = letters(shown(beginning));
                let is_in_address = beginning
                    .rfind("](")
                    .is_some_and(|address| !beginning[address..].contains(')'));
                assert!(
                    is_in_address || completed + WAITING_LETTERS >= as_it_is,
                    "{beginning:?} shows {completed} letters of {as_it_is}"
                );
            }
        }
    }

    #[test]
    fn text_without_open_markup_stays_as_it_is() {
        for text in [
            "",
            "Plain text",
            "A line\nand another\n",
            "**bold** and `code`",
            "```rust\nlet a = 1;\n",
            "| a |\n|---|\n| 1 |\n",
            "5 * 3 = 15",
            "an_identifier and another_one",
        ] {
            assert_eq!(complete(text), text);
        }
    }

    #[test]
    fn open_markup_is_closed_and_undecided_markup_waits() {
        for (text, completed) in [
            ("Text\n-", "Text\n"),
            ("Text\n12.", "Text\n"),
            ("Text\n- [", "Text\n"),
            ("a **bo", "a **bo**"),
            ("a **bo*", "a **bo**"),
            ("a **bo ", "a **bo** "),
            ("a **", "a "),
            ("a `co", "a `co`"),
            ("a ``co`", "a ``co``"),
            ("a **`co", "a **`co`**"),
            ("[te", "te"),
            ("[text]", "text"),
            ("[text](http", "[text](http)"),
            ("![alt](http", ""),
            ("| a | b", "| a | b\n|---|---|"),
            ("| a | b |\n|:-", "| a | b |\n|:-|---|"),
            ("```rust\na\n``", "```rust\na\n"),
        ] {
            assert_eq!(complete(text), completed, "{text:?}");
        }
    }
}
