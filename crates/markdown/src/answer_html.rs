//! The HTML that agents write into their answers. Only the tags listed here are read; anything
//! else in angle brackets, such as `Vec<String>` or `<script>`, stays text. Nothing is executed
//! or loaded.

use std::{borrow::Cow, collections::BTreeMap, ops::Range};

use gpui::SharedString;
use pulldown_cmark::LinkType;

use crate::{
    html::html_parser::{ParsedHtmlBlock, parse_html_block},
    parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd},
    scripts::in_html,
};

/// Tags read inside a line of text.
const INLINE_TAGS: [&str; 13] = [
    "a", "b", "br", "del", "em", "i", "kbd", "s", "span", "strong", "sub", "sup", "u",
];

/// Tags that a block of HTML may have beside the inline ones. No `img`, which would be loaded.
const BLOCK_TAGS: [&str; 22] = [
    "blockquote",
    "caption",
    "code",
    "details",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ol",
    "p",
    "summary",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];

type Events = Vec<(Range<usize>, MarkdownEvent)>;

struct Tag<'a> {
    name: &'a str,
    closes: bool,
    attributes: &'a str,
}

fn tag(html: &str) -> Option<Tag<'_>> {
    let inner = html.trim().strip_prefix('<')?.strip_suffix('>')?;
    let (closes, inner) = match inner.strip_prefix('/') {
        Some(inner) => (true, inner),
        None => (false, inner),
    };
    let inner = inner.strip_suffix('/').unwrap_or(inner);
    let end = inner
        .find(|character: char| !character.is_ascii_alphanumeric())
        .unwrap_or(inner.len());
    let (name, attributes) = inner.split_at_checked(end)?;
    let is_whole = attributes.is_empty() || attributes.starts_with(char::is_whitespace);
    (!name.is_empty() && is_whole).then_some(Tag {
        name,
        closes,
        attributes,
    })
}

fn is_named(name: &str, names: &[&str]) -> bool {
    names.iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn href(attributes: &str) -> Option<&str> {
    let value = attributes.split_once("href=")?.1;
    let mut chars = value.chars();
    let quote = chars.next().filter(|quote| matches!(quote, '"' | '\''))?;
    chars.as_str().split(quote).next()
}

/// `source` without a tag that is still being written at its end.
pub(crate) fn without_partial_tag(source: &str) -> Cow<'_, str> {
    let Some(start) = source.rfind('<') else {
        return Cow::Borrowed(source);
    };
    let Some(rest) = source.get(start + 1..) else {
        return Cow::Borrowed(source);
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let end = rest
        .find(|character: char| !character.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    let Some((name, attributes)) = rest.split_at_checked(end) else {
        return Cow::Borrowed(source);
    };
    let may_become_tag = !rest.contains(['>', '\n'])
        && INLINE_TAGS.iter().chain(&BLOCK_TAGS).any(|known| {
            if attributes.is_empty() {
                known.starts_with(name)
            } else {
                *known == name && attributes.starts_with(char::is_whitespace)
            }
        });
    if may_become_tag {
        Cow::Borrowed(source.get(..start).unwrap_or(source))
    } else {
        Cow::Borrowed(source)
    }
}

/// Whether every tag of a block is one that is read.
fn is_readable_block(html: &str) -> bool {
    let mut found = false;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let Some(after_lt) = rest.get(start..) else {
            break;
        };
        rest = after_lt;
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, rest)| rest);
            found = true;
            continue;
        }
        let Some(after_open) = rest.strip_prefix('<') else {
            break;
        };
        let next = after_open.chars().next();
        if !next.is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!')) {
            rest = after_open;
            continue;
        }
        let Some(end) = rest.find('>') else {
            return false;
        };
        let is_known = rest
            .get(..=end)
            .and_then(tag)
            .is_some_and(|tag| is_named(tag.name, &INLINE_TAGS) || is_named(tag.name, &BLOCK_TAGS));
        if !is_known {
            return false;
        }
        found = true;
        rest = rest.get(end + 1..).unwrap_or("");
    }
    found
}

/// A `div` with only text in it is read as a paragraph, as the parser would otherwise put each
/// styled part of it on a line of its own.
fn as_paragraph(html: &str) -> Cow<'_, str> {
    let is_text_only = html.trim_start().starts_with("<div")
        && BLOCK_TAGS
            .iter()
            .filter(|name| !matches!(**name, "div" | "code"))
            .all(|name| !html.contains(&format!("<{name}")));
    if is_text_only {
        html.replace("<div", "<p").replace("</div>", "</p>").into()
    } else {
        html.into()
    }
}

/// Turns the known tags of `events` into what they stand for.
pub(crate) fn read_html(
    events: Events,
    html_blocks: &mut BTreeMap<usize, ParsedHtmlBlock>,
    source: &str,
    is_streaming: bool,
) -> Events {
    let mut events = read_blocks(events, html_blocks, source);
    read_inline(&mut events, source, is_streaming);
    events
}

fn read_blocks(
    events: Events,
    html_blocks: &mut BTreeMap<usize, ParsedHtmlBlock>,
    source: &str,
) -> Events {
    let mut read = Vec::with_capacity(events.len());
    let mut skipping = false;
    for (range, event) in events {
        match &event {
            MarkdownEvent::Start(MarkdownTag::HtmlBlock) => {
                if let Some(html) = source.get(range.clone())
                    && is_readable_block(html)
                    && let Some(block) =
                        parse_html_block(&in_html(&as_paragraph(html)), range.clone())
                {
                    html_blocks.insert(range.start, block);
                    skipping = true;
                    read.push((range, event));
                    continue;
                }
            }
            MarkdownEvent::End(MarkdownTagEnd::HtmlBlock) => skipping = false,
            _ => {}
        }
        if !skipping {
            read.push((range, event));
        }
    }
    read
}

/// What a pair of tags makes of the text between them.
fn element(open: &Tag<'_>) -> Option<(MarkdownTag, MarkdownTagEnd)> {
    let name = open.name.to_ascii_lowercase();
    Some(match name.as_str() {
        "b" | "strong" => (MarkdownTag::Strong, MarkdownTagEnd::Strong),
        "i" | "em" => (MarkdownTag::Emphasis, MarkdownTagEnd::Emphasis),
        "s" | "del" => (MarkdownTag::Strikethrough, MarkdownTagEnd::Strikethrough),
        "sub" => (MarkdownTag::Subscript, MarkdownTagEnd::Subscript),
        "sup" => (MarkdownTag::Superscript, MarkdownTagEnd::Superscript),
        "a" => (
            MarkdownTag::Link {
                link_type: LinkType::Inline,
                dest_url: SharedString::from(href(open.attributes)?.to_string()),
                title: SharedString::default(),
                id: SharedString::default(),
            },
            MarkdownTagEnd::Link,
        ),
        _ => return None,
    })
}

enum Change {
    Keep,
    Drop,
    Replace(Range<usize>, MarkdownEvent),
}

fn set_change(changes: &mut [Change], index: usize, change: Change) {
    if let Some(slot) = changes.get_mut(index) {
        *slot = change;
    }
}

fn read_inline(events: &mut Events, source: &str, is_streaming: bool) {
    let mut changes = events.iter().map(|_| Change::Keep).collect::<Vec<_>>();
    // The opening tags that wait for their end, each with the depth of the block it is in.
    let mut open: Vec<(usize, usize, Tag<'_>)> = Vec::new();
    let mut depth = 0usize;
    for (index, (range, event)) in events.iter().enumerate() {
        match event {
            MarkdownEvent::Start(_) => depth += 1,
            MarkdownEvent::End(_) => {
                depth = depth.saturating_sub(1);
                // In the block that is still being written the closing tag may yet come.
                let is_being_written = is_streaming && range.end >= source.trim_end().len();
                open.retain(|(index, opened_at, _)| {
                    if is_being_written && *opened_at > depth {
                        set_change(&mut changes, *index, Change::Drop);
                    }
                    *opened_at <= depth
                });
            }
            MarkdownEvent::InlineHtml => {
                let Some(html) = source.get(range.clone()) else {
                    continue;
                };
                if html.starts_with("<!--") {
                    set_change(&mut changes, index, Change::Drop);
                    continue;
                }
                let Some(found) = tag(html).filter(|tag| is_named(tag.name, &INLINE_TAGS)) else {
                    continue;
                };
                if found.name.eq_ignore_ascii_case("br") {
                    set_change(
                        &mut changes,
                        index,
                        Change::Replace(range.clone(), MarkdownEvent::HardBreak),
                    );
                } else if !found.closes {
                    open.push((index, depth, found));
                } else if let Some(position) = open.iter().rposition(|(_, opened_at, tag)| {
                    *opened_at == depth && tag.name.eq_ignore_ascii_case(found.name)
                }) {
                    let (opening, _, tag) = open.remove(position);
                    pair(events, &mut changes, opening, index, &tag);
                }
            }
            _ => {}
        }
    }
    let kept = std::mem::take(events);
    events.extend(
        kept.into_iter()
            .zip(changes)
            .filter_map(|(event, change)| match change {
                Change::Keep => Some(event),
                Change::Drop => None,
                Change::Replace(range, event) => Some((range, event)),
            }),
    );
}

fn pair(events: &Events, changes: &mut [Change], opening: usize, closing: usize, tag: &Tag<'_>) {
    let (Some(open_event), Some(close_event)) = (events.get(opening), events.get(closing)) else {
        return;
    };
    let range = open_event.0.start..close_event.0.end;
    let between_code = closing == opening + 2
        && events
            .get(opening + 1)
            .is_some_and(|(_, event)| matches!(event, MarkdownEvent::Text));
    if tag.name.eq_ignore_ascii_case("kbd") && between_code {
        if let Some((text_range, _)) = events.get(opening + 1) {
            let code_range = text_range.clone();
            set_change(changes, opening, Change::Drop);
            set_change(
                changes,
                opening + 1,
                Change::Replace(code_range, MarkdownEvent::Code),
            );
            set_change(changes, closing, Change::Drop);
            return;
        }
    }
    if let Some((start, end)) = element(tag) {
        set_change(
            changes,
            opening,
            Change::Replace(range.clone(), MarkdownEvent::Start(start)),
        );
        set_change(
            changes,
            closing,
            Change::Replace(range, MarkdownEvent::End(end)),
        );
    } else {
        set_change(changes, opening, Change::Drop);
        set_change(changes, closing, Change::Drop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_markdown_with_options;

    /// The text an answer shows, with `*` where a pair of tags styles it and `¶` for a block
    /// that is drawn as HTML.
    fn shown(source: &str, is_streaming: bool) -> String {
        let parsed = parse_markdown_with_options(source, false, false, false);
        let mut html_blocks = BTreeMap::default();
        let events = read_html(parsed.events, &mut html_blocks, source, is_streaming);
        events
            .into_iter()
            .map(|(range, event)| match event {
                MarkdownEvent::Text | MarkdownEvent::InlineHtml | MarkdownEvent::Html => {
                    source[range].to_string()
                }
                MarkdownEvent::Code => format!("`{}`", &source[range]),
                MarkdownEvent::HardBreak => "\n".to_string(),
                MarkdownEvent::Start(MarkdownTag::HtmlBlock) => {
                    if html_blocks.contains_key(&range.start) {
                        "¶".to_string()
                    } else {
                        String::new()
                    }
                }
                MarkdownEvent::Start(MarkdownTag::Paragraph) => String::new(),
                MarkdownEvent::Start(_) => "*".to_string(),
                MarkdownEvent::End(MarkdownTagEnd::Paragraph | MarkdownTagEnd::HtmlBlock) => {
                    String::new()
                }
                MarkdownEvent::End(_) => "*".to_string(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn only_known_tags_are_read_and_no_text_is_lost() {
        for (source, text) in [
            ("a<br>b <b>c</b> <kbd>K</kbd> <u>d</u>", "a\nb *c* `K` d"),
            ("x<sub>2</sub> <a href=\"u\">link</a>", "x*2* *link*"),
            ("a <!-- hidden --> b", "a  b"),
            ("Vec<String> of <your-token>", "Vec<String> of <your-token>"),
            ("Option<&str> and <b>open", "Option<&str> and <b>open"),
            ("<script>alert(1)</script>", "<script>alert(1)</script>"),
            ("<iframe src=x></iframe>", "<iframe src=x></iframe>"),
            ("<p align=\"center\"><b>c</b></p>", "¶"),
            ("<details>\n<summary>more</summary>", "¶"),
            ("<div><T></div>", "<div><T></div>"),
            (
                "<a href=\"https://пример.рф/путь?x=💡\">ссылка 💡</a>",
                "*ссылка 💡*",
            ),
            (
                "текст <b>жирный</b> и <kbd>клавиша</kbd> 💡",
                "текст *жирный* и `клавиша` 💡",
            ),
        ] {
            assert_eq!(shown(source, false), text, "{source:?}");
        }
        assert_eq!(shown("so <b>bol", true), "so bol");
    }

    #[test]
    fn an_out_of_range_event_is_left_alone_instead_of_panicking() {
        let source = "короткий 💡 текст";
        let events = vec![
            (100..101, MarkdownEvent::InlineHtml),
            (0..5, MarkdownEvent::Start(MarkdownTag::HtmlBlock)),
            (0..2, MarkdownEvent::Text),
        ];
        let mut html_blocks = BTreeMap::default();
        let read = read_html(events.clone(), &mut html_blocks, source, false);
        assert_eq!(read.len(), events.len());
    }

    #[test]
    fn a_half_written_tag_is_left_out() {
        for (source, kept) in [
            ("a <", "a "),
            ("a <b", "a "),
            ("a </kb", "a "),
            ("a <a href=\"x", "a "),
            ("if a < b", "if a < b"),
            ("Vec<Str", "Vec<Str"),
            ("текст 💡 <b", "текст 💡 "),
            ("текст 💡 <п", "текст 💡 <п"),
        ] {
            assert_eq!(without_partial_tag(source), kept, "{source:?}");
        }
    }
}
