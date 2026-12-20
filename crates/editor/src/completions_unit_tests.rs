use crate::{snippet_candidate_suffixes, split_words};

macro_rules! split_words_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let words: Vec<&str> = split_words($input).collect();
            assert_eq!(words, $expected);
        }
    };
}

split_words_case!(split_words_empty, "", Vec::<&str>::new());
split_words_case!(split_words_single_word, "foo", vec!["foo"]);
split_words_case!(split_words_camel_case, "fooBar", vec!["foo", "Bar"]);
split_words_case!(split_words_pascal_case, "FooBar", vec!["Foo", "Bar"]);
split_words_case!(split_words_snake_case, "foo_bar", vec!["foo_", "bar"]);
split_words_case!(
    split_words_consecutive_upper_after_lower,
    "fooBAR",
    vec!["foo", "BAR"]
);
split_words_case!(
    split_words_digit_run_does_not_split_letters,
    "foo1bar",
    vec!["foo1bar"]
);
split_words_case!(
    split_words_leading_digits_do_not_split_letters,
    "123abc",
    vec!["123abc"]
);
split_words_case!(
    split_words_space_separates_words,
    "foo bar",
    vec!["foo ", "bar"]
);
split_words_case!(
    split_words_multiple_spaces,
    "foo  bar",
    vec!["foo  ", "bar"]
);
split_words_case!(split_words_hyphen, "foo-bar", vec!["foo-", "bar"]);
split_words_case!(
    split_words_multiple_camel_humps,
    "fooBarBaz",
    vec!["foo", "Bar", "Baz"]
);
split_words_case!(split_words_all_caps_stays_together, "ABC", vec!["ABC"]);
split_words_case!(split_words_alternating_case, "aBcD", vec!["a", "Bc", "D"]);
split_words_case!(
    split_words_unicode_uppercase_splits,
    "fooÉbar",
    vec!["foo", "Ébar"]
);
split_words_case!(
    split_words_camel_acronym,
    "camelCaseHTTP",
    vec!["camel", "Case", "HTTP"]
);
split_words_case!(split_words_letters_space_splits, "a b", vec!["a ", "b"]);
split_words_case!(split_words_single_char, "x", vec!["x"]);
split_words_case!(
    split_words_lower_camel,
    "helloWorld",
    vec!["hello", "World"]
);
split_words_case!(
    split_words_underscore_separators,
    "snake_case_name",
    vec!["snake_", "case_", "name"]
);
split_words_case!(
    split_words_kebab_separators,
    "kebab-case-name",
    vec!["kebab-", "case-", "name"]
);
split_words_case!(split_words_all_caps_word, "ALLCAPS", vec!["ALLCAPS"]);
split_words_case!(
    split_words_digit_then_capital,
    "version2Beta",
    vec!["version2", "Beta"]
);
split_words_case!(
    split_words_dot_before_capital,
    "foo.Bar",
    vec!["foo.", "Bar"]
);
split_words_case!(
    split_words_unicode_lowercase_camel,
    "éclairTest",
    vec!["éclair", "Test"]
);
split_words_case!(
    split_words_leading_spaces_form_word,
    "  spaced",
    vec!["  ", "spaced"]
);
split_words_case!(
    split_words_digit_and_capital_transitions,
    "a1B2",
    vec!["a1", "B2"]
);

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn alnum_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn snippet_words<'a>(text: &'a str, is_word: &'a dyn Fn(char) -> bool) -> Vec<&'a str> {
    snippet_candidate_suffixes(text, is_word).collect()
}

#[test]
fn snippet_suffixes_single_word() {
    assert_eq!(snippet_words("foo", &word_char), vec!["foo"]);
}

#[test]
fn snippet_suffixes_empty_text() {
    assert_eq!(snippet_words("", &word_char), Vec::<&str>::new());
}

#[test]
fn snippet_suffixes_underscore_is_word_char() {
    assert_eq!(snippet_words("foo_bar", &word_char), vec!["foo_bar"]);
}

#[test]
fn snippet_suffixes_underscore_is_non_word_char() {
    assert_eq!(
        snippet_words("foo_bar", &alnum_char),
        vec!["bar", "_bar", "foo_bar"]
    );
}

#[test]
fn snippet_suffixes_hyphen_boundaries() {
    assert_eq!(
        snippet_words("foo-bar", &word_char),
        vec!["bar", "-bar", "foo-bar"]
    );
}

#[test]
fn snippet_suffixes_space_boundaries() {
    assert_eq!(
        snippet_words("foo bar", &word_char),
        vec!["bar", " bar", "foo bar"]
    );
}

#[test]
fn snippet_suffixes_double_space_boundaries() {
    assert_eq!(
        snippet_words("foo  bar", &word_char),
        vec!["bar", " bar", "  bar", "foo  bar"]
    );
}

#[test]
fn snippet_suffixes_dot_boundaries() {
    assert_eq!(
        snippet_words("foo.bar", &word_char),
        vec!["bar", ".bar", "foo.bar"]
    );
}

#[test]
fn snippet_suffixes_word_chars_only_yield_whole_text() {
    assert_eq!(snippet_words("abc123", &word_char), vec!["abc123"]);
}

#[test]
fn snippet_suffixes_camel_case_word_chars_do_not_split() {
    assert_eq!(snippet_words("fooBar", &word_char), vec!["fooBar"]);
}

#[test]
fn snippet_suffixes_multiple_hyphen_words() {
    assert_eq!(
        snippet_words("abc-def", &word_char),
        vec!["def", "-def", "abc-def"]
    );
}

#[test]
fn snippet_suffixes_three_words_with_spaces() {
    assert_eq!(
        snippet_words("one two three", &word_char),
        vec![
            "three",
            " three",
            "two three",
            " two three",
            "one two three"
        ]
    );
}

#[test]
fn snippet_suffixes_underscores_non_word_multiple_words() {
    assert_eq!(
        snippet_words("one_two_three", &alnum_char),
        vec![
            "three",
            "_three",
            "two_three",
            "_two_three",
            "one_two_three"
        ]
    );
}

#[test]
fn snippet_suffixes_multiple_word_underscores_stay_whole() {
    assert_eq!(
        snippet_words("foo_bar_baz", &word_char),
        vec!["foo_bar_baz"]
    );
}

#[test]
fn snippet_suffixes_two_words_underscore_non_word() {
    assert_eq!(
        snippet_words("ab_cd", &alnum_char),
        vec!["cd", "_cd", "ab_cd"]
    );
}

#[test]
fn snippet_suffixes_single_char() {
    assert_eq!(snippet_words("x", &word_char), vec!["x"]);
}

#[test]
fn snippet_suffixes_two_char_word() {
    assert_eq!(snippet_words("ab", &word_char), vec!["ab"]);
}

#[test]
fn snippet_suffixes_shortest_suffix_comes_first() {
    let word: fn(char) -> bool = word_char;
    let suffixes = snippet_words("alpha-beta", &word);
    assert_eq!(suffixes.first(), Some(&"beta"));
    assert_eq!(suffixes.last(), Some(&"alpha-beta"));
}

#[test]
fn snippet_suffixes_lengths_are_non_decreasing() {
    let word: fn(char) -> bool = word_char;
    let suffixes = snippet_words("foo bar baz", &word);
    assert!(
        suffixes
            .windows(2)
            .all(|pair| pair[0].len() <= pair[1].len())
    );
}

#[test]
fn snippet_suffixes_all_end_with_whole_text() {
    let word: fn(char) -> bool = word_char;
    let suffixes = snippet_words("foo_bar", &word);
    assert_eq!(suffixes.last().copied(), Some("foo_bar"));
}

#[test]
fn split_words_iterator_is_reusable_after_collect() {
    let mut words = split_words("fooBar");
    assert_eq!(words.next(), Some("foo"));
    assert_eq!(words.next(), Some("Bar"));
    assert_eq!(words.next(), None);
}

#[test]
fn snippet_suffixes_iterator_yields_suffixes_lazily() {
    let word: fn(char) -> bool = word_char;
    let mut suffixes = snippet_candidate_suffixes("foo-bar", &word);
    assert_eq!(suffixes.next(), Some("bar"));
    assert_eq!(suffixes.next(), Some("-bar"));
    assert_eq!(suffixes.next(), Some("foo-bar"));
    assert_eq!(suffixes.next(), None);
}

#[test]
fn snippet_suffixes_with_no_word_chars_matches_algorithm() {
    let never = |_: char| false;
    let suffixes = snippet_words("abc", &never);
    assert_eq!(suffixes, vec!["c", "bc", "abc"]);
}
