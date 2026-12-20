use super::{line_number_from_fragment, parse_file_link};
use std::path::PathBuf;

#[test]
fn line_fragment_parses_ruby_range() {
    assert_eq!(line_number_from_fragment("L12,1-4,4"), Some(12));
}

#[test]
fn line_fragment_parses_single_line() {
    assert_eq!(line_number_from_fragment("L1"), Some(1));
}

#[test]
fn line_fragment_skips_non_digit_prefix() {
    assert_eq!(line_number_from_fragment("#line42"), Some(42));
}

#[test]
fn line_fragment_stops_at_trailing_non_digit() {
    assert_eq!(line_number_from_fragment("12:7"), Some(12));
}

#[test]
fn line_fragment_ignores_leading_zeroes() {
    assert_eq!(line_number_from_fragment("L0001"), Some(1));
    assert_eq!(line_number_from_fragment("L0012"), Some(12));
}

#[test]
fn line_fragment_rejects_zero_line() {
    assert_eq!(line_number_from_fragment("L0"), None);
    assert_eq!(line_number_from_fragment("L000"), None);
}

#[test]
fn line_fragment_rejects_empty_and_non_digit_fragment() {
    assert_eq!(line_number_from_fragment(""), None);
    assert_eq!(line_number_from_fragment("L"), None);
    assert_eq!(line_number_from_fragment("section-name"), None);
}

#[test]
fn line_fragment_accepts_u32_maximum() {
    assert_eq!(line_number_from_fragment("L4294967295"), Some(u32::MAX));
}

#[test]
fn line_fragment_accepts_u32_maximum_before_suffix() {
    assert_eq!(line_number_from_fragment("4294967295,1"), Some(u32::MAX));
}

#[test]
fn line_fragment_rejects_u32_overflow() {
    assert_eq!(line_number_from_fragment("L4294967296"), None);
    assert_eq!(line_number_from_fragment("99999999999999999999"), None);
}

#[test]
fn parse_file_link_decodes_path_and_keeps_fragment() {
    let (path, fragment) = parse_file_link("file:///tmp/a%20b.rs#L10").unwrap();
    assert_eq!(path, PathBuf::from("/tmp/a b.rs"));
    assert_eq!(fragment.as_deref(), Some("L10"));
}

#[test]
fn parse_file_link_decodes_unicode_path() {
    let (path, fragment) = parse_file_link("file:///tmp/%E5%B8%B8.rs").unwrap();
    assert_eq!(path, PathBuf::from("/tmp/常.rs"));
    assert_eq!(fragment, None);
}

#[test]
fn parse_file_link_returns_none_without_fragment() {
    let (path, fragment) = parse_file_link("file:///tmp/plain.rs").unwrap();
    assert_eq!(path, PathBuf::from("/tmp/plain.rs"));
    assert_eq!(fragment, None);
}

#[test]
fn parse_file_link_rejects_non_file_scheme() {
    assert!(parse_file_link("https://example.com/file.rs").is_none());
    assert!(parse_file_link("not a url").is_none());
}
