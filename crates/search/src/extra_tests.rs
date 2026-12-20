use super::*;
use editor::SearchSettings;
use project::search::SearchQuery;
use util::paths::{PathMatcher, PathStyle};
use util::rel_path::rel_path;

fn query(
    options: SearchOptions,
    text: &str,
    include: &[&str],
    exclude: &[&str],
    match_full_paths: bool,
) -> SearchQuery {
    let include = PathMatcher::new(include, PathStyle::local()).unwrap();
    let exclude = PathMatcher::new(exclude, PathStyle::local()).unwrap();
    options
        .build_query(text, include, exclude, match_full_paths, None)
        .unwrap()
}

macro_rules! label_cases {
    ($($name:ident: $option:expr => $label:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($option.label(), $label);
            }
        )*
    };
}

label_cases!(
    label_whole_word: SearchOption::WholeWord => "Match Whole Words",
    label_case_sensitive: SearchOption::CaseSensitive => "Match Case Sensitivity",
    label_include_ignored: SearchOption::IncludeIgnored => "Also search files ignored by configuration",
    label_regex: SearchOption::Regex => "Use Regular Expressions",
    label_one_match_per_line: SearchOption::OneMatchPerLine => "One Match Per Line",
    label_backwards: SearchOption::Backwards => "Search Backwards",
);

macro_rules! option_cases {
    ($($name:ident: $option:expr => $flag:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($option.as_options(), $flag);
                assert_eq!($option.as_options().bits(), 1u8 << $option as u8);
            }
        )*
    };
}

option_cases!(
    as_options_whole_word: SearchOption::WholeWord => SearchOptions::WHOLE_WORD,
    as_options_case_sensitive: SearchOption::CaseSensitive => SearchOptions::CASE_SENSITIVE,
    as_options_include_ignored: SearchOption::IncludeIgnored => SearchOptions::INCLUDE_IGNORED,
    as_options_regex: SearchOption::Regex => SearchOptions::REGEX,
    as_options_one_match_per_line: SearchOption::OneMatchPerLine => SearchOptions::ONE_MATCH_PER_LINE,
    as_options_backwards: SearchOption::Backwards => SearchOptions::BACKWARDS,
);

macro_rules! icon_cases {
    ($($name:ident: $option:expr => $icon:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($option.icon(), $icon);
            }
        )*
    };
}

icon_cases!(
    icon_whole_word: SearchOption::WholeWord => ui::IconName::WholeWord,
    icon_case_sensitive: SearchOption::CaseSensitive => ui::IconName::CaseSensitive,
    icon_include_ignored: SearchOption::IncludeIgnored => ui::IconName::FileIgnored,
    icon_regex: SearchOption::Regex => ui::IconName::Regex,
);

macro_rules! toggle_cases {
    ($($name:ident: $option:expr => $action_name:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($option.to_toggle_action().name(), $action_name);
            }
        )*
    };
}

toggle_cases!(
    toggle_action_whole_word: SearchOption::WholeWord => "search::ToggleWholeWord",
    toggle_action_case_sensitive: SearchOption::CaseSensitive => "search::ToggleCaseSensitive",
    toggle_action_include_ignored: SearchOption::IncludeIgnored => "search::ToggleIncludeIgnored",
    toggle_action_regex: SearchOption::Regex => "search::ToggleRegex",
);

#[test]
fn search_options_none_is_empty_bits() {
    assert!(SearchOptions::none().is_empty());
    assert_eq!(SearchOptions::none(), SearchOptions::NONE);
}

#[test]
fn search_options_flags_are_distinct_bits() {
    let flags = [
        SearchOptions::WHOLE_WORD,
        SearchOptions::CASE_SENSITIVE,
        SearchOptions::INCLUDE_IGNORED,
        SearchOptions::REGEX,
        SearchOptions::ONE_MATCH_PER_LINE,
        SearchOptions::BACKWARDS,
    ];
    for (index, flag) in flags.iter().enumerate() {
        assert_eq!(flag.bits(), 1 << index);
        for (other_index, other) in flags.iter().enumerate() {
            if index != other_index {
                assert!(!flag.intersects(*other));
            }
        }
    }
}

macro_rules! from_settings_cases {
    ($($name:ident: $whole:expr, $case:expr, $ignored:expr, $regex:expr => $bits:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let settings = SearchSettings {
                    whole_word: $whole,
                    case_sensitive: $case,
                    include_ignored: $ignored,
                    regex: $regex,
                    ..Default::default()
                };
                assert_eq!(SearchOptions::from_settings(&settings), SearchOptions::from_bits_truncate($bits));
            }
        )*
    };
}

from_settings_cases!(
    from_settings_only_whole_word: true, false, false, false => SearchOptions::WHOLE_WORD.bits(),
    from_settings_only_case_sensitive: false, true, false, false => SearchOptions::CASE_SENSITIVE.bits(),
    from_settings_only_include_ignored: false, false, true, false => SearchOptions::INCLUDE_IGNORED.bits(),
    from_settings_only_regex: false, false, false, true => SearchOptions::REGEX.bits(),
    from_settings_whole_word_and_case: true, true, false, false => (SearchOptions::WHOLE_WORD.bits() | SearchOptions::CASE_SENSITIVE.bits()),
    from_settings_whole_word_and_ignored: true, false, true, false => (SearchOptions::WHOLE_WORD.bits() | SearchOptions::INCLUDE_IGNORED.bits()),
    from_settings_whole_word_and_regex: true, false, false, true => (SearchOptions::WHOLE_WORD.bits() | SearchOptions::REGEX.bits()),
    from_settings_case_and_ignored: false, true, true, false => (SearchOptions::CASE_SENSITIVE.bits() | SearchOptions::INCLUDE_IGNORED.bits()),
    from_settings_case_and_regex: false, true, false, true => (SearchOptions::CASE_SENSITIVE.bits() | SearchOptions::REGEX.bits()),
    from_settings_ignored_and_regex: false, false, true, true => (SearchOptions::INCLUDE_IGNORED.bits() | SearchOptions::REGEX.bits()),
    from_settings_three_flags: true, true, true, false => (SearchOptions::WHOLE_WORD.bits() | SearchOptions::CASE_SENSITIVE.bits() | SearchOptions::INCLUDE_IGNORED.bits()),
    from_settings_all_flags: true, true, true, true => (SearchOptions::WHOLE_WORD.bits() | SearchOptions::CASE_SENSITIVE.bits() | SearchOptions::INCLUDE_IGNORED.bits() | SearchOptions::REGEX.bits()),
);

#[test]
fn from_settings_ignores_center_on_match_and_search_on_type() {
    let settings = SearchSettings {
        center_on_match: true,
        search_on_type: true,
        ..Default::default()
    };
    assert_eq!(SearchOptions::from_settings(&settings), SearchOptions::NONE);
}

#[test]
fn from_settings_maps_backwards_only_from_query() {
    let settings = SearchSettings::default();
    let options = SearchOptions::from_settings(&settings) | SearchOptions::BACKWARDS;
    assert!(options.contains(SearchOptions::BACKWARDS));
    assert_eq!(SearchOptions::from_settings(&settings), SearchOptions::NONE);
}

#[test]
fn build_text_query_defaults() {
    let built = query(SearchOptions::NONE, "needle", &[], &[], false);
    assert_eq!(built.as_str(), "needle");
    assert!(!built.whole_word());
    assert!(!built.case_sensitive());
    assert!(!built.include_ignored());
    assert!(!built.is_regex());
    assert!(!built.match_full_paths());
    assert!(built.buffers().is_none());
    assert!(!built.filters_path());
}

#[test]
fn build_text_query_with_all_flags() {
    let options =
        SearchOptions::WHOLE_WORD | SearchOptions::CASE_SENSITIVE | SearchOptions::INCLUDE_IGNORED;
    let built = query(options, "Needle", &["*.rs"], &["target/**"], true);
    assert_eq!(built.as_str(), "Needle");
    assert!(built.whole_word());
    assert!(built.case_sensitive());
    assert!(built.include_ignored());
    assert!(!built.is_regex());
    assert!(built.match_full_paths());
    assert!(built.filters_path());
}

#[test]
fn build_regex_query_with_all_flags() {
    let options = SearchOptions::REGEX
        | SearchOptions::WHOLE_WORD
        | SearchOptions::CASE_SENSITIVE
        | SearchOptions::INCLUDE_IGNORED
        | SearchOptions::ONE_MATCH_PER_LINE;
    let built = query(options, "n[ae]+dle", &[], &[], false);
    assert_eq!(built.as_str(), "n[ae]+dle");
    assert!(built.is_regex());
    assert!(built.whole_word());
    assert!(built.case_sensitive());
    assert!(built.include_ignored());
    assert!(!built.filters_path());
}

#[test]
fn build_regex_query_invalid_pattern_errors() {
    let include = PathMatcher::default();
    let exclude = PathMatcher::default();
    let result = SearchOptions::REGEX.build_query("[unterminated", include, exclude, false, None);
    assert!(result.is_err());
}

#[test]
fn build_query_invalid_glob_directly_is_err() {
    assert!(PathMatcher::new(["["], PathStyle::local()).is_err());
}

#[test]
fn from_query_round_trips_whole_word() {
    let options = SearchOptions::WHOLE_WORD;
    let built = query(options, "x", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), options);
}

#[test]
fn from_query_round_trips_case_sensitive() {
    let options = SearchOptions::CASE_SENSITIVE;
    let built = query(options, "x", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), options);
}

#[test]
fn from_query_round_trips_include_ignored() {
    let options = SearchOptions::INCLUDE_IGNORED;
    let built = query(options, "x", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), options);
}

#[test]
fn from_query_round_trips_regex() {
    let options = SearchOptions::REGEX;
    let built = query(options, "x.*", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), options);
}

#[test]
fn from_query_round_trips_all_four_flags() {
    let options = SearchOptions::WHOLE_WORD
        | SearchOptions::CASE_SENSITIVE
        | SearchOptions::INCLUDE_IGNORED
        | SearchOptions::REGEX;
    let built = query(options, "x+y", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), options);
}

#[test]
fn from_query_drops_non_query_flags() {
    let options =
        SearchOptions::WHOLE_WORD | SearchOptions::ONE_MATCH_PER_LINE | SearchOptions::BACKWARDS;
    let built = query(options, "x", &[], &[], false);
    assert_eq!(SearchOptions::from_query(&built), SearchOptions::WHOLE_WORD);
}

#[test]
fn text_query_normalizes_crlf_in_query() {
    let built = query(SearchOptions::NONE, "a\r\nb", &[], &[], false);
    assert_eq!(built.as_str(), "a\nb");
}

#[test]
fn text_query_normalizes_cr_in_query() {
    let built = query(SearchOptions::NONE, "a\rb", &[], &[], false);
    assert_eq!(built.as_str(), "a\nb");
}

#[test]
fn regex_query_keeps_crlf_in_query() {
    let built = query(SearchOptions::REGEX, "a\r\nb", &[], &[], false);
    assert_eq!(built.as_str(), "a\r\nb");
}

#[test]
fn text_query_case_insensitive_matches_mixed_case() {
    let built = query(SearchOptions::NONE, "Needle", &[], &[], false);
    let text = "a needle and a Needle";
    assert_eq!(built.search_str(text).len(), 2);
}

#[test]
fn text_query_case_sensitive_matches_only_exact_case() {
    let built = query(SearchOptions::CASE_SENSITIVE, "Needle", &[], &[], false);
    let text = "a needle and a Needle";
    assert_eq!(built.search_str(text), vec![15..21]);
}

#[test]
fn text_query_whole_word_skips_substrings() {
    let built = query(SearchOptions::WHOLE_WORD, "cat", &[], &[], false);
    let text = "cat scatter cat";
    assert_eq!(built.search_str(text), vec![0..3, 12..15]);
}

#[test]
fn text_query_without_whole_word_matches_substrings() {
    let built = query(SearchOptions::NONE, "cat", &[], &[], false);
    let text = "cat scatter cat";
    assert_eq!(built.search_str(text), vec![0..3, 5..8, 12..15]);
}

#[test]
fn text_query_whole_word_underscore_is_word_char() {
    let built = query(SearchOptions::WHOLE_WORD, "cat", &[], &[], false);
    assert!(built.search_str("cat_x").is_empty());
}

#[test]
fn text_query_whole_word_digit_is_word_char() {
    let built = query(SearchOptions::WHOLE_WORD, "cat", &[], &[], false);
    assert!(built.search_str("cat2").is_empty());
}

#[test]
fn text_query_whole_word_preserves_punctuation_boundaries() {
    let built = query(SearchOptions::WHOLE_WORD, "cat", &[], &[], false);
    let text = "(cat), cat!";
    assert_eq!(built.search_str(text), vec![1..4, 7..10]);
}

#[test]
fn empty_query_returns_no_matches() {
    let built = query(SearchOptions::NONE, "", &[], &[], false);
    assert!(built.search_str("anything").is_empty());
    assert!(built.is_empty());
}

#[test]
fn regex_query_matches_pattern() {
    let built = query(SearchOptions::REGEX, "c[a-z]+t", &[], &[], false);
    let text = "cat coat c9t cot";
    assert_eq!(built.search_str(text), vec![0..3, 4..8, 13..16]);
}

#[test]
fn regex_query_whole_word_wraps_pattern() {
    let built = query(
        SearchOptions::REGEX | SearchOptions::WHOLE_WORD,
        "cat",
        &[],
        &[],
        false,
    );
    let text = "cat scatter cat";
    assert_eq!(built.search_str(text), vec![0..3, 12..15]);
}

#[test]
fn regex_query_honors_inline_case_sensitivity_override() {
    let built = query(SearchOptions::REGEX, "(?-i:Cat)", &[], &[], false);
    assert_eq!(built.search_str("cat Cat"), vec![4..7]);
}

#[test]
fn include_filter_matches_file_name_pattern() {
    let built = query(SearchOptions::NONE, "x", &["*.rs"], &[], false);
    assert!(built.match_path(rel_path("src/lib.rs")));
    assert!(built.match_path(rel_path("lib.rs")));
    assert!(!built.match_path(rel_path("src/lib.txt")));
}

#[test]
fn include_filter_directory_pattern() {
    let built = query(SearchOptions::NONE, "x", &["src/**"], &[], false);
    assert!(built.match_path(rel_path("src/lib.rs")));
    assert!(built.match_path(rel_path("src/a/b.rs")));
    assert!(!built.match_path(rel_path("docs/lib.rs")));
}

#[test]
fn exclude_filter_overrides_include() {
    let built = query(SearchOptions::NONE, "x", &["*.rs"], &["target/**"], false);
    assert!(built.match_path(rel_path("src/lib.rs")));
    assert!(!built.match_path(rel_path("target/generated.rs")));
}

#[test]
fn exclude_filter_alone_allows_other_paths() {
    let built = query(SearchOptions::NONE, "x", &[], &["*.lock"], false);
    assert!(built.match_path(rel_path("src/lib.rs")));
    assert!(!built.match_path(rel_path("Cargo.lock")));
}

#[test]
fn no_filters_matches_every_path() {
    let built = query(SearchOptions::NONE, "x", &[], &[], false);
    assert!(built.match_path(rel_path("a/b/c/d.txt")));
    assert!(!built.filters_path());
}

#[test]
fn match_full_paths_flag_is_preserved() {
    let built = query(SearchOptions::NONE, "x", &[], &[], true);
    assert!(built.match_full_paths());
    assert!(!built.filters_path());
}

#[test]
fn include_and_exclude_sources_are_retained() {
    let built = query(SearchOptions::NONE, "x", &["*.rs"], &["vendor/**"], false);
    assert_eq!(built.files_to_include().sources().count(), 1);
    assert_eq!(built.files_to_exclude().sources().count(), 1);
}

#[test]
fn multiple_include_patterns_match_either() {
    let built = query(SearchOptions::NONE, "x", &["*.rs", "*.toml"], &[], false);
    assert!(built.match_path(rel_path("src/lib.rs")));
    assert!(built.match_path(rel_path("Cargo.toml")));
    assert!(!built.match_path(rel_path("README.md")));
}

#[test]
fn multiple_exclude_patterns_reject_either() {
    let built = query(
        SearchOptions::NONE,
        "x",
        &[],
        &["*.lock", "vendor/**"],
        false,
    );
    assert!(!built.match_path(rel_path("Cargo.lock")));
    assert!(!built.match_path(rel_path("vendor/a.rs")));
    assert!(built.match_path(rel_path("src/lib.rs")));
}

#[test]
fn build_query_accepts_string_query_input() {
    let built = SearchOptions::NONE
        .build_query(
            String::from("needle"),
            PathMatcher::default(),
            PathMatcher::default(),
            false,
            None,
        )
        .unwrap();
    assert_eq!(built.as_str(), "needle");
}

#[test]
fn build_query_regex_accepts_string_query_input() {
    let built = SearchOptions::REGEX
        .build_query(
            String::from("a|b"),
            PathMatcher::default(),
            PathMatcher::default(),
            false,
            None,
        )
        .unwrap();
    assert!(built.is_regex());
    assert_eq!(built.as_str(), "a|b");
}

#[test]
fn text_query_unicode_case_insensitive_falls_back_to_regex_search() {
    let built = query(SearchOptions::NONE, "é", &[], &[], false);
    assert_eq!(built.search_str("É é"), vec![0..2, 3..5]);
}

#[test]
fn regex_query_multiline_anchor_works() {
    let built = query(SearchOptions::REGEX, "(?m)^foo$", &[], &[], false);
    assert_eq!(built.search_str("foo\nbar\nfoo"), vec![0..3, 8..11]);
}

#[test]
fn text_query_matches_at_end_of_text() {
    let built = query(SearchOptions::NONE, "end", &[], &[], false);
    assert_eq!(built.search_str("the end"), vec![4..7]);
}

#[test]
fn text_query_matches_newlines_literally() {
    let built = query(SearchOptions::NONE, "a\nb", &[], &[], false);
    assert_eq!(built.search_str("x a\nb y"), vec![2..5]);
}

#[test]
fn search_icon_constant_is_magnifying_glass() {
    assert_eq!(SEARCH_ICON, ui::IconName::MagnifyingGlass);
}

#[test]
fn search_settings_default_has_all_options_disabled() {
    let settings = SearchSettings::default();
    assert!(!settings.whole_word);
    assert!(!settings.case_sensitive);
    assert!(!settings.include_ignored);
    assert!(!settings.regex);
    assert!(!settings.center_on_match);
    assert!(!settings.search_on_type);
}

#[test]
fn from_settings_default_is_none() {
    assert_eq!(
        SearchOptions::from_settings(&SearchSettings::default()),
        SearchOptions::NONE
    );
}
