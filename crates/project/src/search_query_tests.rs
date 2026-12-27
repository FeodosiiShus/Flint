#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1933 lines")
)]
use std::{
    io::{Cursor, ErrorKind},
    ops::Range,
};

use client::proto;
use fs::FakeFs;
use gpui::TestAppContext;
use language::Buffer;
use serde_json::json;
use settings::SettingsStore;
use text::Rope;
use util::{
    path,
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};

use crate::{
    Project,
    search::{CLEARED_BLOCKS, DetectBuffers, MatchPositionHint, SearchQuery, SearchResult},
    search_history::{QueryInsertionBehavior, SearchHistory, SearchHistoryCursor},
};

fn empty_matcher() -> PathMatcher {
    PathMatcher::default()
}

fn text(
    pattern: &str,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
) -> SearchQuery {
    SearchQuery::text(
        pattern,
        whole_word,
        case_sensitive,
        include_ignored,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn regex(
    pattern: &str,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
    one_match_per_line: bool,
) -> SearchQuery {
    SearchQuery::regex(
        pattern,
        whole_word,
        case_sensitive,
        include_ignored,
        one_match_per_line,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn escaped(pattern: &str, whole_word: bool, case_sensitive: bool) -> SearchQuery {
    SearchQuery::escaped_regex(
        pattern,
        whole_word,
        case_sensitive,
        false,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn matcher(sources: &[&str]) -> PathMatcher {
    if sources.is_empty() {
        PathMatcher::default()
    } else {
        PathMatcher::new(sources.to_vec(), PathStyle::Unix).unwrap()
    }
}

fn match_query(include: &[&str], exclude: &[&str], match_full_paths: bool) -> SearchQuery {
    SearchQuery::text(
        "query",
        false,
        false,
        false,
        matcher(include),
        matcher(exclude),
        match_full_paths,
        None,
    )
    .unwrap()
}

macro_rules! text_metadata_case {
    ($name:ident, $ww:expr, $cs:expr, $ii:expr) => {
        #[test]
        fn $name() {
            let query = text("needle", $ww, $cs, $ii);
            assert_eq!(query.as_str(), "needle");
            assert_eq!(query.whole_word(), $ww);
            assert_eq!(query.case_sensitive(), $cs);
            assert_eq!(query.include_ignored(), $ii);
            assert!(!query.is_regex());
            assert!(!query.is_empty());
            assert_eq!(query.replacement(), None);
            assert!(!query.filters_path());
            assert!(!query.match_full_paths());
            assert!(!query.is_opened_only());
        }
    };
}

text_metadata_case!(text_metadata_000, false, false, false);
text_metadata_case!(text_metadata_001, false, false, true);
text_metadata_case!(text_metadata_010, false, true, false);
text_metadata_case!(text_metadata_011, false, true, true);
text_metadata_case!(text_metadata_100, true, false, false);
text_metadata_case!(text_metadata_101, true, false, true);
text_metadata_case!(text_metadata_110, true, true, false);
text_metadata_case!(text_metadata_111, true, true, true);

#[test]
fn text_empty_query_is_empty() {
    let query = text("", false, false, false);
    assert!(query.is_empty());
    assert_eq!(query.as_str(), "");
    assert!(!query.is_regex());
    assert_eq!(query.search_str("anything"), Vec::<Range<usize>>::new());
}

#[test]
fn text_query_normalizes_crlf_in_pattern() {
    let query = text("line1\r\nline2", false, true, false);
    assert_eq!(query.as_str(), "line1\nline2");
    assert_eq!(query.search_str("line1\nline2"), vec![0..11]);
}

#[test]
fn escaped_regex_normalizes_crlf_in_pattern() {
    let query = escaped("line1\r\nline2", false, true);
    assert_eq!(query.as_str(), "line1\nline2");
    assert!(query.is_regex());
    assert_eq!(query.search_str("line1\nline2"), vec![0..11]);
}

#[test]
fn unicode_case_insensitive_falls_back_to_regex() {
    let query = text("café", false, false, false);
    assert!(query.is_regex());
    assert_eq!(query.as_str(), "café");
    assert!(!query.case_sensitive());
    assert_eq!(query.search_str("CAFÉ café"), vec![0..5, 6..11]);
}

#[test]
fn unicode_case_sensitive_stays_text_query() {
    let query = text("café", false, true, false);
    assert!(!query.is_regex());
    assert_eq!(query.as_str(), "café");
    assert_eq!(query.search_str("CAFÉ café"), vec![6..11]);
}

#[test]
fn ascii_case_insensitive_stays_text_query() {
    let query = text("CafE", false, false, false);
    assert!(!query.is_regex());
    assert_eq!(query.search_str("cafe CAFE"), vec![0..4, 5..9]);
}

#[test]
fn escaped_regex_matches_metacharacters_literally() {
    let query = escaped("a.b*", false, true);
    assert!(query.is_regex());
    assert_eq!(query.as_str(), "a.b*");
    assert!(!query.replacement_requires_context());
    assert_eq!(query.search_str("a.b* axb"), vec![0..4]);
}

#[test]
fn escaped_regex_handles_case_insensitive_unicode() {
    let query = escaped("café", false, false);
    assert_eq!(query.search_str("CAFÉ café"), vec![0..5, 6..11]);
}

#[test]
fn escaped_regex_honors_whole_word() {
    let query = escaped("foo", true, true);
    assert_eq!(
        query.search_str("foo foobar barfoo foo"),
        vec![0..3, 18..21]
    );
}

#[test]
fn regex_constructor_rejects_unclosed_group() {
    let result = SearchQuery::regex(
        "(",
        false,
        false,
        false,
        false,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    );
    assert!(result.is_err());
}

#[test]
fn regex_constructor_rejects_unclosed_character_class() {
    let result = SearchQuery::regex(
        "[abc",
        false,
        false,
        false,
        false,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    );
    assert!(result.is_err());
}

#[test]
fn regex_constructor_rejects_trailing_backslash() {
    let result = SearchQuery::regex(
        "a\\",
        false,
        false,
        false,
        false,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    );
    assert!(result.is_err());
}

macro_rules! text_search_case {
    ($name:ident, $pattern:expr, $text:expr, $cs:expr, $ww:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = text($pattern, $ww, $cs, false);
            let expected: Vec<Range<usize>> = $expected;
            assert_eq!(query.search_str($text), expected);
        }
    };
}

text_search_case!(
    text_match_two_words,
    "foo",
    "foo foo",
    false,
    false,
    vec![0..3, 4..7]
);
text_search_case!(
    text_match_adjacent,
    "ab",
    "abab",
    false,
    false,
    vec![0..2, 2..4]
);
text_search_case!(text_no_match, "foo", "bar", false, false, vec![]);
text_search_case!(text_empty_pattern_no_match, "", "abc", false, false, vec![]);
text_search_case!(
    text_ci_lower_pattern,
    "foo",
    "FOO foo",
    false,
    false,
    vec![0..3, 4..7]
);
text_search_case!(text_cs_mismatch, "foo", "FOO", true, false, vec![]);
text_search_case!(text_cs_exact, "Foo", "foo Foo", true, false, vec![4..7]);
text_search_case!(text_ww_start, "foo", "foo bar", false, true, vec![0..3]);
text_search_case!(text_ww_rejects_suffix, "foo", "foobar", false, true, vec![]);
text_search_case!(text_ww_rejects_prefix, "foo", "barfoo", false, true, vec![]);
text_search_case!(
    text_ww_rejects_underscore_prefix,
    "foo",
    "_foo",
    false,
    true,
    vec![]
);
text_search_case!(
    text_ww_rejects_underscore_suffix,
    "foo",
    "foo_bar",
    false,
    true,
    vec![]
);
text_search_case!(
    text_ww_allows_hyphen,
    "foo",
    "foo-bar",
    false,
    true,
    vec![0..3]
);
text_search_case!(
    text_ww_allows_parentheses,
    "foo",
    "(foo)",
    false,
    true,
    vec![1..4]
);
text_search_case!(
    text_ww_multiple,
    "foo",
    "foo.bar foo",
    false,
    true,
    vec![0..3, 8..11]
);
text_search_case!(
    text_adjacent_repeats,
    "aa",
    "aaaa",
    false,
    false,
    vec![0..2, 2..4]
);
text_search_case!(text_adjacent_repeats_ww, "aa", "aaaa", false, true, vec![]);
text_search_case!(
    text_banana_all,
    "a",
    "banana",
    true,
    false,
    vec![1..2, 3..4, 5..6]
);
text_search_case!(text_banana_whole, "a", "banana", true, true, vec![]);
text_search_case!(
    text_standalone_letters,
    "a",
    "a b a",
    true,
    true,
    vec![0..1, 4..5]
);
text_search_case!(
    text_unicode_exact,
    "é",
    "é café",
    true,
    false,
    vec![0..2, 6..8]
);
text_search_case!(
    text_ascii_around_unicode,
    "foo",
    "foo café foo",
    false,
    false,
    vec![0..3, 10..13]
);
text_search_case!(
    text_lines,
    "line",
    "line1\nline2",
    true,
    false,
    vec![0..4, 6..10]
);
text_search_case!(text_literal_dot, "a.b", "a.b axb", true, false, vec![0..3]);
text_search_case!(text_literal_plus, "a+b", "a+b aab", true, false, vec![0..3]);
text_search_case!(
    text_newline_literal,
    "a\nb",
    "x a\nb y",
    true,
    false,
    vec![2..5]
);
text_search_case!(
    text_ww_punctuation,
    "foo",
    "foo, foo!",
    false,
    true,
    vec![0..3, 5..8]
);
text_search_case!(
    text_ww_unicode,
    "café",
    "café café",
    true,
    true,
    vec![0..5, 6..11]
);

macro_rules! regex_search_case {
    ($name:ident, $pattern:expr, $text:expr, $cs:expr, $ww:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = regex($pattern, $ww, $cs, false, false);
            let expected: Vec<Range<usize>> = $expected;
            assert_eq!(query.search_str($text), expected);
        }
    };
}

regex_search_case!(
    regex_digits,
    "\\d+",
    "a12b345",
    true,
    false,
    vec![1..3, 4..7]
);
regex_search_case!(
    regex_anchor_start,
    "^foo",
    "foo\nfoo\nbar",
    true,
    false,
    vec![0..3, 4..7]
);
regex_search_case!(
    regex_anchor_end,
    "foo$",
    "foo\nfoo\nbar",
    true,
    false,
    vec![0..3, 4..7]
);
regex_search_case!(
    regex_alternation,
    "foo|bar",
    "foo bar baz",
    true,
    false,
    vec![0..3, 4..7]
);
regex_search_case!(
    regex_char_class,
    "[a-z]+",
    "abc123def",
    true,
    false,
    vec![0..3, 6..9]
);
regex_search_case!(
    regex_inline_case_flag,
    "(?i)foo",
    "FOO foo",
    true,
    false,
    vec![0..3, 4..7]
);
regex_search_case!(
    regex_ci_default,
    "foo",
    "FOO foo",
    false,
    false,
    vec![0..3, 4..7]
);
regex_search_case!(regex_cs_default, "foo", "FOO foo", true, false, vec![4..7]);
regex_search_case!(
    regex_word_boundary,
    "\\bfoo\\b",
    "foo foobar foo",
    true,
    false,
    vec![0..3, 11..14]
);
regex_search_case!(
    regex_dot_not_newline,
    "a.c",
    "abc a\nc axc",
    true,
    false,
    vec![0..3, 8..11]
);
regex_search_case!(
    regex_unicode_quantifier,
    "é+",
    "éé aé",
    true,
    false,
    vec![0..4, 6..8]
);
regex_search_case!(
    regex_counted_quantifier,
    "a{2,3}",
    "a aa aaa aaaa",
    true,
    false,
    vec![2..4, 5..8, 9..12]
);
regex_search_case!(
    regex_group_repeat,
    "(ab)+",
    "ab abab x",
    true,
    false,
    vec![0..2, 3..7]
);
regex_search_case!(
    regex_backreference,
    "(\\w+)\\s+\\1",
    "hello hello world world",
    true,
    false,
    vec![0..11, 12..23]
);
regex_search_case!(
    regex_whole_word_flag,
    "foo",
    "foo foobar barfoo (foo)",
    true,
    true,
    vec![0..3, 19..22]
);

macro_rules! case_modifier_case {
    ($name:ident, $pattern:expr, $initial_cs:expr, $expected_cs:expr, $text:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = regex($pattern, false, $initial_cs, false, false);
            assert_eq!(query.case_sensitive(), $expected_cs);
            assert_eq!(query.as_str(), $pattern);
            let expected: Vec<Range<usize>> = $expected;
            assert_eq!(query.search_str($text), expected);
        }
    };
}

case_modifier_case!(
    case_modifier_upper_sets_sensitive,
    "test\\C",
    false,
    true,
    "test TEST",
    vec![0..4]
);
case_modifier_case!(
    case_modifier_lower_sets_insensitive,
    "test\\c",
    true,
    false,
    "test TEST",
    vec![0..4, 5..9]
);
case_modifier_case!(
    case_modifier_last_wins_sensitive,
    "test\\c\\C",
    false,
    true,
    "test TEST",
    vec![0..4]
);
case_modifier_case!(
    case_modifier_last_wins_insensitive,
    "test\\C\\c",
    true,
    false,
    "test TEST",
    vec![0..4, 5..9]
);
case_modifier_case!(
    case_modifier_middle_sensitive,
    "a\\Cb",
    false,
    true,
    "aB ab",
    vec![3..5]
);
case_modifier_case!(
    case_modifier_middle_insensitive,
    "a\\cb",
    true,
    false,
    "AB ab",
    vec![0..2, 3..5]
);
case_modifier_case!(
    case_modifier_prefix_insensitive,
    "\\cfoo",
    true,
    false,
    "FOO foo",
    vec![0..3, 4..7]
);
case_modifier_case!(
    case_modifier_prefix_sensitive,
    "\\Cfoo",
    false,
    true,
    "FOO foo",
    vec![4..7]
);
case_modifier_case!(
    case_modifier_chained_sensitive,
    "a\\cb\\Cc",
    false,
    true,
    "ABC abc",
    vec![4..7]
);
case_modifier_case!(
    case_modifier_chained_insensitive,
    "a\\Cb\\cc",
    false,
    false,
    "ABC abc",
    vec![0..3, 4..7]
);
case_modifier_case!(
    case_modifier_unicode_sensitive,
    "é\\C",
    false,
    true,
    "é É",
    vec![0..2]
);

#[test]
fn case_modifier_ignores_escaped_backslash_before_c() {
    let query = regex("tests\\\\C", false, false, false, false);
    assert!(!query.case_sensitive());
    assert_eq!(query.as_str(), "tests\\\\C");
}

#[test]
fn case_modifier_does_not_change_stored_query_string() {
    let query = regex("foo\\Cbar", false, false, false, false);
    assert_eq!(query.as_str(), "foo\\Cbar");
    assert!(query.case_sensitive());
    assert_eq!(query.search_str("foobar FOOBAR"), vec![0..6]);
}

macro_rules! match_path_case {
    ($name:ident, $include:expr, $exclude:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = match_query($include, $exclude, false);
            let path = RelPath::from_unix_str($path).unwrap();
            assert_eq!(query.match_path(path), $expected);
        }
    };
}

match_path_case!(match_path_no_filters, &[], &[], "src/main.rs", true);
match_path_case!(
    match_path_include_matches,
    &["src"],
    &[],
    "src/main.rs",
    true
);
match_path_case!(
    match_path_include_mismatch,
    &["src"],
    &[],
    "lib/main.rs",
    false
);
match_path_case!(match_path_include_exact, &["src"], &[], "src", true);
match_path_case!(
    match_path_include_component_boundary,
    &["src"],
    &[],
    "srcfoo/main.rs",
    false
);
match_path_case!(
    match_path_include_deep,
    &["src"],
    &[],
    "src/deep/file.rs",
    true
);
match_path_case!(
    match_path_include_second_source,
    &["src", "tests"],
    &[],
    "tests/unit.rs",
    true
);
match_path_case!(
    match_path_include_multi_mismatch,
    &["src", "tests"],
    &[],
    "lib/unit.rs",
    false
);
match_path_case!(
    match_path_exclude_direct,
    &[],
    &["target"],
    "target/debug/app",
    false
);
match_path_case!(
    match_path_exclude_middle_component,
    &[],
    &["target"],
    "src/target/debug/app",
    false
);
match_path_case!(
    match_path_exclude_middle_component_wins_over_include,
    &["*.rs"],
    &["target"],
    "src/target/debug/app.rs",
    false
);
match_path_case!(
    match_path_exclude_ending_component,
    &[],
    &["target"],
    "src/target",
    false
);
match_path_case!(
    match_path_exclude_unrelated,
    &[],
    &["target"],
    "src/main.rs",
    true
);
match_path_case!(
    match_path_exclude_component_boundary,
    &[],
    &["target"],
    "src/targeted/app",
    true
);
match_path_case!(
    match_path_include_and_exclude_allows,
    &["src"],
    &["src/generated"],
    "src/main.rs",
    true
);
match_path_case!(
    match_path_include_and_exclude_rejects_child,
    &["src"],
    &["src/generated"],
    "src/generated/code.rs",
    false
);
match_path_case!(
    match_path_include_and_exclude_rejects_exact,
    &["src"],
    &["src/generated"],
    "src/generated",
    false
);
match_path_case!(
    match_path_exclude_other_subdir,
    &["src"],
    &["src/generated"],
    "src/main/generated.rs",
    true
);
match_path_case!(
    match_path_exclude_first_source,
    &[],
    &["target", "dist"],
    "target/app",
    false
);
match_path_case!(
    match_path_exclude_second_source,
    &[],
    &["target", "dist"],
    "dist/app",
    false
);
match_path_case!(
    match_path_exclude_multi_unrelated,
    &[],
    &["target", "dist"],
    "src/app",
    true
);

#[test]
fn filters_path_false_for_no_matchers() {
    assert!(!match_query(&[], &[], false).filters_path());
}

#[test]
fn filters_path_false_for_empty_path_matcher() {
    assert!(
        !SearchQuery::text(
            "q",
            false,
            false,
            false,
            PathMatcher::new(Vec::<String>::new(), PathStyle::Unix).unwrap(),
            PathMatcher::new(Vec::<String>::new(), PathStyle::Unix).unwrap(),
            false,
            None
        )
        .unwrap()
        .filters_path()
    );
}

#[test]
fn filters_path_true_for_include_only() {
    assert!(match_query(&["src"], &[], false).filters_path());
}

#[test]
fn filters_path_true_for_exclude_only() {
    assert!(match_query(&[], &["target"], false).filters_path());
}

#[test]
fn filters_path_true_for_both() {
    assert!(match_query(&["src"], &["target"], false).filters_path());
}

#[test]
fn match_full_paths_flag_is_preserved() {
    assert!(!match_query(&[], &[], false).match_full_paths());
    assert!(match_query(&[], &[], true).match_full_paths());
}

#[test]
fn buffers_are_none_by_default() {
    let query = text("q", false, false, false);
    assert!(query.buffers().is_none());
    assert!(!query.is_opened_only());
}

fn proto_query(
    query: &str,
    is_regex: bool,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
) -> proto::SearchQuery {
    proto::SearchQuery {
        query: query.to_string(),
        regex: is_regex,
        whole_word,
        case_sensitive,
        include_ignored,
        files_to_include: Vec::new(),
        files_to_exclude: Vec::new(),
        match_full_paths: false,
        files_to_include_legacy: String::new(),
        files_to_exclude_legacy: String::new(),
    }
}

#[test]
fn to_proto_serializes_text_query_fields() {
    let query = SearchQuery::text(
        "needle",
        true,
        true,
        true,
        matcher(&["src", "tests"]),
        matcher(&["target"]),
        true,
        None,
    )
    .unwrap();
    let message = query.to_proto();
    assert_eq!(message.query, "needle");
    assert!(!message.regex);
    assert!(message.whole_word);
    assert!(message.case_sensitive);
    assert!(message.include_ignored);
    assert!(message.match_full_paths);
    assert_eq!(
        message.files_to_include,
        vec!["src".to_string(), "tests".to_string()]
    );
    assert_eq!(message.files_to_exclude, vec!["target".to_string()]);
    assert_eq!(message.files_to_include_legacy, "src,tests");
    assert_eq!(message.files_to_exclude_legacy, "target");
}

#[test]
fn to_proto_serializes_regex_query_flags() {
    let query = regex("\\d+", true, true, true, true);
    let message = query.to_proto();
    assert_eq!(message.query, "\\d+");
    assert!(message.regex);
    assert!(message.whole_word);
    assert!(message.case_sensitive);
    assert!(message.include_ignored);
}

#[test]
fn proto_roundtrip_text_query() {
    let original = SearchQuery::text(
        "hello",
        false,
        true,
        false,
        matcher(&["src"]),
        matcher(&["dist"]),
        false,
        None,
    )
    .unwrap();
    let restored = SearchQuery::from_proto(original.to_proto(), PathStyle::Unix).unwrap();
    assert!(!restored.is_regex());
    assert_eq!(restored.as_str(), "hello");
    assert!(restored.case_sensitive());
    assert_eq!(
        restored.files_to_include().sources().collect::<Vec<_>>(),
        vec!["src"]
    );
    assert_eq!(
        restored.files_to_exclude().sources().collect::<Vec<_>>(),
        vec!["dist"]
    );
}

#[test]
fn proto_roundtrip_regex_query() {
    let original = SearchQuery::regex(
        "foo\\d+",
        false,
        false,
        true,
        true,
        matcher(&["src"]),
        matcher(&[]),
        true,
        None,
    )
    .unwrap();
    let restored = SearchQuery::from_proto(original.to_proto(), PathStyle::Unix).unwrap();
    assert!(restored.is_regex());
    assert_eq!(restored.as_str(), "foo\\d+");
    assert!(!restored.case_sensitive());
    assert!(restored.include_ignored());
    assert!(restored.match_full_paths());
}

#[test]
fn from_proto_parses_legacy_comma_separated_includes() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_include_legacy = "a, b,, c ".to_string();
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert_eq!(
        query.files_to_include().sources().collect::<Vec<_>>(),
        vec!["a", "b", "c"]
    );
}

#[test]
fn from_proto_parses_legacy_comma_separated_excludes() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_exclude_legacy = "target, dist".to_string();
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert_eq!(
        query.files_to_exclude().sources().collect::<Vec<_>>(),
        vec!["target", "dist"]
    );
}

#[test]
fn from_proto_prefers_modern_includes_over_legacy() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_include = vec!["modern".to_string()];
    message.files_to_include_legacy = "legacy".to_string();
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert_eq!(
        query.files_to_include().sources().collect::<Vec<_>>(),
        vec!["modern"]
    );
}

#[test]
fn from_proto_prefers_modern_excludes_over_legacy() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_exclude = vec!["modern".to_string()];
    message.files_to_exclude_legacy = "legacy".to_string();
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert_eq!(
        query.files_to_exclude().sources().collect::<Vec<_>>(),
        vec!["modern"]
    );
}

#[test]
fn from_proto_normalizes_text_query_crlf() {
    let message = proto_query("a\r\nb", false, false, false, false);
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert_eq!(query.as_str(), "a\nb");
}

#[test]
fn from_proto_rejects_invalid_include_glob() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_include = vec!["[".to_string()];
    assert!(SearchQuery::from_proto(message, PathStyle::Unix).is_err());
}

#[test]
fn from_proto_rejects_invalid_exclude_glob() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_exclude = vec!["[".to_string()];
    assert!(SearchQuery::from_proto(message, PathStyle::Unix).is_err());
}

#[test]
fn from_proto_empty_query_is_empty() {
    let message = proto_query("", false, false, false, false);
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert!(query.is_empty());
    assert!(!query.filters_path());
}

#[test]
fn from_proto_whitespace_legacy_has_no_filters() {
    let mut message = proto_query("q", false, false, false, false);
    message.files_to_include_legacy = " , , ".to_string();
    let query = SearchQuery::from_proto(message, PathStyle::Unix).unwrap();
    assert!(!query.filters_path());
}

#[test]
fn text_with_replacement_sets_replacement() {
    let query = text("foo", false, true, false).with_replacement("bar".to_string());
    assert_eq!(query.replacement(), Some("bar"));
    assert!(!query.replacement_requires_context());
    assert_eq!(query.as_str(), "foo");
    assert!(!query.is_regex());
}

#[test]
fn regex_with_replacement_sets_replacement() {
    let query = regex("foo", false, true, false, false).with_replacement("$1".to_string());
    assert_eq!(query.replacement(), Some("$1"));
    assert!(query.replacement_requires_context());
    assert_eq!(query.as_str(), "foo");
    assert!(query.is_regex());
}

#[test]
fn escaped_regex_replacement_does_not_require_context() {
    let query = escaped("foo", false, true).with_replacement("bar".to_string());
    assert!(!query.replacement_requires_context());
}

#[test]
fn replacement_for_skips_text_that_is_not_a_match() {
    for query in [
        text("foo", false, true, false),
        escaped("foo", false, true),
        regex("foo", false, true, false, false),
    ] {
        let query = query.with_replacement("X".to_string());
        assert_eq!(query.replacement_for("a foo", 2..5).as_deref(), Some("X"));
        assert_eq!(query.replacement_for("hello world", 6..11), None);
        assert_eq!(query.replacement_for("a food", 2..6), None);
        assert_eq!(query.replacement_for("a foo", 2..2), None);
    }
}

#[test]
fn regex_replacement_without_replacement_returns_none() {
    let query = regex("foo", false, true, false, false);
    assert_eq!(query.replacement_for("foo", 0..3), None);
}

#[test]
fn regex_replacement_expands_numbered_captures() {
    let query =
        regex("(foo)(bar)", false, true, false, false).with_replacement("$2-$1".to_string());
    assert_eq!(
        query.replacement_for("foobar", 0..6).as_deref(),
        Some("bar-foo")
    );
}

#[test]
fn regex_replacement_expands_captures_at_offset() {
    let query =
        regex("(foo)(bar)", false, true, false, false).with_replacement("$2-$1".to_string());
    assert_eq!(
        query.replacement_for("xxfoobar", 2..8).as_deref(),
        Some("bar-foo")
    );
}

#[test]
fn regex_replacement_converts_newline_escape() {
    let query = regex("(a)(b)", false, true, false, false).with_replacement("$1\\n$2".to_string());
    assert_eq!(query.replacement_for("ab", 0..2).as_deref(), Some("a\nb"));
}

#[test]
fn regex_replacement_converts_tab_escape() {
    let query = regex("(a)(b)", false, true, false, false).with_replacement("$1\\t$2".to_string());
    assert_eq!(query.replacement_for("ab", 0..2).as_deref(), Some("a\tb"));
}

#[test]
fn escaped_regex_replacement_is_literal() {
    let query = escaped("a.b", false, true).with_replacement("$1".to_string());
    assert_eq!(query.replacement_for("a.b", 0..3).as_deref(), Some("$1"));
}

#[test]
fn replacement_preserves_other_query_properties() {
    let query = regex("foo", true, false, true, true).with_replacement("bar".to_string());
    assert_eq!(query.as_str(), "foo");
    assert!(query.whole_word());
    assert!(!query.case_sensitive());
    assert!(query.include_ignored());
    assert!(query.is_regex());
}

async fn search_in_buffer(
    cx: &mut TestAppContext,
    text: &str,
    query: &SearchQuery,
    subrange: Option<Range<usize>>,
) -> Vec<Range<usize>> {
    let snapshot = cx
        .update(|app| Buffer::build_snapshot(Rope::from(text), None, None, None, app))
        .await;
    query.search(&snapshot, subrange).await
}

#[gpui::test]
async fn buffer_search_text_ranges(cx: &mut TestAppContext) {
    let query = text("foo", false, true, false);
    assert_eq!(
        search_in_buffer(cx, "foo bar foo", &query, None).await,
        vec![0..3, 8..11]
    );
}

#[gpui::test]
async fn buffer_search_text_whole_word(cx: &mut TestAppContext) {
    let query = text("foo", true, true, false);
    assert_eq!(
        search_in_buffer(cx, "foo foobar foo", &query, None).await,
        vec![0..3, 11..14]
    );
}

#[gpui::test]
async fn buffer_search_text_case_sensitive(cx: &mut TestAppContext) {
    let query = text("Foo", false, true, false);
    assert_eq!(
        search_in_buffer(cx, "foo Foo FOO", &query, None).await,
        vec![4..7]
    );
}

#[gpui::test]
async fn buffer_search_subrange_offsets_are_relative(cx: &mut TestAppContext) {
    let query = text("foo", false, true, false);
    assert_eq!(
        search_in_buffer(cx, "xxfoo yyfoo", &query, Some(6..11)).await,
        vec![2..5]
    );
}

#[gpui::test]
async fn buffer_search_empty_query_returns_nothing(cx: &mut TestAppContext) {
    let query = text("", false, true, false);
    assert!(
        search_in_buffer(cx, "anything", &query, None)
            .await
            .is_empty()
    );
}

#[gpui::test]
async fn regex_with_context_finds_matches_in_large_files(cx: &mut TestAppContext) {
    let filler = "lorem ipsum dolor sit amet\n".repeat(60_000);
    let content = format!("{filler}xfoo foo\n");
    let end = filler.len();

    for (query, expected) in [
        (regex("foo", true, true, false, false), end + 5..end + 8),
        (escaped("foo", true, false), end + 5..end + 8),
        (
            regex("(?<=x)foo", false, true, false, false),
            end + 1..end + 4,
        ),
    ] {
        assert_eq!(
            query.detect(&mut Cursor::new(&content)).await.unwrap(),
            Some(MatchPositionHint::ByteOffset(expected.start))
        );
        assert_eq!(
            search_in_buffer(cx, &content, &query, None).await,
            vec![expected]
        );
    }
}

#[gpui::test]
async fn regex_with_endless_backtracking_gives_up(cx: &mut TestAppContext) {
    let query = regex("(?:a|a)+(?=b)c", false, true, false, false);
    let content = "a".repeat(64);
    assert!(query.detect(&mut Cursor::new(&content)).await.is_err());
    assert!(
        search_in_buffer(cx, &content, &query, None)
            .await
            .is_empty()
    );
}

#[gpui::test]
async fn buffer_search_regex_ranges(cx: &mut TestAppContext) {
    let query = regex("\\d+", false, true, false, false);
    assert_eq!(
        search_in_buffer(cx, "a1 b22 c", &query, None).await,
        vec![1..2, 4..6]
    );
}

#[gpui::test]
async fn buffer_search_regex_all_matches_per_line(cx: &mut TestAppContext) {
    let query = regex("\\d+", false, true, false, false);
    assert_eq!(
        search_in_buffer(cx, "a1 b2\nc3 d4", &query, None).await,
        vec![1..2, 4..5, 7..8, 10..11]
    );
}

#[gpui::test]
async fn buffer_search_regex_one_match_per_line(cx: &mut TestAppContext) {
    let query = regex("\\d+", false, true, false, true);
    assert_eq!(
        search_in_buffer(cx, "a1 b2\nc3 d4", &query, None).await,
        vec![1..2, 7..8]
    );
}

#[gpui::test]
async fn buffer_search_regex_crlf_multiline(cx: &mut TestAppContext) {
    let query = regex("^one$\\r?\\n", false, true, false, false);
    assert_eq!(
        search_in_buffer(cx, "one\r\ntwo\r\none\r\n", &query, None).await,
        vec![0..5, 10..15]
    );
}

#[gpui::test]
async fn buffer_search_multiline_literal(cx: &mut TestAppContext) {
    let query = text("a\nb", false, true, false);
    assert_eq!(
        search_in_buffer(cx, "a\nb a\nb", &query, None).await,
        vec![0..3, 4..7]
    );
}

#[gpui::test]
async fn buffer_search_regex_case_modifier(cx: &mut TestAppContext) {
    let query = regex("foo\\C", false, false, false, false);
    assert_eq!(
        search_in_buffer(cx, "FOO foo", &query, None).await,
        vec![4..7]
    );
}

fn detect(query: &SearchQuery, input: &[u8]) -> anyhow::Result<Option<MatchPositionHint>> {
    let mut reader = Cursor::new(input);
    smol::block_on(query.detect(&mut reader))
}

macro_rules! detect_case {
    ($name:ident, $query:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = $query;
            assert_eq!(detect(&query, $input).unwrap(), $expected);
        }
    };
}

detect_case!(
    detect_empty_query_returns_none,
    text("", false, true, false),
    b"needle\n",
    None
);
detect_case!(
    detect_text_first_line,
    text("needle", false, true, false),
    b"needle\nother\n",
    Some(MatchPositionHint::Line(0))
);
detect_case!(
    detect_text_third_line,
    text("needle", false, true, false),
    b"one\ntwo\nneedle\n",
    Some(MatchPositionHint::Line(2))
);
detect_case!(
    detect_text_absent,
    text("needle", false, true, false),
    b"one\ntwo\nthree\n",
    None
);
detect_case!(
    detect_text_counts_crlf_as_newline,
    text("needle", false, true, false),
    b"a\r\nb\r\nneedle\r\n",
    Some(MatchPositionHint::Line(2))
);
detect_case!(
    detect_text_case_insensitive,
    text("NEEDLE", false, false, false),
    b"first\nneedle\n",
    Some(MatchPositionHint::Line(1))
);
detect_case!(
    detect_text_multiline_match_returns_default,
    text("a\nb", false, true, false),
    b"xxa\nbyy",
    Some(MatchPositionHint::Line(0))
);
detect_case!(
    detect_text_multiline_absent,
    text("a\nb", false, true, false),
    b"xxa\ncyy",
    None
);
detect_case!(
    detect_unicode_case_insensitive_uses_byte_offset,
    text("CAFÉ", false, false, false),
    "x café".as_bytes(),
    Some(MatchPositionHint::ByteOffset(2))
);
detect_case!(
    detect_regex_byte_offset,
    regex("\\d+", false, true, false, false),
    b"abc123",
    Some(MatchPositionHint::ByteOffset(3))
);
detect_case!(
    detect_regex_absent,
    regex("\\d+", false, true, false, false),
    b"abcdef",
    None
);
detect_case!(
    detect_regex_multiline_offset,
    regex("needle", false, true, false, false),
    b"x\nzzz\nneedle",
    Some(MatchPositionHint::ByteOffset(6))
);
detect_case!(
    detect_regex_normalizes_crlf_first_line,
    regex("^foo$", false, true, false, false),
    b"foo\r\nbar",
    Some(MatchPositionHint::ByteOffset(0))
);
detect_case!(
    detect_regex_normalizes_crlf_second_line,
    regex("^bar$", false, true, false, false),
    b"foo\r\nbar",
    Some(MatchPositionHint::ByteOffset(4))
);
detect_case!(
    detect_regex_empty_input,
    regex("foo", false, true, false, false),
    b"",
    None
);
detect_case!(
    detect_text_empty_input,
    text("foo", false, true, false),
    b"",
    None
);

#[test]
fn detect_regex_invalid_utf8_reports_invalid_data() {
    let query = regex("foo", false, true, false, false);
    let error = detect(&query, b"abc\xff").unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(|error| error.kind()),
        Some(ErrorKind::InvalidData)
    );
}

#[test]
fn detect_text_invalid_utf8_reports_invalid_data() {
    let query = text("needle", false, true, false);
    let error = detect(&query, b"abc\xff").unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(|error| error.kind()),
        Some(ErrorKind::InvalidData)
    );
}

macro_rules! history_sequence_case {
    ($name:ident, $behavior:expr, $inputs:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut history = SearchHistory::new(None, $behavior);
            let mut cursor = SearchHistoryCursor::default();
            for input in $inputs {
                history.add(&mut cursor, input.to_string());
            }
            let expected: Vec<&str> = $expected.to_vec();
            assert_eq!(history.iter().collect::<Vec<_>>(), expected);
            assert_eq!(history.len(), expected.len());
            assert_eq!(history.is_empty(), expected.is_empty());
            assert_eq!(history.current(&cursor), expected.first().copied());
        }
    };
}

history_sequence_case!(
    history_always_single_add,
    QueryInsertionBehavior::AlwaysInsert,
    ["a"],
    ["a"]
);
history_sequence_case!(
    history_always_adds_empty,
    QueryInsertionBehavior::AlwaysInsert,
    ["a", ""],
    ["", "a"]
);
history_sequence_case!(
    history_always_keeps_duplicates,
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "a"],
    ["a", "a"]
);
history_sequence_case!(
    history_always_two_items,
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "b"],
    ["b", "a"]
);
history_sequence_case!(
    history_always_three_items,
    QueryInsertionBehavior::AlwaysInsert,
    ["c", "a", "b"],
    ["b", "a", "c"]
);
history_sequence_case!(
    history_always_unicode,
    QueryInsertionBehavior::AlwaysInsert,
    ["поиск", "検索", "🔍"],
    ["🔍", "検索", "поиск"]
);
history_sequence_case!(
    history_always_newlines,
    QueryInsertionBehavior::AlwaysInsert,
    ["a\nb", "c\nd"],
    ["c\nd", "a\nb"]
);
history_sequence_case!(
    history_replace_duplicate,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["rust", "rust"],
    ["rust"]
);
history_sequence_case!(
    history_replace_extension,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["rust", "rustlang"],
    ["rustlang"]
);
history_sequence_case!(
    history_replace_keeps_unrelated,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["rust", "php"],
    ["php", "rust"]
);
history_sequence_case!(
    history_replace_reverse_is_not_extension,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["lang", "rust"],
    ["rust", "lang"]
);
history_sequence_case!(
    history_replace_chain,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "ab", "abc", "abcd"],
    ["abcd"]
);
history_sequence_case!(
    history_replace_chain_with_gap,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "ab", "x"],
    ["x", "ab"]
);
history_sequence_case!(
    history_replace_empty_previous_matches_everything,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "", "b"],
    ["b", "a"]
);
history_sequence_case!(
    history_replace_only_against_last_entry,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["abc", "x", "abcx"],
    ["abcx", "abc"]
);
history_sequence_case!(
    history_replace_same_last,
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["x", "y", "xyz"],
    ["xyz", "x"]
);

macro_rules! history_limit_case {
    ($name:ident, $max:expr, $behavior:expr, $inputs:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut history = SearchHistory::new($max, $behavior);
            let mut cursor = SearchHistoryCursor::default();
            for input in $inputs {
                history.add(&mut cursor, input.to_string());
            }
            let expected: Vec<&str> = $expected.to_vec();
            assert_eq!(history.iter().collect::<Vec<_>>(), expected);
            assert_eq!(history.len(), expected.len());
            assert_eq!(history.current(&cursor), expected.first().copied());
        }
    };
}

history_limit_case!(
    history_limit_zero_keeps_latest,
    Some(0),
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "b"],
    ["b"]
);
history_limit_case!(
    history_limit_one,
    Some(1),
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "b", "c"],
    ["c"]
);
history_limit_case!(
    history_limit_two,
    Some(2),
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "b", "c"],
    ["c", "b"]
);
history_limit_case!(
    history_limit_three,
    Some(3),
    QueryInsertionBehavior::AlwaysInsert,
    ["a", "b", "c", "d"],
    ["d", "c", "b"]
);
history_limit_case!(
    history_limit_five,
    Some(5),
    QueryInsertionBehavior::AlwaysInsert,
    ["1", "2", "3", "4", "5", "6", "7"],
    ["7", "6", "5", "4", "3"]
);
history_limit_case!(
    history_limit_replace_does_not_grow,
    Some(2),
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "ab", "c"],
    ["c", "ab"]
);
history_limit_case!(
    history_limit_replace_extension_stays,
    Some(2),
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "b", "bc"],
    ["bc", "a"]
);
history_limit_case!(
    history_limit_replace_three,
    Some(3),
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["x", "xy", "xyz", "other"],
    ["other", "xyz"]
);
history_limit_case!(
    history_limit_replace_evicts_before_extension,
    Some(2),
    QueryInsertionBehavior::ReplacePreviousIfContains,
    ["a", "b", "c", "cd"],
    ["cd", "b"]
);

#[test]
fn history_unlimited_keeps_many_entries() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    for index in 0..100 {
        history.add(&mut cursor, format!("item{index}"));
    }
    assert_eq!(history.len(), 100);
    let entries: Vec<_> = history.iter().collect();
    assert_eq!(entries.first(), Some(&"item99"));
    assert_eq!(entries.last(), Some(&"item0"));
}

#[test]
fn history_next_without_selection_returns_none() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    assert_eq!(history.next(&mut cursor), None);
}

#[test]
fn history_next_at_newest_returns_none() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.next(&mut cursor), None);
    assert_eq!(history.current(&cursor), Some("b"));
}

#[test]
fn history_next_advances_selection() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.add(&mut cursor, "c".to_string());
    assert_eq!(history.previous(&mut cursor, ""), Some("b"));
    assert_eq!(history.next(&mut cursor), Some("c"));
    assert_eq!(history.current(&cursor), Some("c"));
}

#[test]
fn history_previous_from_default_returns_newest() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    cursor.reset();
    assert_eq!(history.previous(&mut cursor, ""), Some("b"));
}

#[test]
fn history_previous_saves_draft_for_different_query() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.previous(&mut cursor, "draft"), Some("a"));
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
}

#[test]
fn history_previous_saves_draft_without_selection_even_for_matching_text() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    cursor.reset();
    assert_eq!(history.previous(&mut cursor, "a"), Some("a"));
    assert_eq!(cursor.take_draft(), Some("a".to_string()));
}

#[test]
fn history_previous_skips_draft_when_query_matches_selected_entry() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(cursor.take_draft(), None);
}

#[test]
fn history_previous_keeps_existing_draft_when_query_matches() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.add(&mut cursor, "c".to_string());
    assert_eq!(history.previous(&mut cursor, "first-draft"), Some("b"));
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(cursor.take_draft(), Some("first-draft".to_string()));
}

#[test]
fn history_take_draft_clears_stored_draft() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "draft");
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
    assert_eq!(cursor.take_draft(), None);
}

#[test]
fn history_reset_clears_selection_and_draft() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "draft");
    cursor.reset();
    assert_eq!(history.current(&cursor), None);
    assert_eq!(cursor.take_draft(), None);
}

#[test]
fn history_add_clears_draft_and_selects_newest() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "draft");
    history.add(&mut cursor, "c".to_string());
    assert_eq!(cursor.take_draft(), None);
    assert_eq!(history.current(&cursor), Some("c"));
}

#[test]
fn history_previous_stops_at_oldest_and_keeps_selection() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.previous(&mut cursor, ""), Some("a"));
    assert_eq!(history.previous(&mut cursor, ""), None);
    assert_eq!(history.current(&cursor), Some("a"));
}

#[test]
fn history_previous_on_empty_history_returns_none_and_saves_draft() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    assert_eq!(history.previous(&mut cursor, "draft"), None);
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
    assert_eq!(history.current(&cursor), None);
}

#[test]
fn history_next_after_reset_returns_none() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "");
    cursor.reset();
    assert_eq!(history.next(&mut cursor), None);
}

#[test]
fn history_draft_survives_next_navigation() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "draft");
    assert_eq!(history.next(&mut cursor), Some("b"));
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
}

#[test]
fn history_multiple_cursors_track_independent_selections() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut first = SearchHistoryCursor::default();
    let mut second = SearchHistoryCursor::default();
    let mut third = SearchHistoryCursor::default();
    for value in ["a", "b", "c", "d"] {
        history.add(&mut first, value.to_string());
    }
    assert_eq!(history.previous(&mut first, ""), Some("c"));
    assert_eq!(history.previous(&mut second, ""), Some("d"));
    assert_eq!(history.previous(&mut third, ""), Some("d"));
    assert_eq!(history.next(&mut first), Some("d"));
    assert_eq!(history.current(&first), Some("d"));
    assert_eq!(history.current(&second), Some("d"));
    assert_eq!(history.current(&third), Some("d"));
    assert_eq!(history.previous(&mut second, ""), Some("c"));
    assert_eq!(history.current(&first), Some("d"));
    assert_eq!(history.current(&third), Some("d"));
}

#[test]
fn history_add_after_navigation_restarts_from_newest() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    history.previous(&mut cursor, "");
    history.add(&mut cursor, "c".to_string());
    assert_eq!(history.current(&cursor), Some("c"));
    assert_eq!(history.next(&mut cursor), None);
    assert_eq!(history.previous(&mut cursor, ""), Some("b"));
}

#[test]
fn history_cursor_default_equality_and_reset() {
    let mut cursor = SearchHistoryCursor::default();
    let initial = cursor.clone();
    assert_eq!(cursor, initial);
    cursor.reset();
    assert_eq!(cursor, initial);
}

#[test]
fn whole_word_non_ascii_case_insensitive_rejects_partial_words() {
    let query = text("мир", true, false, false);
    assert_eq!(query.search_str("мирный эмир МИР"), vec![22..28]);
}

#[test]
fn whole_word_applies_to_every_regex_alternative() {
    let query = regex("foo|bar", true, true, false, false);
    assert_eq!(
        query.search_str("food crowbar foo bar"),
        vec![13..16, 17..20]
    );
}

#[test]
fn whole_word_checks_the_edges_of_each_match_rather_than_of_the_pattern() {
    let query = regex("foo|@bar", true, true, false, false);
    assert_eq!(query.search_str("foo @bar"), vec![0..3, 4..8]);

    let query = regex("foo|bar[0-9]", true, true, false, false);
    assert_eq!(query.search_str("food bar1x"), Vec::<Range<usize>>::new());
}

#[gpui::test]
async fn whole_word_text_search_in_selection_sees_surrounding_text(cx: &mut TestAppContext) {
    let query = text("foo", true, true, false);
    assert_eq!(
        search_in_buffer(cx, "barfoo foo foobar", &query, Some(3..14)).await,
        vec![4..7]
    );
}

#[gpui::test]
async fn regex_search_in_selection_sees_surrounding_text(cx: &mut TestAppContext) {
    let query = regex("^foo|foo$", false, true, false, false);
    assert_eq!(
        search_in_buffer(cx, "barfoo foobar", &query, Some(3..10)).await,
        Vec::<Range<usize>>::new()
    );
}

#[test]
fn detect_forgets_the_last_file() {
    let filler = "lorem ipsum\n".repeat(20_000);
    let inputs = [
        format!("{filler}needle\n").into_bytes(),
        b"nee".to_vec(),
        b"dle\n".to_vec(),
        b"\n\nneedle".to_vec(),
        Vec::new(),
        b"needle \xff\n".to_vec(),
        filler.into_bytes(),
        b"one\ntwo needle\n".to_vec(),
    ];
    let query = text("needle", false, true, false);
    let mut buffers = DetectBuffers::default();
    for (index, input) in inputs.iter().enumerate() {
        let reused =
            smol::block_on(query.detect_with_buffers(&mut Cursor::new(input), &mut buffers));
        assert_eq!(reused.ok(), detect(&query, input).ok(), "input {index}");
    }
}

#[gpui::test]
async fn project_search_clears_memory_once_for_each_worker(cx: &mut TestAppContext) {
    const FILES: usize = 100;
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
    });
    let fs = FakeFs::new(cx.executor());
    let files = (0..FILES)
        .map(|index| (format!("{index}.txt"), json!(format!("needle {index}\n"))))
        .collect::<serde_json::Map<_, _>>();
    fs.insert_tree(path!("/root"), files.into()).await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;

    CLEARED_BLOCKS.set(0);
    let search = project.update(cx, |project, cx| {
        project.search(text("needle", false, true, false), cx)
    });
    let mut found_files = 0;
    while let Ok(result) = search.rx.recv().await {
        if let SearchResult::Buffer { ranges, .. } = result {
            assert_eq!(ranges.len(), 1);
            found_files += 1;
        }
    }
    assert_eq!(found_files, FILES);

    let cleared = CLEARED_BLOCKS.get();
    assert!(
        (1..=cx.executor().num_cpus()).contains(&cleared),
        "cleared {cleared} blocks for {FILES} files"
    );
}
