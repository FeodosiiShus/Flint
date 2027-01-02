use super::*;

#[test]
fn a_word_matches_anywhere_in_the_name_ignoring_case() {
    let cases: &[(&str, &str, Option<&[Range<usize>]>)] = &[
        ("feat", "feature/login", Some(&[0..4])),
        ("feat", "my-FEATURE", Some(&[3..7])),
        ("MAIN", "main", Some(&[0..4])),
        ("login", "feature/login", Some(&[8..13])),
        ("ture", "feature/login", Some(&[3..7])),
        ("2", "branch2", Some(&[6..7])),
        ("-", "feature-login", Some(&[7..8])),
        ("fea*log", "feature/login", Some(&[0..3, 8..11])),
        ("feat", "main", None),
        ("main", "feature/login", None),
    ];
    for (pattern, name, expected) in cases {
        assert_eq!(
            BranchesTreeMatcher::new(pattern)
                .match_fragments(name)
                .as_deref(),
            *expected,
            "pattern {pattern:?} on {name:?}"
        );
    }
}

#[test]
fn words_are_split_on_spaces_and_the_longest_fragments_win() {
    let cases: &[(&str, &str, Option<&[Range<usize>]>)] = &[
        ("fea login", "feature/login", Some(&[8..13])),
        ("fea login", "feature/x", Some(&[0..3])),
        ("fea login", "main", None),
        ("fea log", "feature/login", Some(&[0..3])),
        ("feature login", "feature/login", Some(&[0..7])),
        ("feat feature", "feature/login", Some(&[0..7])),
        ("  feature   login  ", "feature/login", Some(&[0..7])),
    ];
    for (pattern, name, expected) in cases {
        assert_eq!(
            BranchesTreeMatcher::new(pattern)
                .match_fragments(name)
                .as_deref(),
            *expected,
            "pattern {pattern:?} on {name:?}"
        );
    }
}

#[test]
fn a_blank_pattern_matches_everything_without_fragments() {
    for pattern in ["", "   "] {
        let matcher = BranchesTreeMatcher::new(pattern);
        assert_eq!(
            matcher.match_fragments("main"),
            Some(Vec::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(matcher.degree_of("main"), NO_MATCH_DEGREE);
    }
}

#[test]
fn a_match_at_the_start_of_the_name_has_a_higher_degree() {
    let matcher = BranchesTreeMatcher::new("main");
    assert!(matcher.degree_of("main") > matcher.degree_of("x-main"));
    assert!(matcher.degree_of("x-main") > matcher.degree_of("zz"));
    assert_eq!(matcher.matching_degree("dev", None), i32::MIN);
}

#[test]
fn several_words_report_the_partial_degree() {
    let matcher = BranchesTreeMatcher::new("ma in");
    let fragments = matcher.match_fragments("main");
    assert_eq!(
        matcher.matching_degree("main", fragments.as_deref()),
        PARTIAL_MATCH_DEGREE
    );
    assert_eq!(matcher.matching_degree("zzz", None), NO_MATCH_DEGREE);
}

#[test]
fn a_pattern_typed_in_the_russian_layout_is_fixed() {
    let cases = [
        ("ьфшт", "main", 0..4),
        ("ауфе", "feature", 0..4),
        ("Ауфе", "Feature", 0..4),
        ("вет", "ветка/фикс", 0..3),
        ("фикс", "ветка/фикс", 6..10),
    ];
    for (query, name, expected) in cases {
        assert_eq!(
            BranchesTreeMatcher::new(query).match_fragments(name),
            Some(vec![expected.clone()]),
            "branches tree, {query:?} on {name:?}"
        );
        assert_eq!(
            QueryMatcher::new(query)
                .match_name(name)
                .map(|found| found.fragments),
            Some(vec![expected]),
            "popup, {query:?} on {name:?}"
        );
    }
}

#[test]
fn every_key_of_the_russian_layout_maps_to_the_key_in_the_same_place() {
    let cases = [
        ("йцукенгшщзхъ", Some("qwertyuiop[]")),
        ("фывапролджэ", Some("asdfghjkl;'")),
        ("ячсмитьбю.", Some("zxcvbnm,./")),
        ("ЙЦУКЕН", Some("QWERTY")),
        ("Ьфшт", Some("Main")),
        ("ьё5", Some("mё5")),
        // Text with a Latin letter or without any letter is what the user meant.
        ("ьabc", None),
        ("main", None),
        ("1234", None),
        (".*/", None),
        ("", None),
    ];
    for (input, expected) in cases {
        assert_eq!(
            fix_layout(input).as_deref(),
            expected,
            "layout of {input:?}"
        );
    }
}

#[test]
fn the_popup_matcher_follows_intellij_word_and_hump_rules() {
    let long = "a".repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH + 1);
    let interrupted = format!("{}x{}", "a".repeat(50), "a".repeat(60));
    let cases = [
        ("f", "reformatCode", true),
        ("fc", "reformatCode", false),
        ("foc", "reformatCode", false),
        ("forc", "reformatCode", true),
        ("mn", "main", false),
        ("fl", "feature/login", true),
        ("l", "feature/login", true),
        ("LOGIN", "feature/login", true),
        ("login", "FEATURE/LOGIN", true),
        ("1", "release-1.2", true),
        ("ьфшт", "dev", false),
        ("main", "", false),
        ("", "", true),
        ("", "main", true),
        ("   ", "main", true),
        // Queries this long are matched as a plain substring.
        (long.as_str(), "aaa", false),
        (long.as_str(), interrupted.as_str(), false),
    ];
    for (query, name, expected) in cases {
        assert_eq!(
            QueryMatcher::new(query).match_name(name).is_some(),
            expected,
            "query {query:?} on {name:?}"
        );
    }
}

#[test]
fn the_popup_matcher_marks_the_matched_characters() {
    let long = "a".repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH + 1);
    let cases: &[(&str, &str, Option<&[Range<usize>]>)] = &[
        ("main", "x-main", Some(&[2..6])),
        ("main ", "main", Some(&[0..4])),
        ("feature", "feature/login", Some(&[0..7])),
        ("feature ", "feature/login", Some(&[0..7])),
        ("  feature  ", "feature/login", Some(&[0..7])),
        (" login", "feature/login", Some(&[8..13])),
        ("LOGIN", "feature/login", Some(&[8..13])),
        ("login", "FEATURE/LOGIN", Some(&[8..13])),
        ("ea", "feature", Some(&[1..3])),
        ("v1.2", "v1.2.3", Some(&[0..4])),
        // A capital in the query is looked for at the start of a word.
        ("aB", "abaB", Some(&[0..1, 3..4])),
        ("fooB", "foobarBaz", Some(&[0..3, 6..7])),
        // A space or a star is a wildcard here, not a separator of words.
        (" fea log ", "feature/login", Some(&[0..3, 8..11])),
        ("fea*log", "feature/login", Some(&[0..3, 8..11])),
        (" fea log ", "feature/x", None),
        (" fea log ", "login", None),
        ("log fea", "feature/login", None),
        ("zzz", "main", None),
        (
            long.as_str(),
            long.as_str(),
            Some(&[0..MAX_CAMEL_HUMP_MATCHING_LENGTH + 1]),
        ),
    ];
    for (query, name, expected) in cases {
        assert_eq!(
            QueryMatcher::new(query)
                .match_name(name)
                .map(|found| found.fragments)
                .as_deref(),
            *expected,
            "query {query:?} on {name:?}"
        );
    }
}

#[test]
fn the_popup_matcher_ranks_closer_matches_higher() {
    let cases = [
        ("main", "main", "x-main"),
        ("main", "main", "main-x"),
        ("main", "main", "MAIN"),
        ("main", "-main", "xmain"),
        ("ab", "ab-x-ab", "xx-ab"),
        ("abcd", "abcd", "a-b-c-d"),
    ];
    for (query, better, worse) in cases {
        let matcher = QueryMatcher::new(query);
        let degree = |name: &str| matcher.match_name(name).map(|found| found.degree);
        assert!(degree(worse).is_some(), "query {query:?} misses {worse:?}");
        assert!(
            degree(better) > degree(worse),
            "query {query:?}: {better:?} should rank above {worse:?}"
        );
    }
}

#[test]
fn a_single_fragment_from_the_start_is_a_full_match() {
    let cases: &[(Option<&[Range<usize>]>, Matching)] = &[
        (Some(&[0..4]), Matching::Full),
        (Some(&[2..4]), Matching::Partial),
        (Some(&[0..1, 3..4]), Matching::Partial),
        (Some(&[]), Matching::Partial),
        (None, Matching::None),
    ];
    for (fragments, expected) in cases {
        assert_eq!(classify(*fragments), *expected, "{fragments:?}");
    }
}

#[test]
fn humps_digits_acronyms_and_ideographs_start_words() {
    let cases = [
        ("camelCase", 0, true),
        ("camelCase", 5, true),
        ("HTTPServer", 3, false),
        ("HTTPServer", 4, true),
        ("item2", 4, true),
        ("feature_login", 8, true),
        ("a-b", 1, false),
        ("a中b", 1, true),
        ("a\u{3400}b", 1, true),
        ("a\u{20000}b", 1, true),
        ("a한b", 1, false),
    ];
    for (text, index, expected) in cases {
        let characters: Vec<char> = text.chars().collect();
        assert_eq!(
            is_word_start(&characters, index),
            expected,
            "{text:?} at {index}"
        );
    }
}

#[test]
fn the_next_word_begins_after_the_current_hump() {
    let cases = [
        ("ab c", 0, 2),
        ("ab c", 2, 3),
        ("ab", 2, 3),
        ("123abc", 0, 3),
        ("HTTPServer", 0, 4),
        ("Server", 0, 6),
    ];
    for (text, start, expected) in cases {
        let characters: Vec<char> = text.chars().collect();
        assert_eq!(
            next_word(&characters, start),
            expected,
            "{text:?} from {start}"
        );
    }
}

#[test]
fn upper_case_letters_skipped_inside_a_word_are_counted() {
    for (text, end, expected) in [("HTTPServer", 4, 3), ("Camel", 5, 0), ("HTTPS", 100, 4)] {
        let characters: Vec<char> = text.chars().collect();
        assert_eq!(
            count_skipped_upper_case_inside_word(&characters, 0, end),
            expected,
            "{text:?}"
        );
    }
}

#[test]
fn case_is_ignored_beyond_ascii() {
    for (left, right, expected) in [
        ('K', 'k', true),
        ('É', 'é', true),
        ('Σ', 'ς', true),
        ('a', 'b', false),
    ] {
        assert_eq!(
            equals_ignore_case(left, right),
            expected,
            "{left:?} and {right:?}"
        );
    }
    // A letter whose upper case is two letters stays as it is.
    assert_eq!(to_upper('ß'), 'ß');
}

#[test]
fn these_characters_separate_words() {
    for separator in [' ', '\t', '_', '-', ':', '+', '.'] {
        assert!(is_word_separator(separator), "{separator:?}");
    }
    assert!(!is_word_separator('/'));
}

#[test]
fn a_character_is_found_from_the_offset_on() {
    let text: Vec<char> = "banana".chars().collect();
    for (character, from, expected) in [('a', 0, Some(1)), ('a', 2, Some(3)), ('z', 0, None)] {
        assert_eq!(
            index_of(&text, character, from),
            expected,
            "{character:?} from {from}"
        );
    }
}

#[test]
fn a_character_is_looked_for_only_inside_the_range() {
    let text: Vec<char> = "a.b".chars().collect();
    let cases = [
        ('.', 0, 3, true),
        ('a', -4, 2, true),
        ('.', 0, 1, false),
        ('.', 1, 1, false),
    ];
    for (character, start, end, expected) in cases {
        assert_eq!(
            contains_char_in_range(&text, character, start, end),
            expected,
            "{character:?} in {start}..{end}"
        );
    }
}

#[test]
fn a_range_joins_the_one_that_starts_where_it_ends() {
    let cases: [(&[Range<usize>], usize, &[Range<usize>]); 3] = [
        (&[4..6], 2, &[2..6]),
        (&[4..6], 0, &[4..6, 0..2]),
        (&[], 3, &[3..5]),
    ];
    for (ranges, from, expected) in cases {
        assert_eq!(
            append_range(ranges.to_vec(), from, 2),
            expected,
            "{ranges:?} from {from}"
        );
    }
}

#[test]
fn positions_outside_the_name_hold_no_character() {
    let text = ['a', 'b'];
    for (index, expected) in [(-1, None), (1, Some('b')), (2, None)] {
        assert_eq!(char_at(&text, index), expected, "at {index}");
    }
    assert!(!is_word_start_at(&text, -1));
    assert!(is_word_start_at(&text, 0));
}

#[test]
fn an_earlier_first_fragment_raises_the_degree() {
    let fragments = 3..5;
    assert_eq!(
        prefer_early_matches(10, std::slice::from_ref(&fragments)),
        10 + MATCH_OFFSET - 3
    );
    assert_eq!(prefer_early_matches(42, &[]), 42);
}

#[test]
fn only_a_space_and_a_star_are_wildcards() {
    for (character, expected) in [(' ', true), ('*', true), ('?', false)] {
        assert_eq!(is_wildcard(character), expected, "{character:?}");
    }
}

#[test]
fn a_pattern_is_read_into_the_facts_the_matching_uses() {
    for (pattern, mixed_case) in [("aB", true), ("ab", false), ("AB", false)] {
        assert_eq!(
            MinusculeMatcher::new(pattern).mixed_case,
            mixed_case,
            "{pattern:?}"
        );
    }
    assert!(MinusculeMatcher::new("a.b").has_dots);
    assert!(!MinusculeMatcher::new("ab").has_dots);
    assert_eq!(MinusculeMatcher::new("ab* ").pattern, ['a', 'b']);
    assert_eq!(MinusculeMatcher::new("ab ").pattern, ['a', 'b', ' ']);
    assert!(MinusculeMatcher::new("ab ").is_trailing_space_pattern());
    assert!(!MinusculeMatcher::new("ab").is_trailing_space_pattern());
    assert_eq!(
        MinusculeMatcher::new("* a * B").meaningful_characters,
        ['a', 'A', 'b', 'B']
    );

    let matcher = MinusculeMatcher::new("A1b");
    for (index, expected) in [(0, true), (1, true), (2, false), (3, false)] {
        assert_eq!(
            matcher.is_upper_case_or_digit(index),
            expected,
            "at {index}"
        );
    }
    for (character, expected) in [('a', true), ('A', true), ('b', false)] {
        assert_eq!(matcher.char_equals(0, character), expected, "{character:?}");
    }
}

#[test]
fn the_degree_of_given_fragments_counts_where_and_how_they_match() {
    let matcher = MinusculeMatcher::new("*main");
    let name: Vec<char> = "main".chars().collect();
    assert_eq!(matcher.matching_degree(&name, false, None), i32::MIN);
    assert_eq!(matcher.matching_degree(&name, false, Some(&[])), 0);
    let fragments = 0..4;
    let whole = Some(std::slice::from_ref(&fragments));
    assert!(
        matcher.matching_degree(&name, true, whole) > matcher.matching_degree(&name, false, whole)
    );
    assert_eq!(matcher.meaningful_chars_match_at(&name, 0), 4);
    let other: Vec<char> = "maxn".chars().collect();
    assert_eq!(matcher.meaningful_chars_match_at(&other, 0), 0);
}
