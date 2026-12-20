use super::{surrounding_filename_in_text, url_token_bounds};

fn url_bounds(text: &str, offset: usize) -> Option<(usize, usize)> {
    assert!(text.is_char_boundary(offset));
    url_token_bounds(
        offset,
        text[..offset].chars().rev(),
        text[offset..].chars(),
    )
}

fn filename(
    text: &str,
    offset: usize,
) -> Option<(usize, usize, String)> {
    assert!(text.is_char_boundary(offset));
    surrounding_filename_in_text(
        offset,
        text[..offset].chars().rev(),
        text[offset..].chars(),
    )
}

#[test]
fn url_bounds_extracts_whitespace_delimited_url() {
    let text = "see https://example.com/path next";
    let offset = text.find("example").unwrap();
    let (start, end) = url_bounds(text, offset).unwrap();
    assert_eq!(&text[start..end], "https://example.com/path");
}

#[test]
fn url_bounds_extracts_url_at_buffer_start() {
    let text = "https://example.com";
    let offset = text.find("example").unwrap();
    let (start, end) = url_bounds(text, offset).unwrap();
    assert_eq!((start, end), (0, text.len()));
}

#[test]
fn url_bounds_extracts_url_at_buffer_end() {
    let text = "go to https://example.com";
    let offset = text.find("example").unwrap();
    let (start, end) = url_bounds(text, offset).unwrap();
    assert_eq!(&text[start..end], "https://example.com");
}

#[test]
fn url_bounds_handles_offset_at_url_start() {
    let text = "go https://example.com now";
    let offset = text.find("https").unwrap();
    let (start, end) = url_bounds(text, offset).unwrap();
    assert_eq!((start, end), (offset, offset + "https://example.com".len()));
}

#[test]
fn url_bounds_handles_offset_after_url() {
    let text = "go https://example.com now";
    let end = text.find("https://example.com").unwrap() + "https://example.com".len();
    let (start, token_end) = url_bounds(text, end).unwrap();
    assert_eq!((start, token_end), (3, end));
}

#[test]
fn url_bounds_accepts_multibyte_token_below_limit() {
    let token = "é".repeat(100);
    let text = format!(" {token} ");
    let offset = 1 + token.len();
    let (start, end) = url_bounds(text.as_str(), offset).unwrap();
    assert_eq!((start, end), (1, 1 + token.len()));
}

#[test]
fn url_bounds_accepts_multibyte_token_at_buffer_end() {
    let token = "é".repeat(100);
    let (start, end) = url_bounds(token.as_str(), token.len()).unwrap();
    assert_eq!((start, end), (0, token.len()));
}

#[test]
fn url_bounds_rejects_multibyte_token_exceeding_byte_limit_without_panicking() {
    let token = "é".repeat(2048);
    assert!(url_bounds(token.as_str(), token.len()).is_none());
}

#[test]
fn url_bounds_rejects_long_ascii_token() {
    let token = "a".repeat(3000);
    let offset = 1500;
    assert!(url_bounds(token.as_str(), offset).is_none());
}

#[test]
fn url_bounds_accepts_longest_ascii_token_below_limit() {
    let token = "a".repeat(2047);
    let (start, end) = url_bounds(token.as_str(), token.len()).unwrap();
    assert_eq!((start, end), (0, 2047));
}

#[test]
fn url_bounds_rejects_ascii_token_at_limit() {
    let token = "a".repeat(2048);
    assert!(url_bounds(token.as_str(), token.len()).is_none());
}

#[test]
fn url_bounds_stops_at_unicode_whitespace() {
    let text = "https://a.test\u{2003}https://b.test";
    let offset = text.find("https://b.test").unwrap() + 4;
    let (start, end) = url_bounds(text, offset).unwrap();
    assert_eq!(&text[start..end], "https://b.test");
}

#[test]
fn filename_preserves_apostrophe_in_unquoted_token_at_end() {
    let text = "don't.rs";
    let (start, end, filename) = filename(text, text.len()).unwrap();
    assert_eq!((start, end), (0, text.len()));
    assert_eq!(filename, "don't.rs");
}

#[test]
fn filename_preserves_apostrophe_in_middle_of_token() {
    let text = "open don't.rs now";
    let offset = text.find("don").unwrap() + 3;
    let (start, end, filename) = filename(text, offset).unwrap();
    assert_eq!(&text[start..end], "don't.rs");
    assert_eq!(filename, "don't.rs");
}

#[test]
fn filename_preserves_apostrophe_when_cursor_before_it() {
    let text = "don't.rs";
    let offset = text.find('\'').unwrap();
    let (start, end, filename) = filename(text, offset).unwrap();
    assert_eq!(&text[start..end], "don't.rs");
    assert_eq!(filename, "don't.rs");
}

#[test]
fn filename_preserves_apostrophe_inside_double_quotes() {
    let text = "\"don't.rs\"";
    let offset = text.find('t').unwrap();
    let (start, end, filename) = filename(text, offset).unwrap();
    assert_eq!(&text[start..end], "don't.rs");
    assert_eq!(filename, "don't.rs");
}

#[test]
fn filename_strips_matching_quotes() {
    for text in ["\"file.txt\"", "'file.txt'"] {
        let offset = text.find("file").unwrap() + 2;
        let (start, end, filename) = filename(text, offset).unwrap();
        assert_eq!(&text[start..end], "file.txt");
        assert_eq!(filename, "file.txt");
    }
}

#[test]
fn filename_preserves_spaces_after_backslash_escape() {
    let text = "open fi\\ le.txt now";
    let offset = text.find("le").unwrap();
    let (start, end, filename) = filename(text, offset).unwrap();
    assert_eq!(&text[start..end], "fi\\ le.txt");
    assert_eq!(filename, "fi le.txt");
}

#[test]
fn filename_accepts_multibyte_token_below_byte_limit() {
    let token = "é".repeat(100);
    let (start, end, filename) = filename(token.as_str(), token.len()).unwrap();
    assert_eq!((start, end), (0, token.len()));
    assert_eq!(filename, token);
}

#[test]
fn filename_rejects_multibyte_token_exceeding_byte_limit_without_panicking() {
    let token = "é".repeat(2048);
    assert!(filename(token.as_str(), token.len()).is_none());
}

#[test]
fn filename_accepts_longest_ascii_token_below_limit() {
    let token = "a".repeat(2047);
    let (start, end, filename) = filename(token.as_str(), token.len()).unwrap();
    assert_eq!((start, end), (0, 2047));
    assert_eq!(filename, token);
}

#[test]
fn filename_rejects_ascii_token_at_limit() {
    let token = "a".repeat(2048);
    assert!(filename(token.as_str(), token.len()).is_none());
}

#[test]
fn filename_returns_none_for_empty_quoted_token() {
    assert!(filename("\"\"", 1).is_none());
}

#[test]
fn filename_returns_none_for_whitespace_only() {
    assert!(filename("   ", 1).is_none());
}

#[test]
fn filename_keeps_backticks_and_parentheses() {
    for (text, expected) in [("`file.txt`", "`file.txt`"), ("(file.txt)", "(file.txt)")] {
        let offset = text.find("file").unwrap();
        let (start, end, filename) = filename(text, offset).unwrap();
        assert_eq!(&text[start..end], expected);
        assert_eq!(filename, expected);
    }
}

#[test]
fn filename_handles_escaped_space_before_cursor() {
    let text = "file\\ name.txt";
    let offset = text.find("name").unwrap();
    let (start, end, filename) = filename(text, offset).unwrap();
    assert_eq!(&text[start..end], "file\\ name.txt");
    assert_eq!(filename, "file name.txt");
}
