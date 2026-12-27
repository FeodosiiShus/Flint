#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3065 lines")
)]
use std::ops::Range;

use gpui::{FontWeight, SharedString, TextAlign};
use pulldown_cmark::{Alignment, BlockQuoteKind, HeadingLevel, LinkType, MetadataBlockKind};

use super::*;
use crate::html::html_parser::{
    HtmlParagraphChunk, ParsedHtmlElement, ParsedHtmlListItemType, parse_html_block,
};
use crate::parser::{
    CodeBlockKind, CodeBlockMetadata, MarkdownEvent, MarkdownTag, MarkdownTagEnd,
    ParsedMarkdownData, extract_code_block_content_range, parse_links_only,
    parse_markdown_with_options,
};
use crate::path_range::{LineCol, PathWithRange};
use crate::selection::rebalanced_markdown_for_selection;

fn parse(source: &str) -> ParsedMarkdownData {
    parse_markdown_with_options(source, false, false, false)
}

fn parse_html(source: &str) -> ParsedMarkdownData {
    parse_markdown_with_options(source, true, false, false)
}

fn parse_metadata(source: &str) -> ParsedMarkdownData {
    parse_markdown_with_options(source, false, false, true)
}

fn parse_slugs(source: &str) -> ParsedMarkdownData {
    parse_markdown_with_options(source, false, true, false)
}

fn starts(parsed: &ParsedMarkdownData) -> Vec<MarkdownTag> {
    parsed
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            MarkdownEvent::Start(tag) => Some(tag.clone()),
            _ => None,
        })
        .collect()
}

fn ends(parsed: &ParsedMarkdownData) -> Vec<MarkdownTagEnd> {
    parsed
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            MarkdownEvent::End(tag) => Some(*tag),
            _ => None,
        })
        .collect()
}

fn rendered_text(source: &str, parsed: &ParsedMarkdownData) -> String {
    let mut output = String::new();
    for (range, event) in &parsed.events {
        match event {
            MarkdownEvent::Text | MarkdownEvent::Code => output.push_str(&source[range.clone()]),
            MarkdownEvent::SubstitutedText(text) | MarkdownEvent::SubstitutedCode(text) => {
                output.push_str(text)
            }
            _ => {}
        }
    }
    output
}

fn code_block(parsed: &ParsedMarkdownData) -> (CodeBlockKind, CodeBlockMetadata) {
    starts(parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::CodeBlock { kind, metadata } => Some((kind, metadata)),
            _ => None,
        })
        .expect("expected a code block")
}

fn rebalance(source: &str, selection: Range<usize>) -> String {
    let parsed = parse(source);
    rebalanced_markdown_for_selection(source, &parsed.events, &parsed.root_block_starts, selection)
}

fn rebalance_selected(source: &str, selected: &str) -> String {
    let start = source
        .find(selected)
        .unwrap_or_else(|| panic!("{selected:?} not found in {source:?}"));
    rebalance(source, start..start + selected.len())
}

fn html_block(source: &str) -> Vec<ParsedHtmlElement> {
    parse_html_block(source, 0..source.len())
        .expect("html block should parse")
        .children
}

macro_rules! escape_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(&*Markdown::escape($input), $expected);
        }
    };
}

macro_rules! escape_punct_case {
    ($name:ident, $ch:literal) => {
        #[test]
        fn $name() {
            let input = format!("a{}b", $ch);
            let expected = format!("a\\{}b", $ch);
            assert_eq!(&*Markdown::escape(&input), expected.as_str());
        }
    };
}

escape_case!(escape_empty, "", "");
escape_case!(escape_plain_words, "hello world", "hello world");
escape_case!(escape_letters_and_digits, "abc123XYZ", "abc123XYZ");
escape_case!(
    escape_space_between_words,
    "hello world again",
    "hello world again"
);
escape_case!(escape_leading_single_space, " x", "\u{a0}x");
escape_case!(escape_leading_two_spaces, "  x", "\u{a0}\u{a0}x");
escape_case!(
    escape_leading_tab_as_four_spaces,
    "\tx",
    "\u{a0}\u{a0}\u{a0}\u{a0}x"
);
escape_case!(
    escape_leading_space_then_tab,
    " \tx",
    "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}x"
);
escape_case!(
    escape_leading_tab_then_space,
    "\t x",
    "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}x"
);
escape_case!(escape_trailing_spaces_are_plain, "x  ", "x  ");
escape_case!(escape_only_spaces, "   ", "\u{a0}\u{a0}\u{a0}");
escape_case!(escape_only_tab, "\t", "\u{a0}\u{a0}\u{a0}\u{a0}");
escape_case!(escape_newline_doubles, "\n", "\n\n");
escape_case!(escape_windows_newline_preserved, "a\r\nb", "a\r\n\nb");
escape_case!(escape_text_newline_text, "a\nb", "a\n\nb");
escape_case!(
    escape_leading_spaces_after_newline,
    "a\n  b",
    "a\n\n\u{a0}\u{a0}b"
);
escape_case!(
    escape_leading_tab_after_newline,
    "a\n\tb",
    "a\n\n\u{a0}\u{a0}\u{a0}\u{a0}b"
);
escape_case!(escape_blank_line_between_text, "a\n\nb", "a\n\n\n\nb");
escape_case!(escape_space_after_letter_is_plain, "a b", "a b");
escape_case!(escape_tab_after_letter_is_plain, "a\tb", "a\tb");
escape_case!(escape_space_after_punctuation_is_plain, "! a", "\\! a");
escape_case!(escape_unicode_preserved, "café — 日本語", "café — 日本語");
escape_case!(escape_emoji_preserved, "😀😃😄", "😀😃😄");
escape_case!(escape_non_ascii_punctuation_preserved, "«»¿¡", "«»¿¡");
escape_case!(escape_leading_unicode_clears_whitespace, "é x", "é x");
escape_case!(escape_markdown_bold, "**bold**", "\\*\\*bold\\*\\*");
escape_case!(escape_markdown_italic, "*italic*", "\\*italic\\*");
escape_case!(escape_markdown_heading, "# Heading", "\\# Heading");
escape_case!(escape_markdown_list, "- item", "\\- item");
escape_case!(escape_markdown_quote, "> quote", "\\> quote");
escape_case!(escape_markdown_link, "[text](url)", "\\[text\\]\\(url\\)");
escape_case!(escape_code_fence, "```rust", "\\`\\`\\`rust");
escape_case!(escape_inline_code, "`code`", "\\`code\\`");
escape_case!(escape_html_tag, "<div>", "\\<div\\>");
escape_case!(escape_table_pipes, "a | b", "a \\| b");
escape_case!(escape_underscores, "snake_case", "snake\\_case");
escape_case!(escape_tilde, "~~strike~~", "\\~\\~strike\\~\\~");
escape_case!(escape_caret, "x^2", "x\\^2");
escape_case!(escape_dollar, "$1", "\\$1");
escape_case!(escape_percent, "100%", "100\\%");
escape_case!(escape_at_sign, "@user", "\\@user");
escape_case!(escape_hash_fragment, "#frag", "\\#frag");
escape_case!(escape_backslash, "a\\b", "a\\\\b");
escape_case!(escape_quotes, "\"quoted\"", "\\\"quoted\\\"");
escape_case!(escape_braces, "{a}", "\\{a\\}");
escape_case!(escape_brackets, "[a]", "\\[a\\]");
escape_case!(escape_comma_and_dot, "a,b.c", "a\\,b\\.c");
escape_case!(escape_colon_and_semicolon, "a:b;c", "a\\:b\\;c");
escape_case!(escape_leading_hash_heading, "#tag", "\\#tag");
escape_case!(escape_leading_dash_clears_leading, "-  x", "\\-  x");
escape_case!(escape_mixed_code_like, "a = b + c", "a \\= b \\+ c");
escape_case!(escape_space_after_bold, "**x** y", "\\*\\*x\\*\\* y");
escape_case!(
    escape_multiline_markdown,
    "# Title\n\n- item",
    "\\# Title\n\n\n\n\\- item"
);
escape_case!(
    escape_line_with_only_spaces,
    "x\n   \ny",
    "x\n\n\u{a0}\u{a0}\u{a0}\n\ny"
);
escape_case!(
    escape_tab_after_newline_at_start,
    "\n\tx",
    "\n\n\u{a0}\u{a0}\u{a0}\u{a0}x"
);
escape_case!(escape_crlf_in_middle, "x\r\ny", "x\r\n\ny");
escape_case!(
    escape_no_escape_returns_same_content,
    "plain text 123",
    "plain text 123"
);

escape_punct_case!(escape_punct_exclamation, "!");
escape_punct_case!(escape_punct_quote, "\"");
escape_punct_case!(escape_punct_hash, "#");
escape_punct_case!(escape_punct_dollar, "$");
escape_punct_case!(escape_punct_percent, "%");
escape_punct_case!(escape_punct_ampersand, "&");
escape_punct_case!(escape_punct_single_quote, "'");
escape_punct_case!(escape_punct_paren_open, "(");
escape_punct_case!(escape_punct_paren_close, ")");
escape_punct_case!(escape_punct_star, "*");
escape_punct_case!(escape_punct_plus, "+");
escape_punct_case!(escape_punct_comma, ",");
escape_punct_case!(escape_punct_minus, "-");
escape_punct_case!(escape_punct_dot, ".");
escape_punct_case!(escape_punct_slash, "/");
escape_punct_case!(escape_punct_colon, ":");
escape_punct_case!(escape_punct_semicolon, ";");
escape_punct_case!(escape_punct_less, "<");
escape_punct_case!(escape_punct_equals, "=");
escape_punct_case!(escape_punct_greater, ">");
escape_punct_case!(escape_punct_question, "?");
escape_punct_case!(escape_punct_at, "@");
escape_punct_case!(escape_punct_bracket_open, "[");
escape_punct_case!(escape_punct_backslash, "\\");
escape_punct_case!(escape_punct_bracket_close, "]");
escape_punct_case!(escape_punct_caret, "^");
escape_punct_case!(escape_punct_underscore, "_");
escape_punct_case!(escape_punct_backtick, "`");
escape_punct_case!(escape_punct_brace_open, "{");
escape_punct_case!(escape_punct_pipe, "|");
escape_punct_case!(escape_punct_brace_close, "}");
escape_punct_case!(escape_punct_tilde, "~");

#[test]
fn escape_action_pass_through_len_ascii() {
    assert_eq!(EscapeAction::PassThrough.output_len('a'), 1);
}

#[test]
fn escape_action_pass_through_len_multibyte() {
    assert_eq!(EscapeAction::PassThrough.output_len('é'), 2);
    assert_eq!(EscapeAction::PassThrough.output_len('😀'), 4);
}

#[test]
fn escape_action_nbsp_len_counts_nbsp_bytes() {
    assert_eq!(EscapeAction::Nbsp(3).output_len('x'), 6);
}

#[test]
fn escape_action_double_newline_len() {
    assert_eq!(EscapeAction::DoubleNewline.output_len('x'), 2);
}

#[test]
fn escape_action_prefix_backslash_len() {
    assert_eq!(EscapeAction::PrefixBackslash.output_len('!'), 2);
    assert_eq!(EscapeAction::PrefixBackslash.output_len('é'), 3);
}

#[test]
fn escape_action_write_pass_through() {
    let mut output = String::new();
    EscapeAction::PassThrough.write_to('é', &mut output);
    assert_eq!(output, "é");
}

#[test]
fn escape_action_write_nbsp_repeats() {
    let mut output = String::new();
    EscapeAction::Nbsp(2).write_to('x', &mut output);
    assert_eq!(output, "\u{a0}\u{a0}");
}

#[test]
fn escape_action_write_double_newline() {
    let mut output = String::new();
    EscapeAction::DoubleNewline.write_to('x', &mut output);
    assert_eq!(output, "\n\n");
}

#[test]
fn escape_action_write_prefix_backslash() {
    let mut output = String::new();
    EscapeAction::PrefixBackslash.write_to('|', &mut output);
    assert_eq!(output, "\\|");
}

#[test]
fn escaper_leading_space_stays_in_leading_whitespace() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next(' '), EscapeAction::Nbsp(1)));
    assert!(escaper.next('a').output_len('a') == 1);
    assert!(matches!(escaper.next(' '), EscapeAction::PassThrough));
}

#[test]
fn escaper_tab_in_leading_whitespace_is_four_nbsp() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next('\t'), EscapeAction::Nbsp(4)));
    assert!(matches!(escaper.next(' '), EscapeAction::Nbsp(1)));
}

#[test]
fn escaper_tab_after_text_is_pass_through() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next('a'), EscapeAction::PassThrough));
    assert!(matches!(escaper.next('\t'), EscapeAction::PassThrough));
}

#[test]
fn escaper_newline_resets_leading_whitespace() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next('a'), EscapeAction::PassThrough));
    assert!(matches!(escaper.next('\n'), EscapeAction::DoubleNewline));
    assert!(matches!(escaper.next(' '), EscapeAction::Nbsp(1)));
}

#[test]
fn escaper_punctuation_prefixes_backslash_and_clears_leading() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next('!'), EscapeAction::PrefixBackslash));
    assert!(matches!(escaper.next(' '), EscapeAction::PassThrough));
}

#[test]
fn escaper_non_ascii_is_pass_through() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next('é'), EscapeAction::PassThrough));
    assert!(matches!(escaper.next(' '), EscapeAction::PassThrough));
}

#[test]
fn escape_line_ending_only_newline_after_spaces() {
    let mut escaper = MarkdownEscaper::new();
    assert!(matches!(escaper.next(' '), EscapeAction::Nbsp(1)));
    assert!(matches!(escaper.next('\n'), EscapeAction::DoubleNewline));
    assert!(matches!(escaper.next('x'), EscapeAction::PassThrough));
}

macro_rules! linecol_valid_case {
    ($name:ident, $input:literal, $line:literal, $col:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                LineCol::new($input),
                Some(LineCol {
                    line: $line,
                    col: $col,
                })
            );
        }
    };
}

macro_rules! linecol_invalid_case {
    ($name:ident, $input:expr) => {
        #[test]
        fn $name() {
            assert_eq!(LineCol::new($input), None);
        }
    };
}

linecol_valid_case!(linecol_zero_line, "0", 0, None);
linecol_valid_case!(linecol_one_line, "1", 1, None);
linecol_valid_case!(linecol_large_line, "4294967295", 4294967295, None);
linecol_valid_case!(linecol_leading_zero_line, "007", 7, None);
linecol_valid_case!(linecol_line_and_zero_col, "1:0", 1, Some(0));
linecol_valid_case!(linecol_line_and_col, "10:20", 10, Some(20));
linecol_valid_case!(linecol_large_col, "3:4294967295", 3, Some(4294967295));
linecol_valid_case!(linecol_zero_line_and_col, "0:0", 0, Some(0));
linecol_valid_case!(linecol_leading_zero_col, "1:007", 1, Some(7));
linecol_invalid_case!(linecol_empty_is_invalid, "");
linecol_invalid_case!(linecol_text_is_invalid, "abc");
linecol_invalid_case!(linecol_missing_col_is_invalid, "1:");
linecol_invalid_case!(linecol_missing_line_is_invalid, ":2");
linecol_invalid_case!(linecol_two_colons_is_invalid, "1:2:3");
linecol_invalid_case!(linecol_negative_is_invalid, "-1");
linecol_invalid_case!(linecol_space_prefix_invalid, " 1");
linecol_invalid_case!(linecol_space_suffix_invalid, "1 ");
linecol_invalid_case!(linecol_space_around_invalid, "1: 2");
linecol_valid_case!(linecol_plus_sign_accepted, "+1", 1, None);
linecol_invalid_case!(linecol_overflow_invalid, "4294967296");
linecol_invalid_case!(linecol_col_overflow_invalid, "1:4294967296");
linecol_invalid_case!(linecol_decimal_invalid, "1.5");
linecol_invalid_case!(linecol_unicode_digits_invalid, "١");

#[test]
fn linecol_debug_without_column() {
    assert_eq!(format!("{:?}", LineCol { line: 1, col: None }), "L1");
}

#[test]
fn linecol_debug_with_column() {
    assert_eq!(
        format!(
            "{:?}",
            LineCol {
                line: 12,
                col: Some(4)
            }
        ),
        "L12:4"
    );
}

macro_rules! path_range_case {
    ($name:ident, $input:expr, $path:literal, $range:expr) => {
        #[test]
        fn $name() {
            let parsed = PathWithRange::new($input);
            assert_eq!(parsed.path.as_ref(), $path);
            assert_eq!(parsed.range, $range);
        }
    };
}

path_range_case!(path_range_plain_path, "src/main.rs", "src/main.rs", None);
path_range_case!(path_range_relative_path, "foo/bar.md", "foo/bar.md", None);
path_range_case!(
    path_range_leading_whitespace_trimmed,
    "   src/main.rs",
    "src/main.rs",
    None
);
path_range_case!(
    path_range_trailing_whitespace_preserved,
    "src/main.rs   ",
    "src/main.rs   ",
    None
);
path_range_case!(path_range_hash_only_path, "#", "", None);
path_range_case!(
    path_range_line_only,
    "src/main.rs#L10",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 10,
            col: None
        }
    )
);
path_range_case!(
    path_range_line_without_l_prefix,
    "src/main.rs#10",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 10,
            col: None
        }
    )
);
path_range_case!(
    path_range_lowercase_l_line,
    "src/main.rs#l10",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 10,
            col: None
        }
    )
);
path_range_case!(
    path_range_line_range,
    "src/main.rs#L10-L20",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 20,
            col: None
        }
    )
);
path_range_case!(
    path_range_line_range_without_l_prefix,
    "src/main.rs#10-20",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 20,
            col: None
        }
    )
);
path_range_case!(
    path_range_line_and_column,
    "src/main.rs#L10:2",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: Some(2)
        }..LineCol {
            line: 10,
            col: Some(2)
        }
    )
);
path_range_case!(
    path_range_line_col_range,
    "src/main.rs#L10:2-L20:4",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: Some(2)
        }..LineCol {
            line: 20,
            col: Some(4)
        }
    )
);
path_range_case!(
    path_range_invalid_line_range_falls_back_none,
    "src/main.rs#abc",
    "src/main.rs",
    None
);
path_range_case!(
    path_range_partial_invalid_end_collapses_to_start,
    "src/main.rs#L10-abc",
    "src/main.rs",
    Some(
        LineCol {
            line: 10,
            col: None
        }..LineCol {
            line: 10,
            col: None
        }
    )
);
path_range_case!(
    path_range_language_prefix_discarded,
    "rust src/lib.rs#L3",
    "src/lib.rs",
    Some(LineCol { line: 3, col: None }..LineCol { line: 3, col: None })
);
path_range_case!(
    path_range_trailing_spaces_break_range_parsing,
    "rust src/lib.rs#L3   ",
    "src/lib.rs",
    None
);
path_range_case!(
    path_range_path_with_spaces_uses_last_token,
    "my file.rs#L2",
    "file.rs",
    Some(LineCol { line: 2, col: None }..LineCol { line: 2, col: None })
);
path_range_case!(
    path_range_multiple_l_letters_stripped,
    "foo.rs#LL1",
    "foo.rs",
    Some(LineCol { line: 1, col: None }..LineCol { line: 1, col: None })
);
path_range_case!(
    path_range_extra_dash_ignores_trailing,
    "foo.rs#1-2-3",
    "foo.rs",
    Some(LineCol { line: 1, col: None }..LineCol { line: 2, col: None })
);
path_range_case!(
    path_range_absolute_path,
    "/tmp/foo.rs#L1",
    "/tmp/foo.rs",
    Some(LineCol { line: 1, col: None }..LineCol { line: 1, col: None })
);
path_range_case!(
    path_range_windows_path,
    "C:\\src\\foo.rs#L5",
    "C:\\src\\foo.rs",
    Some(LineCol { line: 5, col: None }..LineCol { line: 5, col: None })
);

macro_rules! selection_case {
    ($name:ident, $source:expr, $selected:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(rebalance_selected($source, $selected), $expected);
        }
    };
}

selection_case!(selection_plain_substring, "hello world", "lo wo", "lo wo");
selection_case!(
    selection_plain_whole_source,
    "hello world",
    "hello world",
    "hello world"
);
selection_case!(selection_plain_prefix, "hello world", "hello", "hello");
selection_case!(selection_plain_suffix, "hello world", "world", "world");
selection_case!(
    selection_plain_leading_space,
    "  spaced  ",
    "spaced",
    "spaced"
);
selection_case!(
    selection_plain_multiline,
    "one\ntwo\nthree",
    "two\nthree",
    "two\nthree"
);
selection_case!(
    selection_bold_content,
    "This is **bold** text.",
    "bold",
    "**bold**"
);
selection_case!(
    selection_bold_partial,
    "This is **bold** text.",
    "bo",
    "**bo**"
);
selection_case!(
    selection_bold_middle_part,
    "This is **bold** text.",
    "ol",
    "**ol**"
);
selection_case!(
    selection_bold_full_span,
    "This is **bold** text.",
    "**bold**",
    "**bold**"
);
selection_case!(
    selection_bold_with_following_text,
    "**bold** text",
    "bold** text",
    "**bold** text"
);
selection_case!(
    selection_bold_with_preceding_text,
    "text **bold**",
    "text **bold",
    "text **bold**"
);
selection_case!(
    selection_bold_start_inside_end_outside,
    "**bold** rest",
    "old** rest",
    "**old** rest"
);
selection_case!(
    selection_bold_start_outside_end_inside,
    "rest **bold**",
    "rest **bo",
    "rest **bo**"
);
selection_case!(
    selection_bold_opening_delimiter_half,
    "**bold** rest",
    "**bold",
    "**bold**"
);
selection_case!(
    selection_bold_closing_delimiter_half,
    "**bold** rest",
    "bold**",
    "**bold**"
);
selection_case!(
    selection_bold_only_open_delimiter,
    "**bold** rest",
    "**",
    ""
);
selection_case!(
    selection_bold_only_close_delimiter,
    "**bold** rest",
    "** rest",
    " rest"
);
selection_case!(
    selection_emphasis_content,
    "This is *italic* text.",
    "italic",
    "*italic*"
);
selection_case!(
    selection_emphasis_partial,
    "This is *italic* text.",
    "ita",
    "*ita*"
);
selection_case!(
    selection_emphasis_full_span,
    "*italic*",
    "*italic*",
    "*italic*"
);
selection_case!(
    selection_strike_content,
    "This is ~~deleted~~ text.",
    "deleted",
    "~~deleted~~"
);
selection_case!(
    selection_strike_partial,
    "This is ~~deleted~~ text.",
    "let",
    "~~let~~"
);
selection_case!(
    selection_code_content,
    "run `cargo test` now",
    "cargo",
    "cargo"
);
selection_case!(
    selection_code_partial,
    "run `cargo test` now",
    "test",
    "test"
);
selection_case!(
    selection_code_full_span,
    "run `cargo test` now",
    "`cargo test`",
    "cargo test"
);
selection_case!(
    selection_code_opening_half,
    "run `cargo test` now",
    "`cargo",
    "cargo"
);
selection_case!(
    selection_code_closing_half,
    "run `cargo test` now",
    "test`",
    "test"
);
selection_case!(
    selection_code_span_to_outside,
    "run `cargo test` now",
    "cargo test` now",
    "`cargo test` now"
);
selection_case!(
    selection_code_outside_into_span,
    "run `cargo test` now",
    "run `cargo",
    "run `cargo`"
);
selection_case!(
    selection_code_two_spans_span_between,
    "a `one` b `two` c",
    "one` b `two",
    "`one` b `two`"
);
selection_case!(
    selection_code_two_spans_selected_both,
    "a `one` b `two` c",
    "`one` b `two`",
    "`one` b `two`"
);
selection_case!(
    selection_code_single_partial_inside,
    "run `cargo test` now",
    "rgo te",
    "rgo te"
);
selection_case!(
    selection_link_text_full,
    "[Visit Rust](https://rust.org)",
    "Visit Rust",
    "[Visit Rust](https://rust.org)"
);
selection_case!(
    selection_link_text_partial,
    "[Visit Rust](https://rust.org)",
    "sit",
    "[sit](https://rust.org)"
);
selection_case!(
    selection_link_text_end_partial,
    "[Visit Rust](https://rust.org)",
    "Rust",
    "[Rust](https://rust.org)"
);
selection_case!(
    selection_link_including_brackets,
    "[Visit Rust](https://rust.org)",
    "[Visit Rust]",
    "[Visit Rust](https://rust.org)"
);
selection_case!(
    selection_link_including_dest,
    "[Visit Rust](https://rust.org)",
    "Visit Rust](https://rust.org)",
    "[Visit Rust](https://rust.org)"
);
selection_case!(
    selection_link_dest_only_collapses,
    "[Visit Rust](https://rust.org)",
    "rust.org",
    ""
);
selection_case!(
    selection_link_reference_text,
    "[Docs][guide]\n\n[guide]: https://example.com",
    "Doc",
    "[Doc][guide]"
);
selection_case!(
    selection_autolink_part,
    "visit https://example.com now",
    "example",
    "example"
);
selection_case!(
    selection_autolink_prefix,
    "visit https://example.com now",
    "https://ex",
    "https://ex"
);
selection_case!(
    selection_autolink_mixed,
    "visit https://example.com now",
    "sit https://ex",
    "sit https://ex"
);
selection_case!(
    selection_nested_bold_italic_partial,
    "**bold _italic_**",
    "alic",
    "**_alic_**"
);
selection_case!(
    selection_nested_bold_italic_full,
    "**bold _italic_**",
    "italic",
    "**_italic_**"
);
selection_case!(
    selection_nested_bold_italic_whole,
    "**bold _italic_**",
    "bold _italic_",
    "**bold _italic_**"
);
selection_case!(
    selection_nested_bold_with_text,
    "This is **bold _italic_ text** here",
    "italic",
    "**_italic_**"
);
selection_case!(
    selection_nested_selection_starts_before,
    "This is **bold _italic_ text** here",
    "bold _ita",
    "**bold _ita_**"
);
selection_case!(
    selection_nested_selection_ends_after,
    "This is **bold _italic_ text** here",
    "alic_ text",
    "**_alic_ text**"
);
selection_case!(
    selection_bold_around_code,
    "**bold `code` here**",
    "code",
    "**`code`**"
);
selection_case!(
    selection_bold_around_code_partial,
    "**bold `code` here**",
    "od",
    "**`od`**"
);
selection_case!(
    selection_multi_block_span,
    "**bold**\n\n*italic*",
    "ld**\n\n*ita",
    "**ld**\n\n*ita*"
);
selection_case!(
    selection_multi_block_plain,
    "para one\n\npara two",
    "one\n\npara",
    "one\n\npara"
);
selection_case!(
    selection_multi_block_full,
    "**bold**\n\n*italic*",
    "**bold**\n\n*italic*",
    "**bold**\n\n*italic*"
);
selection_case!(
    selection_heading_text,
    "# Hello **World**",
    "Hello",
    "Hello"
);
selection_case!(
    selection_heading_bold,
    "# Hello **World**",
    "Wor",
    "**Wor**"
);
selection_case!(
    selection_list_bold,
    "- item **bold**\n- next",
    "bold",
    "**bold**"
);
selection_case!(
    selection_strikethrough_nested,
    "~~strike *inner*~~",
    "inner",
    "~~*inner*~~"
);
selection_case!(
    selection_plain_with_escaped_star,
    "a \\* b",
    "a \\*",
    "a \\*"
);
selection_case!(selection_unicode_span, "**café**", "af", "**af**");
selection_case!(selection_unicode_plain, "café 日本語", "é 日", "é 日");

#[test]
fn selection_empty_range_is_empty() {
    assert_eq!(rebalance("abc", 1..1), "");
}

#[test]
fn selection_inverted_range_is_empty() {
    let range = std::ops::Range { start: 2, end: 1 };
    assert_eq!(rebalance("abc", range), "");
}

#[test]
fn selection_out_of_bounds_start_is_empty() {
    assert_eq!(rebalance("abc", 5..10), "");
}

#[test]
fn selection_clamps_end_past_source() {
    assert_eq!(rebalance("abc", 1..100), "bc");
}

#[test]
fn selection_clamps_both_ends() {
    assert_eq!(rebalance("abc", 0..100), "abc");
}

#[test]
fn selection_snaps_start_out_of_multibyte_character() {
    assert_eq!(rebalance("é", 1..2), "é");
}

#[test]
fn selection_snaps_end_out_of_multibyte_character() {
    assert_eq!(rebalance("é", 0..1), "é");
}

#[test]
fn selection_whole_multibyte_is_preserved() {
    assert_eq!(rebalance("αβγ", 2..4), "β");
}

#[test]
fn selection_inside_code_span_ignores_outer_bold() {
    let parsed = parse("**bold with `code` inside**");
    let selected = "code";
    let start = "**bold with `code` inside**".find(selected).unwrap();
    let selection = start..start + selected.len();
    let code_span_count = parsed
        .events
        .iter()
        .filter(|(_, event)| matches!(event, MarkdownEvent::Code))
        .count();
    assert_eq!(code_span_count, 1);
    assert_eq!(
        rebalance("**bold with `code` inside**", selection),
        "**`code`**"
    );
}

#[test]
fn selection_parsed_data_exposes_source_and_events() {
    let parsed = parse("# Title\n\nBody");
    assert_eq!(parsed.events.len() > 4, true);
    assert_eq!(parsed.root_block_starts.len(), 2);
}

macro_rules! heading_case {
    ($name:ident, $source:literal, $level:expr, $text:literal) => {
        #[test]
        fn $name() {
            let parsed = parse($source);
            assert!(
                starts(&parsed).iter().any(|tag| matches!(
                    tag,
                    MarkdownTag::Heading { level, .. } if *level == $level
                )),
                "missing heading level in {:?}",
                $source
            );
            assert!(ends(&parsed).iter().any(|tag| matches!(
                tag,
                MarkdownTagEnd::Heading(level) if *level == $level
            )));
            assert_eq!(rendered_text($source, &parsed), $text);
        }
    };
}

heading_case!(heading_level_1, "# One", HeadingLevel::H1, "One");
heading_case!(heading_level_2, "## Two", HeadingLevel::H2, "Two");
heading_case!(heading_level_3, "### Three", HeadingLevel::H3, "Three");
heading_case!(heading_level_4, "#### Four", HeadingLevel::H4, "Four");
heading_case!(heading_level_5, "##### Five", HeadingLevel::H5, "Five");
heading_case!(heading_level_6, "###### Six", HeadingLevel::H6, "Six");
heading_case!(
    heading_with_emphasis,
    "## Hello *world*",
    HeadingLevel::H2,
    "Hello world"
);
heading_case!(
    heading_with_code,
    "### Code `value` here",
    HeadingLevel::H3,
    "Code value here"
);
heading_case!(
    heading_with_strong,
    "# Very **important**",
    HeadingLevel::H1,
    "Very important"
);
heading_case!(
    heading_with_escaped_text,
    "# A \\# B",
    HeadingLevel::H1,
    "A # B"
);
heading_case!(
    heading_with_trailing_hashes,
    "## Closed ##",
    HeadingLevel::H2,
    "Closed"
);

#[test]
fn heading_with_attributes_records_id_classes_and_attrs() {
    let parsed = parse("# Title {#custom .class1 .class2 key=value}");
    let heading = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Heading {
                id, classes, attrs, ..
            } => Some((id, classes, attrs)),
            _ => None,
        })
        .unwrap();
    let expected_classes = vec![SharedString::from("class1"), SharedString::from("class2")];
    let expected_attrs = vec![(SharedString::from("key"), Some(SharedString::from("value")))];
    assert_eq!(heading.0.as_deref(), Some("custom"));
    assert_eq!(heading.1, expected_classes);
    assert_eq!(heading.2, expected_attrs);
}

#[test]
fn paragraph_events_are_balanced() {
    let parsed = parse("first\n\nsecond");
    let paragraph_starts = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::Paragraph))
        .count();
    let paragraph_ends = ends(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTagEnd::Paragraph))
        .count();
    assert_eq!(paragraph_starts, 2);
    assert_eq!(paragraph_ends, 2);
}

#[test]
fn paragraph_rendered_text_joins_soft_break_lines() {
    let source = "line one\nline two";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "line oneline two");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::SoftBreak))
    );
}

#[test]
fn paragraph_two_trailing_spaces_emit_hard_break() {
    let parsed = parse("line one  \nline two");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
}

#[test]
fn paragraph_backslash_line_ending_emits_hard_break() {
    let parsed = parse("line one\\\nline two");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
}

#[test]
fn rule_generates_root_block() {
    let source = "before\n\n---\n\nafter";
    let parsed = parse(source);
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::Rule))
    );
    assert_eq!(parsed.root_block_starts.len(), 3);
}

#[test]
fn root_block_starts_match_top_level_blocks() {
    let source = "# Title\n\nPara\n\n- item";
    let parsed = parse(source);
    let starts: &[usize] = parsed.root_block_starts.as_ref();
    assert_eq!(starts, &[0usize, 9, 15]);
}

macro_rules! blockquote_kind_case {
    ($name:ident, $source:literal, $kind:expr) => {
        #[test]
        fn $name() {
            let parsed = parse($source);
            let kinds: Vec<_> = starts(&parsed)
                .into_iter()
                .filter_map(|tag| match tag {
                    MarkdownTag::BlockQuote(kind) => Some(kind),
                    _ => None,
                })
                .collect();
            assert_eq!(kinds, vec![$kind]);
        }
    };
}

blockquote_kind_case!(blockquote_plain, "> quote", None);
blockquote_kind_case!(
    blockquote_note,
    "> [!NOTE]\n> text",
    Some(BlockQuoteKind::Note)
);
blockquote_kind_case!(
    blockquote_tip,
    "> [!TIP]\n> text",
    Some(BlockQuoteKind::Tip)
);
blockquote_kind_case!(
    blockquote_important,
    "> [!IMPORTANT]\n> text",
    Some(BlockQuoteKind::Important)
);
blockquote_kind_case!(
    blockquote_warning,
    "> [!WARNING]\n> text",
    Some(BlockQuoteKind::Warning)
);
blockquote_kind_case!(
    blockquote_caution,
    "> [!CAUTION]\n> text",
    Some(BlockQuoteKind::Caution)
);

#[test]
fn blockquote_rendered_text() {
    let source = "> quoted **text**";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "quoted text");
}

#[test]
fn blockquote_nested_quotes() {
    let parsed = parse("> outer\n>\n> > inner");
    let count = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::BlockQuote(_)))
        .count();
    assert_eq!(count, 2);
}

#[test]
fn unordered_list_has_items() {
    let parsed = parse("- one\n- two\n- three");
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::List(None)))
    );
    let items = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::Item))
        .count();
    assert_eq!(items, 3);
}

#[test]
fn ordered_list_records_start_number() {
    let parsed = parse("3. three\n4. four");
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::List(Some(3))))
    );
}

#[test]
fn ordered_list_from_one_records_one() {
    let parsed = parse("1. one\n2. two");
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::List(Some(1))))
    );
}

#[test]
fn nested_list_creates_nested_list_tags() {
    let parsed = parse("- parent\n  - child\n- sibling");
    let lists = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::List(_)))
        .count();
    assert_eq!(lists, 2);
    let items = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::Item))
        .count();
    assert_eq!(items, 3);
}

#[test]
fn task_list_marks_checked_and_unchecked() {
    let source = "- [x] done\n- [ ] todo";
    let parsed = parse(source);
    let markers: Vec<_> = parsed
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            MarkdownEvent::TaskListMarker(checked) => Some(*checked),
            _ => None,
        })
        .collect();
    assert_eq!(markers, vec![true, false]);
}

#[test]
fn task_list_uppercase_x_is_checked() {
    let parsed = parse("- [X] done");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::TaskListMarker(true)))
    );
}

#[test]
fn list_item_with_multiple_paragraphs() {
    let parsed = parse("- first paragraph\n\n  second paragraph");
    let paragraphs = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::Paragraph))
        .count();
    assert_eq!(paragraphs, 2);
}

macro_rules! table_alignment_case {
    ($name:ident, $delimiter:literal, $expected:expr) => {
        #[test]
        fn $name() {
            let source = format!("| Head |\n|{}|\n| Cell |\n", $delimiter);
            let parsed = parse(&source);
            let alignments = starts(&parsed)
                .into_iter()
                .find_map(|tag| match tag {
                    MarkdownTag::Table(alignments) => Some(alignments),
                    _ => None,
                })
                .expect("table should parse");
            assert_eq!(alignments, vec![$expected]);
        }
    };
}

table_alignment_case!(table_alignment_none, "---", Alignment::None);
table_alignment_case!(table_alignment_left, ":---", Alignment::Left);
table_alignment_case!(table_alignment_center, ":---:", Alignment::Center);
table_alignment_case!(table_alignment_right, "---:", Alignment::Right);

#[test]
fn table_parses_header_and_body_structure() {
    let source = "| A | B |\n|:--|--:|\n| 1 | 2 |\n";
    let parsed = parse(source);
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::TableHead))
    );
    let rows = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::TableRow))
        .count();
    let cells = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::TableCell))
        .count();
    assert_eq!(rows, 1);
    assert_eq!(cells, 4);
    let cell_texts: Vec<_> = parsed
        .events
        .iter()
        .filter_map(|(range, event)| {
            matches!(event, MarkdownEvent::Text).then(|| source[range.clone()].trim())
        })
        .collect();
    assert_eq!(cell_texts, vec!["A", "B", "1", "2"]);
}

#[test]
fn table_escaped_pipe_in_inline_code_is_substituted() {
    let source = "| Pattern |\n| --- |\n| `a\\|b` |";
    let parsed = parse(source);
    assert!(parsed.events.iter().any(|(_, event)| {
        matches!(event, MarkdownEvent::SubstitutedCode(text) if text == "a|b")
    }));
}

#[test]
fn table_inline_code_without_pipe_stays_code() {
    let source = "| Pattern |\n| --- |\n| `abc` |";
    let parsed = parse(source);
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::Code))
    );
}

#[test]
fn table_with_alignment_alignment_column_count_matches_header() {
    let source = "| A | B | C |\n|:--|:-:|--:|\n| 1 | 2 | 3 |";
    let parsed = parse(source);
    let alignments = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Table(alignments) => Some(alignments),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        alignments,
        vec![Alignment::Left, Alignment::Center, Alignment::Right]
    );
}

#[test]
fn fenced_code_block_with_language() {
    let source = "```rust\nfn main() {}\n```";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("rust".into()));
    assert_eq!(metadata.line_count, 1);
    assert!(metadata.is_fenced_closed);
    assert_eq!(&source[metadata.content_range], "fn main() {}\n");
    assert!(parsed.language_names.contains("rust"));
    assert!(!parsed.has_untagged_code_block);
}

#[test]
fn fenced_code_block_without_language_is_untagged() {
    let source = "```\nplain code\n```";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::Fenced);
    assert!(metadata.is_fenced_closed);
    assert_eq!(&source[metadata.content_range], "plain code\n");
    assert!(parsed.has_untagged_code_block);
}

#[test]
fn fenced_code_block_empty_content() {
    let source = "```\n```";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::Fenced);
    assert!(metadata.is_fenced_closed);
    assert_eq!(metadata.line_count, 0);
    assert_eq!(metadata.content_range, 4..4);
}

#[test]
fn fenced_code_block_tilde_fence() {
    let source = "~~~python\nprint(1)\n~~~";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("python".into()));
    assert!(metadata.is_fenced_closed);
    assert_eq!(&source[metadata.content_range], "print(1)\n");
}

#[test]
fn fenced_code_block_longer_opening_fence() {
    let source = "````md\n```\n````";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("md".into()));
    assert!(metadata.is_fenced_closed);
    assert_eq!(&source[metadata.content_range], "```\n");
    assert_eq!(metadata.line_count, 1);
}

#[test]
fn fenced_code_block_counts_multiple_lines() {
    let source = "```\na\nb\nc\n```";
    let parsed = parse(source);
    let (_, metadata) = code_block(&parsed);
    assert_eq!(metadata.line_count, 3);
    assert_eq!(&source[metadata.content_range], "a\nb\nc\n");
}

#[test]
fn fenced_code_block_unclosed_is_not_closed() {
    let source = "```rust\nfn main() {}";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("rust".into()));
    assert!(!metadata.is_fenced_closed);
    assert_eq!(&source[metadata.content_range], "fn main() {}");
}

#[test]
fn fenced_code_block_closing_fence_with_trailing_text_is_not_closed() {
    let source = "```rust\ncode\n``` extra";
    let parsed = parse(source);
    let (_, metadata) = code_block(&parsed);
    assert!(!metadata.is_fenced_closed);
}

#[test]
fn fenced_code_block_mismatched_fence_character_is_not_closed() {
    let source = "```mermaid\ngraph TD;\n~~~";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("mermaid".into()));
    assert!(!metadata.is_fenced_closed);
}

#[test]
fn indented_code_block_metadata() {
    let source = "    let value = 1;";
    let parsed = parse(source);
    let (kind, metadata) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::Indented);
    assert_eq!(&source[metadata.content_range], "let value = 1;");
    assert!(!metadata.is_fenced_closed);
}

#[test]
fn fenced_code_block_with_path_range() {
    let source = "```path/to/file.rs#L10-L20\nfn main() {}\n```";
    let parsed = parse(source);
    let (kind, _) = code_block(&parsed);
    let CodeBlockKind::FencedSrc(path_range) = kind else {
        panic!("expected source path code block");
    };
    assert_eq!(path_range.path.as_ref(), "path/to/file.rs");
    assert_eq!(
        path_range.range,
        Some(
            LineCol {
                line: 10,
                col: None,
            }..LineCol {
                line: 20,
                col: None,
            }
        )
    );
    assert!(parsed.language_paths.contains("path/to/file.rs"));
    assert!(parsed.language_names.is_empty());
}

#[test]
fn fenced_code_block_with_language_prefix_uses_path_token() {
    let source = "```rust src/main.rs#L1\nfn main() {}\n```";
    let parsed = parse(source);
    let (kind, _) = code_block(&parsed);
    let CodeBlockKind::FencedSrc(path_range) = kind else {
        panic!("expected source path code block");
    };
    assert_eq!(path_range.path.as_ref(), "src/main.rs");
    assert_eq!(
        path_range.range,
        Some(LineCol { line: 1, col: None }..LineCol { line: 1, col: None })
    );
    assert!(parsed.language_paths.contains("src/main.rs"));
}

#[test]
fn fenced_code_block_info_string_preserved_as_language_name() {
    let source = "```rust ignore\ncode\n```";
    let parsed = parse(source);
    let (kind, _) = code_block(&parsed);
    assert_eq!(kind, CodeBlockKind::FencedLang("rust ignore".into()));
    assert!(parsed.language_names.contains("rust ignore"));
}

#[test]
fn inline_code_does_not_autolink_url() {
    let source = "`https://example.com`";
    let parsed = parse(source);
    assert!(
        !starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Link { .. }))
    );
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::Code))
    );
    assert_eq!(rendered_text(source, &parsed), "https://example.com");
}

#[test]
fn inline_code_with_double_backticks_strips_matching_ticks() {
    let source = "``code with ` tick``";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "code with ` tick");
}

#[test]
fn inline_code_unterminated_is_text() {
    let source = "a `unterminated";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "a `unterminated");
}

#[test]
fn inline_code_multi_backticks_content_range() {
    let source = "``a``";
    let parsed = parse(source);
    let code_range = parsed
        .events
        .iter()
        .find_map(|(range, event)| matches!(event, MarkdownEvent::Code).then(|| range.clone()))
        .unwrap();
    assert_eq!(code_range, 2..3);
}

#[test]
fn inline_link_full_metadata() {
    let source = "[text](https://example.com \"Title\")";
    let parsed = parse(source);
    let link = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link {
                link_type,
                dest_url,
                title,
                id,
            } => Some((link_type, dest_url, title, id)),
            _ => None,
        })
        .unwrap();
    assert_eq!(link.0, LinkType::Inline);
    assert_eq!(link.1.as_ref(), "https://example.com");
    assert_eq!(link.2.as_ref(), "Title");
    assert_eq!(link.3.as_ref(), "");
    assert_eq!(rendered_text(source, &parsed), "text");
}

#[test]
fn inline_link_without_title_has_empty_title() {
    let source = "[text](https://example.com)";
    let parsed = parse(source);
    let title = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link { title, .. } => Some(title),
            _ => None,
        })
        .unwrap();
    assert_eq!(title.as_ref(), "");
}

#[test]
fn reference_link_uses_definition_and_records_definition_span() {
    let source = "[text][ref]\n\n[ref]: https://example.com \"Doc\"";
    let parsed = parse(source);
    let link = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link {
                link_type,
                dest_url,
                title,
                id,
            } => Some((link_type, dest_url, title, id)),
            _ => None,
        })
        .unwrap();
    assert_eq!(link.0, LinkType::Reference);
    assert_eq!(link.1.as_ref(), "https://example.com");
    assert_eq!(link.2.as_ref(), "Doc");
    assert_eq!(link.3.as_ref(), "ref");
    assert_eq!(parsed.link_definition_spans.len(), 1);
    assert!(source[parsed.link_definition_spans[0].clone()].starts_with("[ref]:"));
    assert_eq!(rendered_text(source, &parsed), "text");
}

#[test]
fn collapsed_reference_link_resolves() {
    let source = "[ref][]\n\n[ref]: https://example.com";
    let parsed = parse(source);
    let dest = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link { dest_url, .. } => Some(dest_url),
            _ => None,
        })
        .unwrap();
    assert_eq!(dest.as_ref(), "https://example.com");
    assert_eq!(rendered_text(source, &parsed), "ref");
}

#[test]
fn shortcut_reference_link_resolves() {
    let source = "[ref]\n\n[ref]: https://example.com";
    let parsed = parse(source);
    let dest = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link { dest_url, .. } => Some(dest_url),
            _ => None,
        })
        .unwrap();
    assert_eq!(dest.as_ref(), "https://example.com");
    assert_eq!(rendered_text(source, &parsed), "ref");
}

#[test]
fn angle_bracket_autolink_parses() {
    let source = "<https://example.com/path>";
    let parsed = parse(source);
    let link = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Link {
                link_type,
                dest_url,
                ..
            } => Some((link_type, dest_url)),
            _ => None,
        })
        .unwrap();
    assert_eq!(link.0, LinkType::Autolink);
    assert_eq!(link.1.as_ref(), "https://example.com/path");
    assert_eq!(rendered_text(source, &parsed), "https://example.com/path");
}

#[test]
fn email_autolink_parses() {
    let source = "<user@example.com>";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "user@example.com");
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Link { .. }))
    );
}

#[test]
fn plain_url_autolink_parses() {
    let source = "go https://example.com now";
    let parsed = parse(source);
    let links: Vec<_> = starts(&parsed)
        .into_iter()
        .filter_map(|tag| match tag {
            MarkdownTag::Link { dest_url, .. } => Some(dest_url),
            _ => None,
        })
        .collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].as_ref(), "https://example.com");
    assert_eq!(rendered_text(source, &parsed), "go https://example.com now");
}

#[test]
fn multiple_plain_urls_parse_as_links() {
    let source = "one https://a.example two https://b.example";
    let parsed = parse(source);
    let links = starts(&parsed)
        .iter()
        .filter(|tag| matches!(tag, MarkdownTag::Link { .. }))
        .count();
    assert_eq!(links, 2);
}

#[test]
fn link_with_nested_formatting() {
    let source = "[**bold** and *italic*](https://example.com)";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "bold and italic");
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Strong))
    );
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Emphasis))
    );
}

#[test]
fn image_parses_destination_title_and_alt() {
    let source = "![alt text](images/pic.png \"Picture\")";
    let parsed = parse(source);
    let image = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Image {
                link_type,
                dest_url,
                title,
                ..
            } => Some((link_type, dest_url, title)),
            _ => None,
        })
        .unwrap();
    assert_eq!(image.0, LinkType::Inline);
    assert_eq!(image.1.as_ref(), "images/pic.png");
    assert_eq!(image.2.as_ref(), "Picture");
}

#[test]
fn image_reference_parses() {
    let source = "![alt][pic]\n\n[pic]: images/pic.png";
    let parsed = parse(source);
    let dest = starts(&parsed)
        .into_iter()
        .find_map(|tag| match tag {
            MarkdownTag::Image { dest_url, .. } => Some(dest_url),
            _ => None,
        })
        .unwrap();
    assert_eq!(dest.as_ref(), "images/pic.png");
}

#[test]
fn emphasis_strong_and_strikethrough_tags() {
    let source = "**b** *i* ~~s~~";
    let parsed = parse(source);
    let tags = starts(&parsed);
    assert!(tags.iter().any(|tag| matches!(tag, MarkdownTag::Strong)));
    assert!(tags.iter().any(|tag| matches!(tag, MarkdownTag::Emphasis)));
    assert!(
        tags.iter()
            .any(|tag| matches!(tag, MarkdownTag::Strikethrough))
    );
    assert_eq!(rendered_text(source, &parsed), "b i s");
}

#[test]
fn superscript_is_parsed() {
    let source = "x ^2^ y";
    let parsed = parse(source);
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Superscript))
    );
    assert_eq!(rendered_text(source, &parsed), "x 2 y");
}

#[test]
fn subscript_is_parsed() {
    let source = "x ~2~ y";
    let parsed = parse(source);
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Subscript))
    );
    assert_eq!(rendered_text(source, &parsed), "x 2 y");
}

#[test]
fn smart_punctuation_dashes_and_ellipsis() {
    let source = "-- --- ...";
    let parsed = parse(source);
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::SubstitutedText(t) if t == "–"))
    );
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::SubstitutedText(t) if t == "—"))
    );
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::SubstitutedText(t) if t == "…"))
    );
}

#[test]
fn smart_punctuation_quotes() {
    let source = "\"double\" 'single'";
    let parsed = parse(source);
    let substituted: String = parsed
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            MarkdownEvent::SubstitutedText(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(substituted.contains('\u{201c}'));
    assert!(substituted.contains('\u{201d}'));
    assert!(substituted.contains('\u{2018}'));
    assert!(substituted.contains('\u{2019}'));
}

#[test]
fn html_entity_ampersand_is_decoded() {
    let source = "a &amp; b";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "a & b");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::SubstitutedText(t) if t == "&"))
    );
}

#[test]
fn html_entity_nbsp_is_decoded() {
    let source = "a&nbsp;b";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "a\u{a0}b");
}

#[test]
fn html_numeric_entity_is_decoded() {
    let source = "&#65;&#66;";
    let parsed = parse(source);
    assert_eq!(rendered_text(source, &parsed), "AB");
}

#[test]
fn escaped_markdown_punctuation_renders_literally() {
    let source = r"\*not italic\* and \_not underscore\_";
    let parsed = parse(source);
    assert_eq!(
        rendered_text(source, &parsed),
        "*not italic* and _not underscore_"
    );
    assert!(
        !starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::Emphasis))
    );
}

#[test]
fn inline_html_without_parse_html_is_recorded_as_inline_html() {
    let source = "a <span>b</span> c";
    let parsed = parse(source);
    let count = parsed
        .events
        .iter()
        .filter(|(_, event)| matches!(event, MarkdownEvent::InlineHtml))
        .count();
    assert!(count >= 2);
    assert_eq!(rendered_text(source, &parsed), "a b c");
}

#[test]
fn br_tag_becomes_hard_break_when_parse_html_enabled() {
    let source = "a<br>b";
    let parsed = parse_html(source);
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
    assert_eq!(rendered_text(source, &parsed), "ab");
}

#[test]
fn self_closing_br_tag_becomes_hard_break() {
    let parsed = parse_html("a<br/>b");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
}

#[test]
fn br_tag_with_attributes_becomes_hard_break() {
    let parsed = parse_html("a<br class=\"x\">b");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
}

#[test]
fn br_tag_stays_inline_html_without_parse_html() {
    let parsed = parse("a<br>b");
    assert!(
        parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::InlineHtml))
    );
    assert!(
        !parsed
            .events
            .iter()
            .any(|(_, event)| matches!(event, MarkdownEvent::HardBreak))
    );
}

#[test]
fn html_block_is_parsed_when_html_parsing_enabled() {
    let source = "<div>\nhello\n</div>";
    let parsed = parse_html(source);
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::HtmlBlock))
    );
    assert!(!parsed.html_blocks.is_empty());
}

#[test]
fn html_block_parse_html_disabled_keeps_raw_children_empty() {
    let source = "<!-- comment -->\n\ntext";
    let parsed = parse(source);
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::HtmlBlock))
    );
    assert_eq!(rendered_text("text", &parse("text")), "text");
    assert!(parsed.html_blocks.is_empty());
}

#[test]
fn footnote_reference_and_definition() {
    let source = "Ref[^1]\n\n[^1]: Definition text";
    let parsed = parse(source);
    assert!(parsed.events.iter().any(
        |(_, event)| matches!(event, MarkdownEvent::FootnoteReference(label) if label == "1")
    ));
    assert!(
        starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::FootnoteDefinition(label) if label == "1"))
    );
    assert_eq!(
        parsed.footnote_definitions.get("1").copied(),
        Some(source.find("Definition").unwrap())
    );
}

#[test]
fn multiple_footnotes_recorded() {
    let source = "a[^one] b[^two]\n\n[^one]: First\n\n[^two]: Second";
    let parsed = parse(source);
    assert_eq!(parsed.footnote_definitions.len(), 2);
    assert!(parsed.footnote_definitions.contains_key("one"));
    assert!(parsed.footnote_definitions.contains_key("two"));
}

#[test]
fn footnote_without_definition_has_no_mapping() {
    let parsed = parse("ref[^missing]");
    assert!(parsed.footnote_definitions.is_empty());
}

#[test]
fn metadata_yaml_block_rows_are_sliced() {
    let source = "---\ntitle: Post\nauthor: Zed\n---\nBody";
    let parsed = parse_metadata(source);
    let block = &parsed.metadata_blocks[&0];
    assert_eq!(
        &source[block.content_range.clone()],
        "title: Post\nauthor: Zed\n"
    );
    let rows = block.rows.as_ref().expect("simple rows");
    let pairs: Vec<_> = rows
        .iter()
        .map(|row| (&source[row.key.clone()], &source[row.value.clone()]))
        .collect();
    assert_eq!(pairs, vec![("title", "Post"), ("author", "Zed")]);
    assert!(rendered_text(source, &parsed).ends_with("Body"));
}

#[test]
fn metadata_yaml_block_nested_values_fall_back_to_none_rows() {
    let source = "---\ntags:\n  - zed\n---\nBody";
    let parsed = parse_metadata(source);
    let block = &parsed.metadata_blocks[&0];
    assert!(block.rows.is_none());
    assert_eq!(&source[block.content_range.clone()], "tags:\n  - zed\n");
}

#[test]
fn metadata_pluses_block_is_parsed() {
    let source = "+++\ntitle = \"Example\"\n+++\n\nBody";
    let parsed = parse_metadata(source);
    assert!(parsed.events.iter().any(|(_, event)| matches!(
        event,
        MarkdownEvent::Start(MarkdownTag::MetadataBlock(MetadataBlockKind::PlusesStyle))
    )));
    assert_eq!(parsed.metadata_blocks.len(), 1);
    assert!(rendered_text(source, &parsed).ends_with("Body"));
}

#[test]
fn metadata_disabled_omits_block_events() {
    let source = "+++\ntitle = \"Example\"\n+++\n\nBody";
    let parsed = parse(source);
    assert!(parsed.metadata_blocks.is_empty());
    assert!(
        !starts(&parsed)
            .iter()
            .any(|tag| matches!(tag, MarkdownTag::MetadataBlock(_)))
    );
    assert_eq!(rendered_text(source, &parsed), "Body");
}

#[test]
fn metadata_row_spacing_around_colon_is_trimmed() {
    let source = "---\n  title  :   Post  \n---\nBody";
    let parsed = parse_metadata(source);
    let block = &parsed.metadata_blocks[&0];
    assert!(block.rows.is_none());
}

#[test]
fn metadata_plain_pairs_with_trims() {
    let source = "---\ntitle:   Post   \n---\nBody";
    let parsed = parse_metadata(source);
    let block = &parsed.metadata_blocks[&0];
    let rows = block.rows.as_ref().expect("rows should parse");
    assert_eq!(rows.len(), 1);
    assert_eq!(&source[rows[0].key.clone()], "title");
    assert_eq!(&source[rows[0].value.clone()], "Post");
}

#[test]
fn metadata_missing_colon_falls_back_to_none() {
    let source = "---\ntitle = Post\n---\nBody";
    let parsed = parse_metadata(source);
    assert!(parsed.metadata_blocks[&0].rows.is_none());
}

#[test]
fn metadata_leading_whitespace_line_falls_back_to_none() {
    let source = "---\ntitle: Post\n  indented: value\n---\nBody";
    let parsed = parse_metadata(source);
    assert!(parsed.metadata_blocks[&0].rows.is_none());
}

#[test]
fn metadata_empty_value_falls_back_to_none() {
    let source = "---\ntitle:   \n---\nBody";
    let parsed = parse_metadata(source);
    assert!(parsed.metadata_blocks[&0].rows.is_none());
}

#[test]
fn metadata_title_only_colon_falls_back_to_none() {
    let source = "---\ntitle:\n---\nBody";
    let parsed = parse_metadata(source);
    assert!(parsed.metadata_blocks[&0].rows.is_none());
}

#[test]
fn metadata_metadata_block_starts_at_zero_and_content_is_sliced() {
    let source = "---\nkey: value\n---\nBody";
    let parsed = parse_metadata(source);
    let block = parsed.metadata_blocks.get(&0).expect("block at start");
    assert_eq!(&source[block.content_range.clone()], "key: value\n");
}

#[test]
fn metadata_body_after_block_is_paragraph() {
    let source = "---\nkey: value\n---\n\n# Heading";
    let parsed = parse_metadata(source);
    assert!(starts(&parsed).iter().any(|tag| matches!(
        tag,
        MarkdownTag::Heading {
            level: HeadingLevel::H1,
            ..
        }
    )));
}

#[test]
fn heading_slug_maps_to_heading_text_offset() {
    let parsed = parse_slugs("# Hello World");
    assert_eq!(parsed.heading_slugs.get("hello-world").copied(), Some(2));
}

#[test]
fn heading_slug_with_inline_code() {
    let parsed = parse_slugs("## Code `block`");
    let offset = parsed.heading_slugs.get("code-block").copied();
    assert_eq!(offset, Some(3));
}

#[test]
fn heading_slug_with_emphasis_text() {
    let parsed = parse_slugs("# *Hello* World");
    assert_eq!(parsed.heading_slugs.get("hello-world").copied(), Some(3));
}

#[test]
fn heading_slug_numbers_are_preserved() {
    let parsed = parse_slugs("# Rust 2024");
    assert!(parsed.heading_slugs.contains_key("rust-2024"));
}

#[test]
fn heading_slugs_deduplicate_repeated_headings() {
    let parsed = parse_slugs("# Foo\n\n## Foo\n\n### Foo");
    assert_eq!(parsed.heading_slugs.len(), 3);
    assert!(parsed.heading_slugs.contains_key("foo"));
    assert!(parsed.heading_slugs.contains_key("foo-1"));
    assert!(parsed.heading_slugs.contains_key("foo-2"));
}

#[test]
fn heading_slugs_with_same_slug_advance_source_offsets() {
    let parsed = parse_slugs("# Foo\n\n## Foo");
    let first = parsed.heading_slugs["foo"];
    let second = parsed.heading_slugs["foo-1"];
    assert!(first < second);
}

#[test]
fn heading_slugs_disabled_by_default() {
    let parsed = parse("# Hello");
    assert!(parsed.heading_slugs.is_empty());
}

#[test]
fn heading_slug_duplicate_suffix_collision_advances() {
    let parsed = parse_slugs("# Foo\n\n## Foo\n\n## Foo 1");
    assert!(parsed.heading_slugs.contains_key("foo"));
    assert!(parsed.heading_slugs.contains_key("foo-1"));
    assert!(parsed.heading_slugs.contains_key("foo-1-1"));
}

#[test]
fn parse_links_only_without_urls_produces_text_event() {
    let events = parse_links_only("plain text");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, 0..10);
    assert_eq!(events[0].1, MarkdownEvent::Text);
}

#[test]
fn parse_links_only_with_single_url() {
    let source = "see https://example.com end";
    let events = parse_links_only(source);
    assert!(events.iter().any(|(range, event)| {
        *range == (4..23)
            && matches!(
                event,
                MarkdownEvent::Start(MarkdownTag::Link { dest_url, .. })
                    if dest_url.as_ref() == "https://example.com"
            )
    }));
    assert!(
        events
            .iter()
            .any(|(range, event)| *range == (4..23) && *event == MarkdownEvent::Text)
    );
    assert!(
        events.iter().any(|(range, event)| *range == (4..23)
            && *event == MarkdownEvent::End(MarkdownTagEnd::Link))
    );
}

#[test]
fn parse_links_only_with_url_only() {
    let source = "https://example.com";
    let events = parse_links_only(source);
    assert_eq!(events.len(), 3);
    assert_eq!(
        events[0].1,
        MarkdownEvent::Start(MarkdownTag::Link {
            link_type: LinkType::Autolink,
            dest_url: "https://example.com".into(),
            title: "".into(),
            id: "".into(),
        })
    );
}

#[test]
fn parse_links_only_with_multiple_urls() {
    let source = "a https://one.example b https://two.example c";
    let events = parse_links_only(source);
    let starts = events
        .iter()
        .filter(|(_, event)| matches!(event, MarkdownEvent::Start(MarkdownTag::Link { .. })))
        .count();
    assert_eq!(starts, 2);
    let ends = events
        .iter()
        .filter(|(_, event)| matches!(event, MarkdownEvent::End(MarkdownTagEnd::Link)))
        .count();
    assert_eq!(ends, 2);
}

#[test]
fn parse_links_only_text_events_are_contiguous() {
    let source = "x https://example.com y";
    let events = parse_links_only(source);
    assert_eq!(events[0].0, 0..2);
    assert_eq!(events.last().unwrap().0, 21..23);
}

#[test]
fn parse_links_only_empty_source_yields_no_events() {
    assert!(parse_links_only("").is_empty());
}

#[test]
fn extract_code_block_content_range_simple() {
    let input = "```rust\nlet x = 5;\n```";
    assert_eq!(extract_code_block_content_range(input), 8..19);
}

#[test]
fn extract_code_block_content_range_plain_text_returns_all() {
    let input = "plain text";
    assert_eq!(extract_code_block_content_range(input), 0..10);
}

#[test]
fn extract_code_block_content_range_tilde_fence() {
    let input = "~~~md\n# title\n~~~";
    assert_eq!(extract_code_block_content_range(input), 6..14);
}

#[test]
fn extract_code_block_content_range_unclosed() {
    let input = "```rust\ncode";
    assert_eq!(extract_code_block_content_range(input), 8..12);
}

#[test]
fn extract_code_block_content_range_less_than_three_fences() {
    let input = "``code``";
    assert_eq!(extract_code_block_content_range(input), 0..8);
}

#[test]
fn extract_code_block_content_range_closing_fence_longer_than_opening() {
    let input = "```rust\ncode\n````";
    assert_eq!(extract_code_block_content_range(input), 8..13);
}

#[test]
fn extract_code_block_content_range_closing_fence_indented_up_to_three_spaces() {
    let input = "```rust\ncode\n   ```";
    assert_eq!(extract_code_block_content_range(input), 8..13);
}

#[test]
fn extract_code_block_content_range_closing_fence_indented_too_far_not_closed() {
    let input = "```rust\ncode\n    ```";
    assert_eq!(extract_code_block_content_range(input), 8..20);
}

#[test]
fn extract_code_block_content_range_trims_trailing_newlines() {
    let input = "```\ncode\n```\n\n";
    assert_eq!(extract_code_block_content_range(input), 4..9);
}

#[test]
fn extract_code_block_content_range_trailing_spaces_on_close_allowed() {
    let input = "```\ncode\n```   ";
    assert_eq!(extract_code_block_content_range(input), 4..9);
}

#[test]
fn extract_code_block_content_range_empty_input() {
    assert_eq!(extract_code_block_content_range(""), 0..0);
}

macro_rules! html_heading_case {
    ($name:ident, $html:literal, $level:expr, $text:literal) => {
        #[test]
        fn $name() {
            let elements = html_block($html);
            assert_eq!(elements.len(), 1);
            let ParsedHtmlElement::Heading(heading) = &elements[0] else {
                panic!("expected heading");
            };
            assert_eq!(heading.level, $level);
            let HtmlParagraphChunk::Text(text) = &heading.contents[0] else {
                panic!("expected heading text");
            };
            assert_eq!(text.contents.as_ref(), $text);
        }
    };
}

html_heading_case!(html_h1, "<h1>Title</h1>", HeadingLevel::H1, "Title");
html_heading_case!(html_h2, "<h2>Title</h2>", HeadingLevel::H2, "Title");
html_heading_case!(html_h3, "<h3>Title</h3>", HeadingLevel::H3, "Title");
html_heading_case!(html_h4, "<h4>Title</h4>", HeadingLevel::H4, "Title");
html_heading_case!(html_h5, "<h5>Title</h5>", HeadingLevel::H5, "Title");
html_heading_case!(html_h6, "<h6>Title</h6>", HeadingLevel::H6, "Title");

#[test]
fn html_paragraph_is_extracted() {
    let elements = html_block("<p>Hello</p>");
    assert_eq!(elements.len(), 1);
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert_eq!(text.contents.as_ref(), "Hello");
}

#[test]
fn html_empty_paragraph_is_skipped() {
    assert!(html_block("<p></p>").is_empty());
}

#[test]
fn html_empty_heading_is_skipped() {
    assert!(html_block("<h1></h1>").is_empty());
}

#[test]
fn html_strong_marked_bold() {
    let elements = html_block("<p>a<strong>b</strong></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert_eq!(text.contents.as_ref(), "ab");
    assert!(
        text.highlights
            .iter()
            .any(|(range, style)| { range == &(1..2) && style.weight == FontWeight::BOLD })
    );
}

#[test]
fn html_b_tag_marked_bold() {
    let elements = html_block("<p>a<b>b</b></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight::BOLD)
    );
}

#[test]
fn html_i_tag_marked_italic() {
    let elements = html_block("<p><i>it</i></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.italic));
}

#[test]
fn html_em_tag_marked_oblique() {
    let elements = html_block("<p><em>em</em></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.oblique));
}

#[test]
fn html_del_tag_marked_strikethrough() {
    let elements = html_block("<p><del>gone</del></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.strikethrough));
}

#[test]
fn html_ins_tag_marked_underline() {
    let elements = html_block("<p><ins>new</ins></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.underline));
}

#[test]
fn html_anchor_records_link_and_style() {
    let elements = html_block("<p>go <a href=\"https://example.com\">here</a></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert_eq!(text.contents.as_ref(), "go here");
    assert_eq!(
        text.links,
        vec![(3..7, SharedString::from("https://example.com"))]
    );
    assert!(text.highlights.iter().any(|(_, style)| style.link));
}

#[test]
fn html_anchor_without_href_keeps_text() {
    let elements = html_block("<p><a>text</a></p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert_eq!(text.contents.as_ref(), "text");
    assert!(text.links.is_empty());
}

#[test]
fn html_style_font_weight_bold() {
    let elements = html_block("<p style=\"font-weight: bold\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight::BOLD)
    );
}

#[test]
fn html_style_font_weight_numeric() {
    let elements = html_block("<p style=\"font-weight: 600\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight(600.))
    );
}

#[test]
fn html_style_font_weight_lighter_maps_to_thin() {
    let elements = html_block("<p style=\"font-weight: lighter\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight::THIN)
    );
}

#[test]
fn html_style_font_style_italic() {
    let elements = html_block("<p style=\"font-style: italic\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.italic));
}

#[test]
fn html_style_font_style_oblique() {
    let elements = html_block("<p style=\"font-style: oblique\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.oblique));
}

#[test]
fn html_style_text_decoration_underline() {
    let elements = html_block("<p style=\"text-decoration: underline\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.underline));
}

#[test]
fn html_style_text_decoration_line_through() {
    let elements = html_block("<p style=\"text-decoration: line-through\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.iter().any(|(_, style)| style.strikethrough));
}

#[test]
fn html_style_unknown_values_are_ignored() {
    let elements = html_block("<p style=\"font-style: normal; font-weight: normal\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(text.highlights.is_empty());
}

#[test]
fn html_style_is_case_insensitive() {
    let elements = html_block("<p style=\"FONT-WEIGHT: BOLD\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight::BOLD)
    );
}

#[test]
fn html_align_attribute_left() {
    let elements = html_block("<p align=\"left\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.text_align, Some(TextAlign::Left));
}

#[test]
fn html_align_attribute_right() {
    let elements = html_block("<p align=\"right\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.text_align, Some(TextAlign::Right));
}

#[test]
fn html_align_attribute_center_on_heading() {
    let elements = html_block("<h2 align=\"center\">x</h2>");
    let ParsedHtmlElement::Heading(heading) = &elements[0] else {
        panic!("expected heading");
    };
    assert_eq!(heading.text_align, Some(TextAlign::Center));
}

#[test]
fn html_align_unknown_value_is_ignored() {
    let elements = html_block("<p align=\"justify\">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.text_align, None);
}

#[test]
fn html_style_text_align_overrides_attribute() {
    let elements = html_block("<h1 align=\"left\" style=\"text-align: right\">x</h1>");
    let ParsedHtmlElement::Heading(heading) = &elements[0] else {
        panic!("expected heading");
    };
    assert_eq!(heading.text_align, Some(TextAlign::Right));
}

#[test]
fn html_ordered_list_items_have_ordered_types() {
    let elements = html_block("<ol><li>one</li><li>two</li></ol>");
    let ParsedHtmlElement::List(list) = &elements[0] else {
        panic!("expected list");
    };
    assert!(list.ordered);
    assert_eq!(list.depth, 1);
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.items[0].item_type, ParsedHtmlListItemType::Ordered(1));
    assert_eq!(list.items[1].item_type, ParsedHtmlListItemType::Ordered(2));
}

#[test]
fn html_unordered_list_items_are_unordered() {
    let elements = html_block("<ul><li>one</li></ul>");
    let ParsedHtmlElement::List(list) = &elements[0] else {
        panic!("expected list");
    };
    assert!(!list.ordered);
    assert_eq!(list.items[0].item_type, ParsedHtmlListItemType::Unordered);
}

#[test]
fn html_empty_list_is_skipped() {
    assert!(html_block("<ul></ul>").is_empty());
}

#[test]
fn html_list_ignores_non_list_item_children() {
    let elements = html_block("<ul><span>text</span><li>item</li></ul>");
    let ParsedHtmlElement::List(list) = &elements[0] else {
        panic!("expected list");
    };
    assert_eq!(list.items.len(), 1);
}

#[test]
fn html_nested_list_depth_increments() {
    let elements = html_block("<ul><li>a<ul><li>b</li></ul></li></ul>");
    let ParsedHtmlElement::List(list) = &elements[0] else {
        panic!("expected list");
    };
    let ParsedHtmlElement::List(nested) = &list.items[0].content[1] else {
        panic!("expected nested list");
    };
    assert_eq!(nested.depth, 2);
}

#[test]
fn html_blockquote_contains_child_paragraph() {
    let elements = html_block("<blockquote><p>quoted</p></blockquote>");
    let ParsedHtmlElement::BlockQuote(block_quote) = &elements[0] else {
        panic!("expected blockquote");
    };
    assert_eq!(block_quote.children.len(), 1);
    assert!(matches!(
        block_quote.children[0],
        ParsedHtmlElement::Paragraph(_)
    ));
}

#[test]
fn html_empty_blockquote_is_skipped() {
    assert!(html_block("<blockquote></blockquote>").is_empty());
}

#[test]
fn html_table_header_defaults_to_center_and_body_to_none() {
    let elements = html_block(
        "<table><thead><tr><th>H</th></tr></thead><tbody><tr><td>B</td></tr></tbody></table>",
    );
    let ParsedHtmlElement::Table(table) = &elements[0] else {
        panic!("expected table");
    };
    assert_eq!(table.header.len(), 1);
    assert_eq!(table.body.len(), 1);
    assert_eq!(table.header[0].columns[0].alignment, Alignment::Center);
    assert!(table.header[0].columns[0].is_header);
    assert_eq!(table.body[0].columns[0].alignment, Alignment::None);
    assert!(!table.body[0].columns[0].is_header);
}

#[test]
fn html_table_colspan_and_rowspan_are_parsed() {
    let elements =
        html_block("<table><tbody><tr><td colspan=\"3\" rowspan=\"2\">x</td></tr></tbody></table>");
    let ParsedHtmlElement::Table(table) = &elements[0] else {
        panic!("expected table");
    };
    let column = &table.body[0].columns[0];
    assert_eq!(column.col_span, 3);
    assert_eq!(column.row_span, 2);
}

#[test]
fn html_table_invalid_spans_default_to_one() {
    let elements = html_block(
        "<table><tbody><tr><td colspan=\"0\" rowspan=\"abc\">x</td></tr></tbody></table>",
    );
    let ParsedHtmlElement::Table(table) = &elements[0] else {
        panic!("expected table");
    };
    let column = &table.body[0].columns[0];
    assert_eq!(column.col_span, 1);
    assert_eq!(column.row_span, 1);
}

#[test]
fn html_table_cell_align_attribute() {
    let elements = html_block(
        "<table><tbody><tr><td align=\"right\">x</td><td align=\"left\">y</td></tr></tbody></table>",
    );
    let ParsedHtmlElement::Table(table) = &elements[0] else {
        panic!("expected table");
    };
    assert_eq!(table.body[0].columns[0].alignment, Alignment::Right);
    assert_eq!(table.body[0].columns[1].alignment, Alignment::Left);
}

#[test]
fn html_table_caption_is_extracted() {
    let elements =
        html_block("<table><caption>Title</caption><tbody><tr><td>x</td></tr></tbody></table>");
    let ParsedHtmlElement::Table(table) = &elements[0] else {
        panic!("expected table");
    };
    let caption = table.caption.as_ref().expect("caption");
    let HtmlParagraphChunk::Text(text) = &caption[0] else {
        panic!("expected caption text");
    };
    assert_eq!(text.contents.as_ref(), "Title");
}

#[test]
fn html_table_without_rows_is_skipped() {
    assert!(html_block("<table><caption>Only caption</caption></table>").is_empty());
}

#[test]
fn html_image_extracts_src_alt_width_height() {
    let elements = html_block("<img src=\"pic.png\" alt=\"Picture\" width=\"100\" height=\"50\">");
    let ParsedHtmlElement::Image(image) = &elements[0] else {
        panic!("expected image");
    };
    assert_eq!(image.dest_url.as_ref(), "pic.png");
    assert_eq!(image.alt_text.as_deref(), Some("Picture"));
    assert!(image.width.is_some());
    assert!(image.height.is_some());
}

#[test]
fn html_image_without_src_is_ignored() {
    assert!(html_block("<img alt=\"no source\">").is_empty());
}

#[test]
fn html_image_percentage_dimensions_are_relative() {
    let elements = html_block("<img src=\"a.png\" width=\"50%\" height=\"25%\">");
    let ParsedHtmlElement::Image(image) = &elements[0] else {
        panic!("expected image");
    };
    assert!(image.width.is_some());
    assert!(image.height.is_some());
}

#[test]
fn html_image_dimensions_from_style() {
    let elements = html_block("<img src=\"a.png\" style=\"width: 120px; height: 80px\">");
    let ParsedHtmlElement::Image(image) = &elements[0] else {
        panic!("expected image");
    };
    assert!(image.width.is_some());
    assert!(image.height.is_some());
}

#[test]
fn html_image_invalid_dimensions_are_none() {
    let elements = html_block("<img src=\"a.png\" width=\"wide\" height=\"2rem\">");
    let ParsedHtmlElement::Image(image) = &elements[0] else {
        panic!("expected image");
    };
    assert_eq!(image.width, None);
    assert_eq!(image.height, None);
}

#[test]
fn html_image_inside_paragraph_is_image_chunk() {
    let elements = html_block("<p>Before <img src=\"a.png\" alt=\"A\"> after</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    assert!(
        paragraph
            .contents
            .iter()
            .any(|chunk| matches!(chunk, HtmlParagraphChunk::Image(_)))
    );
}

#[test]
fn html_comments_are_ignored() {
    assert!(html_block("<!-- hidden -->").is_empty());
}

#[test]
fn html_unknown_wrapper_recurses_into_children() {
    let elements = html_block("<div><p>inside</p></div>");
    assert_eq!(elements.len(), 1);
    assert!(matches!(elements[0], ParsedHtmlElement::Paragraph(_)));
}

#[test]
fn html_malformed_still_parses_available_content() {
    let elements = html_block("<p>text");
    assert_eq!(elements.len(), 1);
    assert!(matches!(elements[0], ParsedHtmlElement::Paragraph(_)));
}

#[test]
fn html_style_parsing_trims_and_lowercases_keys() {
    let elements = html_block("<p style=\" Font-Weight : BOLD \">x</p>");
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights
            .iter()
            .any(|(_, style)| style.weight == FontWeight::BOLD)
    );
}

#[test]
fn html_combined_styles_on_span() {
    let elements = html_block(
        "<p style=\"font-weight: bold; font-style: italic; text-decoration: underline\">x</p>",
    );
    let ParsedHtmlElement::Paragraph(paragraph) = &elements[0] else {
        panic!("expected paragraph");
    };
    let HtmlParagraphChunk::Text(text) = &paragraph.contents[0] else {
        panic!("expected text chunk");
    };
    assert!(
        text.highlights.iter().any(|(_, style)| {
            style.weight == FontWeight::BOLD && style.italic && style.underline
        })
    );
}

#[test]
fn html_block_source_range_is_preserved() {
    let source = "<p>Hello</p>";
    let block = parse_html_block(source, 10..10 + source.len()).unwrap();
    assert_eq!(block.source_range, 10..10 + source.len());
}

fn distinct_hsla(h: f32) -> Hsla {
    Hsla {
        h,
        s: 1.,
        l: 0.5,
        a: 1.,
    }
}

#[test]
fn block_quote_kind_colors_default_for_none() {
    let colors = BlockQuoteKindColors {
        note: distinct_hsla(0.1),
        tip: distinct_hsla(0.2),
        important: distinct_hsla(0.3),
        warning: distinct_hsla(0.4),
        caution: distinct_hsla(0.5),
    };
    let default = distinct_hsla(0.9);
    assert_eq!(colors.for_kind(None, default), default);
}

#[test]
fn block_quote_kind_colors_map_each_kind() {
    let colors = BlockQuoteKindColors {
        note: distinct_hsla(0.1),
        tip: distinct_hsla(0.2),
        important: distinct_hsla(0.3),
        warning: distinct_hsla(0.4),
        caution: distinct_hsla(0.5),
    };
    let default = distinct_hsla(0.9);
    assert_eq!(
        colors.for_kind(Some(BlockQuoteKind::Note), default),
        colors.note
    );
    assert_eq!(
        colors.for_kind(Some(BlockQuoteKind::Tip), default),
        colors.tip
    );
    assert_eq!(
        colors.for_kind(Some(BlockQuoteKind::Important), default),
        colors.important
    );
    assert_eq!(
        colors.for_kind(Some(BlockQuoteKind::Warning), default),
        colors.warning
    );
    assert_eq!(
        colors.for_kind(Some(BlockQuoteKind::Caution), default),
        colors.caution
    );
}

#[test]
fn markdown_options_default_is_all_false() {
    let options = MarkdownOptions::default();
    assert!(!options.parse_links_only);
    assert!(!options.parse_html);
    assert!(!options.parse_heading_slugs);
    assert!(!options.render_metadata_blocks);
}

#[test]
fn markdown_style_default_values() {
    let style = MarkdownStyle::default();
    assert!(!style.code_block_overflow_x_scroll);
    assert!(!style.prevent_mouse_interaction);
    assert!(!style.soft_break_as_hard_break);
    assert!(style.paragraph_spacing == px(8.));
}

#[gpui::test]
fn markdown_style_themed_preview_differs_from_editor(cx: &mut gpui::TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    cx.update(|cx| {
        if !cx.has_global::<settings::SettingsStore>() {
            settings::init(cx);
        }
        if !cx.has_global::<theme::GlobalTheme>() {
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        }
    });
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    let (preview, editor) = cx.update(|window, cx| {
        (
            MarkdownStyle::themed(MarkdownFont::Preview, window, cx),
            MarkdownStyle::themed(MarkdownFont::Editor, window, cx),
        )
    });
    assert!(preview.heading_level_styles.is_some());
    assert!(editor.heading_level_styles.is_none());
    assert_eq!(preview.paragraph_spacing, px(16.));
    assert_eq!(preview.list_spacing, px(12.));
}
