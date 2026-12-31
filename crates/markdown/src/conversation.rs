//! What people and agents write in a conversation, where it isn't quite Markdown: a fence that
//! opens after text on its line, and addresses and paths without any markup.

use std::{borrow::Cow, collections::BTreeMap, ops::Range, sync::Arc};

use gpui::{App, Context, SharedString};
use language::LanguageRegistry;
use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::LinkType;

use crate::{
    LinkUnderline, Markdown, MarkdownElement, MarkdownElementBuilder, MarkdownOptions,
    answer_html::{read_html, without_partial_tag},
    html::html_parser::ParsedHtmlBlock,
    parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd},
    scripts::draw_scripts,
};

const FENCE: &str = "```";

impl Markdown {
    /// Markdown of what an agent wrote in a conversation, with the HTML it uses.
    pub fn new_answer(
        source: SharedString,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_conversation(source, language_registry, true, cx)
    }

    /// Markdown of what a person sent. HTML in it stays as typed.
    pub fn new_sent(
        source: SharedString,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_conversation(source, language_registry, false, cx)
    }

    fn new_conversation(
        source: SharedString,
        language_registry: Option<Arc<LanguageRegistry>>,
        answer_html: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let options = MarkdownOptions {
            parse_heading_slugs: true,
            conversation: true,
            parse_math: answer_html,
            answer_html,
            disable_smart_punctuation: !answer_html,
            ..Default::default()
        };
        Self::new_with_options(source, language_registry, None, options, cx)
    }
}

impl Markdown {
    /// The selection as Markdown, without what [`source_to_parse`] added to the source.
    pub(crate) fn markdown_for_selection(&self, selection: Range<usize>) -> String {
        let parsed = &self.parsed_markdown;
        if self.options.conversation && parsed.source() != self.source() {
            let written = as_written(self.source(), parsed.source(), selection.clone());
            if let Some(written) = written {
                return written.to_string();
            }
        }
        parsed.rebalanced_markdown_for_selection(selection)
    }
}

/// The part of `written` that `range` of `parsed` came from. `parsed` has nothing but line breaks
/// and backslashes more.
fn as_written<'a>(written: &'a str, parsed: &str, range: Range<usize>) -> Option<&'a str> {
    let position = |parsed_position: usize| {
        let written = written.as_bytes();
        parsed
            .bytes()
            .take(parsed_position)
            .fold(0, |position, byte| {
                position + usize::from(written.get(position) == Some(&byte))
            })
    };
    written.get(position(range.start)..position(range.end))
}

impl MarkdownElement {
    /// Draws `text` as a link if it is the bare path of a file that exists.
    pub(crate) fn push_named_file(
        &self,
        builder: &mut MarkdownElementBuilder,
        text: &str,
        range: Range<usize>,
        cx: &App,
    ) -> bool {
        if !self.markdown.read(cx).options.conversation
            || !builder.code_block_stack.is_empty()
            || builder.link_depth > 0
            || self.style.prevent_mouse_interaction
        {
            return false;
        }
        let Some(url) = path_in(text).and_then(|path| self.code_span_link.as_ref()?(path, cx))
        else {
            return false;
        };
        builder.push_link(url.clone(), range.clone());
        let mut link_style = self
            .style
            .link_callback
            .as_ref()
            .and_then(|callback| callback(url.as_ref(), cx))
            .unwrap_or_else(|| self.style.link.clone());
        if self.style.link_underline == LinkUnderline::OnHover
            && builder.hovered_link_range.as_ref() != Some(&range)
        {
            link_style.underline = None;
        }
        builder.push_text_style(link_style);
        builder.push_text(text, range);
        builder.pop_text_style();
        true
    }
}

/// The source that is parsed, see [`source_to_parse`]. It is made before the completion of text
/// that is still being written, which takes a fence after text for inline code that goes on.
pub(crate) fn source_as_parsed(
    source: SharedString,
    is_streaming: bool,
    options: MarkdownOptions,
) -> SharedString {
    if !options.conversation {
        return source;
    }
    let source = match source_to_parse(&source, is_streaming) {
        Cow::Owned(parsed) => parsed.into(),
        Cow::Borrowed(_) => source,
    };
    if !(options.answer_html && is_streaming) {
        return source;
    }
    match without_partial_tag(&source) {
        kept if kept.len() < source.len() => kept.into_owned().into(),
        _ => source,
    }
}

/// The parsed events of text in a conversation: with the HTML of an answer read and the bare
/// links split off.
pub(crate) fn read_events(
    events: Vec<(Range<usize>, MarkdownEvent)>,
    mut html_blocks: BTreeMap<usize, ParsedHtmlBlock>,
    source: &str,
    is_streaming: bool,
    options: MarkdownOptions,
) -> (
    Vec<(Range<usize>, MarkdownEvent)>,
    BTreeMap<usize, ParsedHtmlBlock>,
) {
    if !options.conversation {
        return (events, html_blocks);
    }
    let events = if options.answer_html {
        draw_scripts(
            read_html(events, &mut html_blocks, source, is_streaming),
            source,
        )
    } else {
        events
    };
    (split_bare_links(events, source, is_streaming), html_blocks)
}

/// `source` as it is to be parsed. A fence after text moves to a line of its own, and, once all
/// of the text is there, a fence without code stays as typed instead of becoming an empty box.
fn source_to_parse(source: &str, is_streaming: bool) -> Cow<'_, str> {
    if !source.contains(FENCE) {
        return Cow::Borrowed(source);
    }
    let lines = source.split_inclusive('\n').collect::<Vec<_>>();
    let mut parsed = String::with_capacity(source.len());
    let mut open_fence = 0;
    for (index, line) in lines.iter().enumerate() {
        let text = line.trim();
        let fence_length = text.len() - text.trim_start_matches('`').len();
        if open_fence > 0 {
            if fence_length >= open_fence && fence_length == text.len() {
                open_fence = 0;
            }
            parsed.push_str(line);
        } else if fence_length >= FENCE.len()
            && !text.get(fence_length..).unwrap_or("").contains('`')
        {
            let rest = lines.get(index + 1..).unwrap_or_default();
            if !is_streaming && is_empty_fence(rest, fence_length) {
                parsed.push_str(&line.replace('`', "\\`"));
            } else {
                open_fence = fence_length;
                parsed.push_str(line);
            }
        } else if let Some(start) =
            fence_after_text(line, lines.get(index + 1..).unwrap_or_default())
        {
            let Some((before, after)) = line.get(..start).zip(line.get(start..)) else {
                parsed.push_str(line);
                continue;
            };
            parsed.push_str(before);
            parsed.push('\n');
            parsed.push_str(after);
            open_fence = FENCE.len();
        } else {
            parsed.push_str(line);
        }
    }
    if parsed == source {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(parsed)
    }
}

fn is_bare_fence(line: &str, length: usize) -> bool {
    let line = line.trim();
    line.len() >= length && line.chars().all(|character| character == '`')
}

fn is_empty_fence(following: &[&str], length: usize) -> bool {
    following
        .iter()
        .find(|line| !line.trim().is_empty())
        .is_none_or(|line| is_bare_fence(line, length))
}

/// Where a fence starts that ends a line of text and is closed further down.
fn fence_after_text(line: &str, following: &[&str]) -> Option<usize> {
    let text = line.trim_end();
    let start = text.rfind(FENCE)?;
    let language = text.get(start + FENCE.len()..)?;
    let before = text.get(..start)?.trim_end_matches('`');
    let is_language = language
        .chars()
        .all(|character| character.is_alphanumeric() || "+-#_".contains(character));
    // An even number of runs on the line is inline code between three backticks.
    if !is_language || before.trim().is_empty() || text.split(FENCE).count() % 2 != 0 {
        return None;
    }
    let mut fences = following
        .iter()
        .filter(|line| line.trim_start().starts_with(FENCE));
    let closes = fences
        .next()
        .is_some_and(|line| is_bare_fence(line, FENCE.len()));
    // The fences after the closing one have to pair up among themselves.
    (closes && fences.count() % 2 == 0).then_some(before.len())
}

/// The path or mentioned file that all of `text` is, without the `@` of a mention. Whether
/// there is such a file is for whoever draws the text to find out.
pub(crate) fn path_in(text: &str) -> Option<&str> {
    let path = text.strip_prefix('@').unwrap_or(text);
    if path.contains("://") || path.contains(char::is_whitespace) || path.starts_with("www.") {
        return None;
    }
    let name = path.split(':').next().unwrap_or(path);
    let has_extension = name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && (1..=8).contains(&extension.len())
            && extension
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
            && extension
                .chars()
                .any(|character| character.is_ascii_alphabetic())
    });
    (has_extension || name.contains('/') && name.len() > 1).then_some(path)
}

/// `word` without the punctuation and brackets around it, as a range of it.
fn trimmed(word: &str) -> Range<usize> {
    let start = word.len()
        - word
            .trim_start_matches(['(', '[', '{', '"', '\'', '<'])
            .len();
    let mut end = word.len();
    while let Some(last) = word
        .get(start..end)
        .and_then(|inner| inner.chars().next_back())
    {
        let Some(inner) = word.get(start..end) else {
            break;
        };
        let unopened = |open, close| inner.matches(close).count() > inner.matches(open).count();
        let is_outside = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '>' => true,
            ')' => unopened('(', ')'),
            ']' => unopened('[', ']'),
            '}' => unopened('{', '}'),
            _ => false,
        };
        if !is_outside {
            break;
        }
        end -= last.len_utf8();
    }
    start..end
}

/// Where `word` leads as a web or mail address that the parser doesn't find by itself.
fn address(word: &str) -> Option<String> {
    if word.starts_with("www.") && word.get(4..).is_some_and(|rest| rest.contains('.')) {
        return Some(format!("http://{word}"));
    }
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Email]);
    let found = finder.links(word).next()?;
    (found.start() == 0 && found.end() == word.len()).then(|| format!("mailto:{word}"))
}

/// Gives every bare path an event of its own, so that whoever draws it can make it a link, and
/// makes links of `www.` and mail addresses.
fn split_bare_links(
    events: Vec<(Range<usize>, MarkdownEvent)>,
    source: &str,
    is_streaming: bool,
) -> Vec<(Range<usize>, MarkdownEvent)> {
    let mut split = Vec::with_capacity(events.len());
    let mut text: Option<Range<usize>> = None;
    let mut verbatim = 0usize;
    for (range, event) in events {
        if matches!(event, MarkdownEvent::Text) && verbatim == 0 {
            match text.as_mut() {
                Some(text) if text.end == range.start => text.end = range.end,
                _ => {
                    if let Some(text) = text.replace(range) {
                        split_text(text, source, is_streaming, &mut split);
                    }
                }
            }
            continue;
        }
        if let Some(text) = text.take() {
            split_text(text, source, is_streaming, &mut split);
        }
        match &event {
            MarkdownEvent::Start(MarkdownTag::Link { .. } | MarkdownTag::CodeBlock { .. }) => {
                verbatim += 1;
            }
            MarkdownEvent::End(MarkdownTagEnd::Link | MarkdownTagEnd::CodeBlock) => {
                verbatim = verbatim.saturating_sub(1);
            }
            _ => {}
        }
        split.push((range, event));
    }
    if let Some(text) = text {
        split_text(text, source, is_streaming, &mut split);
    }
    split
}

fn split_text(
    text: Range<usize>,
    source: &str,
    is_streaming: bool,
    events: &mut Vec<(Range<usize>, MarkdownEvent)>,
) {
    let Some(text_source) = source.get(text.clone()) else {
        return;
    };
    let mut emitted = text.start;
    let mut offset = text.start;
    for word in text_source.split_inclusive(char::is_whitespace) {
        let word_start = offset;
        offset += word.len();
        let word = word.trim_end();
        let inner = trimmed(word);
        let Some(found) = word.get(inner.clone()) else {
            continue;
        };
        let range = word_start + inner.start..word_start + inner.end;
        // The last word of text that is still being written may yet become something else.
        if found.is_empty() || is_streaming && word_start + word.len() == source.len() {
            continue;
        }
        let address = address(found);
        if address.is_none() && path_in(found).is_none() {
            continue;
        }
        if range.start > emitted {
            events.push((emitted..range.start, MarkdownEvent::Text));
        }
        emitted = range.end;
        let Some(address) = address else {
            events.push((range, MarkdownEvent::Text));
            continue;
        };
        let link = MarkdownTag::Link {
            link_type: LinkType::Autolink,
            dest_url: SharedString::from(address),
            title: SharedString::default(),
            id: SharedString::default(),
        };
        events.push((range.clone(), MarkdownEvent::Start(link)));
        events.push((range.clone(), MarkdownEvent::Text));
        events.push((range, MarkdownEvent::End(MarkdownTagEnd::Link)));
    }
    if text.end > emitted {
        events.push((emitted..text.end, MarkdownEvent::Text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_moves_to_a_line_of_its_own_only_where_it_opens_a_block() {
        for (source, parsed) in [
            ("see ```\ncode\n```", "see \n```\ncode\n```"),
            ("see```rust\ncode\n```\n", "see\n```rust\ncode\n```\n"),
            ("use ```a``` here", "use ```a``` here"),
            (
                "type ```\nand then:\n```rust\ncode\n```",
                "type ```\nand then:\n```rust\ncode\n```",
            ),
            ("```\n```", "\\`\\`\\`\n\\`\\`\\`"),
            ("```rust", "\\`\\`\\`rust"),
            ("```\ntext ```\nmore\n```", "```\ntext ```\nmore\n```"),
            ("текст 💡 ```\nкод\n```", "текст 💡 \n```\nкод\n```"),
            (
                "текст ```rust\nкод 💡\n```\n",
                "текст \n```rust\nкод 💡\n```\n",
            ),
        ] {
            assert_eq!(source_to_parse(source, false), parsed, "{source:?}");
        }
        assert_eq!(source_to_parse("```rust", true), "```rust");
    }

    #[test]
    fn a_selection_is_copied_as_it_was_written() {
        for written in ["see ```\ncode\n```", "```\n```"] {
            let parsed = source_to_parse(written, false);
            assert_ne!(parsed, written);
            assert_eq!(as_written(written, &parsed, 0..parsed.len()), Some(written));
        }
    }

    #[test]
    fn bare_paths_and_addresses_end_where_people_expect() {
        let source = "(see src/main.rs:12), www.example.com/a_(b). me@example.com! \
                      a_b_c 2*3 *.rs @notes.md e.g. and/or done.";
        let mut events = Vec::new();
        split_text(0..source.len(), source, false, &mut events);
        let found = events
            .iter()
            .filter(|(_, event)| matches!(event, MarkdownEvent::Text))
            .map(|(range, _)| &source[range.clone()])
            .filter(|text| path_in(text).is_some() || address(text).is_some())
            .collect::<Vec<_>>();
        assert_eq!(
            found,
            [
                "src/main.rs:12",
                "www.example.com/a_(b)",
                "me@example.com",
                "*.rs",
                "@notes.md",
                // Only candidates: what is no file stays text.
                "e.g",
                "and/or",
            ]
        );
    }

    #[test]
    fn bare_paths_are_found_around_cyrillic_and_emoji() {
        let source = "(файл src/main.rs), 💡 www.example.com/a_(b). почта@example.com!";
        let mut events = Vec::new();
        split_text(0..source.len(), source, false, &mut events);
        let found = events
            .iter()
            .filter(|(_, event)| matches!(event, MarkdownEvent::Text))
            .map(|(range, _)| source.get(range.clone()).unwrap_or(""))
            .filter(|text| path_in(text).is_some() || address(text).is_some())
            .collect::<Vec<_>>();
        assert_eq!(
            found,
            ["src/main.rs", "www.example.com/a_(b)", "почта@example.com"]
        );
    }

    #[test]
    fn a_range_outside_the_text_splits_nothing_instead_of_panicking() {
        let source = "текст 💡 src/main.rs";
        for range in [100..101, 1..2, source.len()..source.len() + 1] {
            let mut events = Vec::new();
            split_text(range, source, false, &mut events);
            assert!(events.is_empty());
        }
    }
}
