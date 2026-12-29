use crate::{snippet_candidate_suffixes, split_words};

#[test]
fn words_split_at_humps_and_separators_but_not_at_digits() {
    let cases: [(&str, &[&str]); 8] = [
        ("", &[]),
        ("foo  bar-baz.Qux", &["foo  ", "bar-", "baz.", "Qux"]),
        ("camelCaseHTTP", &["camel", "Case", "HTTP"]),
        ("aBcD", &["a", "Bc", "D"]),
        ("foo1bar", &["foo1bar"]),
        ("version2Beta", &["version2", "Beta"]),
        ("éclairÉbar", &["éclair", "Ébar"]),
        ("  spaced", &["  ", "spaced"]),
    ];

    for (text, words) in cases {
        assert_eq!(split_words(text).collect::<Vec<_>>(), words, "{text:?}");
    }
}

#[test]
fn snippet_suffixes_follow_the_word_characters_of_the_language() {
    let cases: [(&str, &[&str]); 3] = [
        ("", &[]),
        ("foo_bar", &["bar", "_bar", "foo_bar"]),
        ("abc", &["abc"]),
    ];

    for (text, suffixes) in cases {
        assert_eq!(
            snippet_candidate_suffixes(text, &char::is_alphanumeric).collect::<Vec<_>>(),
            suffixes,
            "{text:?} without the underscore as a word character"
        );
    }
}
