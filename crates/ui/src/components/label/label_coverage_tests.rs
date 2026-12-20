use super::parse_backtick_spans;

#[test]
fn backtick_parse_plain_text_returns_none() {
    assert_eq!(parse_backtick_spans("plain text"), None);
}

#[test]
fn backtick_parse_empty_string_returns_none() {
    assert_eq!(parse_backtick_spans(""), None);
}

#[test]
fn backtick_parse_unmatched_leading_returns_none() {
    assert_eq!(parse_backtick_spans("`unmatched"), None);
}

#[test]
fn backtick_parse_unmatched_trailing_returns_none() {
    assert_eq!(parse_backtick_spans("trailing `"), None);
}

#[test]
fn backtick_parse_unmatched_single_middle_returns_none() {
    assert_eq!(parse_backtick_spans("a ` b c"), None);
}

#[test]
fn backtick_parse_span_at_start() {
    let (text, ranges) = parse_backtick_spans("`code` tail").unwrap();
    assert_eq!(text.as_ref(), "code tail");
    assert_eq!(ranges, vec![0..4]);
}

#[test]
fn backtick_parse_span_at_end() {
    let (text, ranges) = parse_backtick_spans("head `code`").unwrap();
    assert_eq!(text.as_ref(), "head code");
    assert_eq!(ranges, vec![5..9]);
}

#[test]
fn backtick_parse_span_only() {
    let (text, ranges) = parse_backtick_spans("`code`").unwrap();
    assert_eq!(text.as_ref(), "code");
    assert_eq!(ranges, vec![0..4]);
}

#[test]
fn backtick_parse_multiple_spans() {
    let (text, ranges) = parse_backtick_spans("one `a` two `bc` three").unwrap();
    assert_eq!(text.as_ref(), "one a two bc three");
    assert_eq!(ranges, vec![4..5, 10..12]);
}

#[test]
fn backtick_parse_adjacent_spans() {
    let (text, ranges) = parse_backtick_spans("`a``b`").unwrap();
    assert_eq!(text.as_ref(), "ab");
    assert_eq!(ranges, vec![0..1, 1..2]);
}

#[test]
fn backtick_parse_empty_span_at_start() {
    let (text, ranges) = parse_backtick_spans("`` rest").unwrap();
    assert_eq!(text.as_ref(), " rest");
    assert_eq!(ranges, vec![0..0]);
}

#[test]
fn backtick_parse_two_empty_spans() {
    let (text, ranges) = parse_backtick_spans("````").unwrap();
    assert_eq!(text.as_ref(), "");
    assert_eq!(ranges, vec![0..0, 0..0]);
}

#[test]
fn backtick_parse_trailing_unmatched_after_pair() {
    let (text, ranges) = parse_backtick_spans("`a` `b` `c").unwrap();
    assert_eq!(text.as_ref(), "a b c");
    assert_eq!(ranges, vec![0..1, 2..3]);
}

#[test]
fn backtick_parse_three_spans() {
    let (text, ranges) = parse_backtick_spans("`a` `b` `c`").unwrap();
    assert_eq!(text.as_ref(), "a b c");
    assert_eq!(ranges, vec![0..1, 2..3, 4..5]);
}

#[test]
fn backtick_parse_span_with_spaces_and_punctuation() {
    let (text, ranges) = parse_backtick_spans("call `fn main() {}` now").unwrap();
    assert_eq!(text.as_ref(), "call fn main() {} now");
    assert_eq!(ranges, vec![5..17]);
}

#[test]
fn backtick_parse_preserves_newlines_inside_span() {
    let (text, ranges) = parse_backtick_spans("a `line\nbreak` b").unwrap();
    assert_eq!(text.as_ref(), "a line\nbreak b");
    assert_eq!(ranges, vec![2..12]);
}

#[test]
fn backtick_parse_byte_offsets_after_two_byte_character() {
    let (text, ranges) = parse_backtick_spans("é`ü`").unwrap();
    assert_eq!(text.as_ref(), "éü");
    assert_eq!(ranges, vec![2..4]);
}

#[test]
fn backtick_parse_byte_offsets_after_four_byte_character() {
    let (text, ranges) = parse_backtick_spans("🚀`x`").unwrap();
    assert_eq!(text.as_ref(), "🚀x");
    assert_eq!(ranges, vec![4..5]);
}

#[test]
fn backtick_parse_only_backticks_pair() {
    let (text, ranges) = parse_backtick_spans("``").unwrap();
    assert_eq!(text.as_ref(), "");
    assert_eq!(ranges, vec![0..0]);
}

#[test]
fn backtick_parse_triple_backtick_forms_empty_span() {
    let (text, ranges) = parse_backtick_spans("```").unwrap();
    assert_eq!(text.as_ref(), "");
    assert_eq!(ranges, vec![0..0]);
}

#[test]
fn backtick_parse_span_containing_other_punctuation() {
    let (text, ranges) = parse_backtick_spans("use `std::io::Result<T>`").unwrap();
    assert_eq!(text.as_ref(), "use std::io::Result<T>");
    assert_eq!(ranges, vec![4..22]);
}
