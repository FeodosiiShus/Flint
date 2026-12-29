use pulldown_cmark::{Alignment, BlockQuoteKind, HeadingLevel};

use crate::Markdown;
use crate::parser::{
    CodeBlockKind, MarkdownEvent, MarkdownTag, ParsedMarkdownData,
    extract_code_block_content_range, parse_links_only, parse_markdown_with_options,
};

fn parse(source: &str) -> ParsedMarkdownData {
    parse_markdown_with_options(source, false, false, false)
}

fn tags(parsed: &ParsedMarkdownData) -> impl Iterator<Item = &MarkdownTag> {
    parsed.events.iter().filter_map(|(_, event)| match event {
        MarkdownEvent::Start(tag) => Some(tag),
        _ => None,
    })
}

#[test]
fn the_extensions_of_github_markdown_are_on() {
    let parsed = parse(
        "# Title\n\n> [!WARNING]\n> text\n\n- [x] done\n- [ ] todo\n\n\
         x ^2^ ~3~ ~~gone~~\n\n| a | b | c |\n|:--|:-:|--:|\n| 1 | 2 | 3 |",
    );
    assert!(tags(&parsed).any(|tag| matches!(
        tag,
        MarkdownTag::Heading {
            level: HeadingLevel::H1,
            ..
        }
    )));
    assert!(
        tags(&parsed).any(|tag| *tag == MarkdownTag::BlockQuote(Some(BlockQuoteKind::Warning)))
    );
    let tasks: Vec<_> = parsed
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            MarkdownEvent::TaskListMarker(checked) => Some(*checked),
            _ => None,
        })
        .collect();
    assert_eq!(tasks, [true, false]);
    for extension in [
        MarkdownTag::Superscript,
        MarkdownTag::Subscript,
        MarkdownTag::Strikethrough,
        MarkdownTag::Table(vec![Alignment::Left, Alignment::Center, Alignment::Right]),
    ] {
        assert!(tags(&parsed).any(|tag| *tag == extension), "{extension:?}");
    }
}

#[test]
fn a_code_block_knows_its_content_its_lines_and_whether_it_is_closed() {
    // (source, content, lines, closed)
    for (source, content, lines, closed) in [
        ("```rust\nfn main() {}\n```", "fn main() {}\n", 1, true),
        ("```\n```", "", 0, true),
        ("````md\n```\n````", "```\n", 1, true),
        ("```\na\nb\nc\n```", "a\nb\nc\n", 3, true),
        ("```rust\nfn main() {}", "fn main() {}", 1, false),
        ("    let value = 1;", "let value = 1;", 1, false),
    ] {
        let parsed = parse(source);
        let metadata = tags(&parsed)
            .find_map(|tag| match tag {
                MarkdownTag::CodeBlock { metadata, .. } => Some(metadata),
                _ => None,
            })
            .expect("a code block");
        assert_eq!(
            (
                &source[metadata.content_range.clone()],
                metadata.line_count,
                metadata.is_fenced_closed
            ),
            (content, lines, closed),
            "{source:?}"
        );
    }
    assert!(
        !parse("```rust\ncode\n``` extra")
            .events
            .iter()
            .any(|(_, event)| {
                matches!(
                    event,
                    MarkdownEvent::Start(MarkdownTag::CodeBlock { metadata, .. })
                        if metadata.is_fenced_closed
                )
            })
    );
}

#[test]
fn the_info_string_of_a_code_block_is_a_language_or_a_path() {
    let parsed = parse("```rust ignore\ncode\n```\n\n```rust src/main.rs#L1\ncode\n```");
    assert!(parsed.language_names.contains("rust ignore"));
    assert_eq!(parsed.language_names.len(), 1);
    assert!(parsed.language_paths.contains("src/main.rs"));
    assert!(!parsed.has_untagged_code_block);
    assert!(tags(&parsed).any(|tag| matches!(
        tag,
        MarkdownTag::CodeBlock { kind: CodeBlockKind::FencedSrc(path), .. }
            if path.path.as_ref() == "src/main.rs"
    )));
    assert!(parse("```\ncode\n```").has_untagged_code_block);
}

#[test]
fn the_content_of_a_fenced_block_ends_at_its_closing_fence() {
    for (input, range) in [
        ("```rust\ncode", 8..12),
        ("```rust\ncode\n````", 8..13),
        ("```rust\ncode\n   ```", 8..13),
        ("```rust\ncode\n    ```", 8..20),
        ("```\ncode\n```\n\n", 4..9),
        ("", 0..0),
    ] {
        assert_eq!(extract_code_block_content_range(input), range, "{input:?}");
    }
}

#[test]
fn every_br_tag_is_a_line_break_only_when_html_is_parsed() {
    for source in ["a<br>b", "a<br/>b", "a<br class=\"x\">b"] {
        for parse_html in [true, false] {
            let parsed = parse_markdown_with_options(source, parse_html, false, false);
            let has_break = parsed
                .events
                .iter()
                .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak));
            assert_eq!(has_break, parse_html, "{source:?}");
        }
    }
}

#[test]
fn a_heading_slug_points_at_its_text_and_is_unique() {
    let parsed = parse_markdown_with_options(
        "# *Rust* `2024`\n\n## Foo\n\n## Foo\n\n## Foo 1",
        false,
        true,
        false,
    );
    assert_eq!(parsed.heading_slugs.get("rust-2024"), Some(&3));
    let slugs = ["foo", "foo-1", "foo-1-1"].map(|slug| parsed.heading_slugs.get(slug));
    assert!(slugs.iter().all(Option::is_some), "{slugs:?}");
    assert!(slugs.is_sorted(), "{slugs:?}");
    assert!(parse("# Hello").heading_slugs.is_empty());
}

#[test]
fn parsing_only_links_keeps_the_text_around_them() {
    assert!(parse_links_only("").is_empty());
    assert_eq!(
        parse_links_only("plain text"),
        [(0..10, MarkdownEvent::Text)]
    );
    let events = parse_links_only("see https://example.com end");
    let ranges: Vec<_> = events.iter().map(|(range, _)| range.clone()).collect();
    assert_eq!(ranges, [0..4, 4..23, 4..23, 4..23, 23..27]);
    assert!(matches!(
        &events[1].1,
        MarkdownEvent::Start(MarkdownTag::Link { dest_url, .. })
            if dest_url.as_ref() == "https://example.com"
    ));
}

#[test]
fn every_ascii_punctuation_character_is_escaped() {
    for code in 0u8..=127 {
        let character = char::from(code);
        if !character.is_ascii_punctuation() {
            continue;
        }
        assert_eq!(
            Markdown::escape(&format!("a{character}b")),
            format!("a\\{character}b"),
            "{character:?}"
        );
    }
}

#[test]
fn line_breaks_are_doubled_and_only_leading_whitespace_is_kept_from_collapsing() {
    for (text, expected) in [
        (" \tx", "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}x"),
        ("\t x", "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}x"),
        ("x  ", "x  "),
        ("a\tb", "a\tb"),
        ("é x", "é x"),
        ("! a", "\\! a"),
        ("\n", "\n\n"),
        ("a\n\nb", "a\n\n\n\nb"),
        ("a\r\nb", "a\r\n\nb"),
        ("x\n   \ny", "x\n\n\u{a0}\u{a0}\u{a0}\n\ny"),
        ("\n\tx", "\n\n\u{a0}\u{a0}\u{a0}\u{a0}x"),
        ("«»¿ 😀", "«»¿ 😀"),
    ] {
        assert_eq!(Markdown::escape(text), expected, "{text:?}");
    }
}
