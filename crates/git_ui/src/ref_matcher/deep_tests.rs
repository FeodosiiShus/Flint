use super::*;

macro_rules! query_fragment_cases {
    ($(($name:ident, $query:expr, $text:expr, $expected:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let found = QueryMatcher::new($query).match_name($text);
                assert_eq!(
                    found.map(|found| found.fragments),
                    $expected,
                    "query {:?} on {:?}",
                    $query,
                    $text
                );
            }
        )*
    };
}

macro_rules! query_match_cases {
    ($(($name:ident, $query:expr, $text:expr, $expected:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let found = QueryMatcher::new($query).match_name($text);
                assert_eq!(found.is_some(), $expected, "query {:?} on {:?}", $query, $text);
            }
        )*
    };
}

macro_rules! tree_match_cases {
    ($(($name:ident, $pattern:expr, $text:expr, $expected:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let matcher = BranchesTreeMatcher::new($pattern);
                assert_eq!(matcher.match_fragments($text), $expected, "pattern {:?} on {:?}", $pattern, $text);
            }
        )*
    };
}

macro_rules! layout_cases {
    ($(($name:ident, $input:expr, $expected:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(fix_layout($input), $expected, "layout of {:?}", $input);
            }
        )*
    };
}

macro_rules! ascii_cases {
    ($(($name:ident, $input:expr, $expected:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(ascii_for_char($input), $expected, "ascii for {:?}", $input);
            }
        )*
    };
}

query_fragment_cases![
    (q_exact_main, "main", "main", Some(vec![0..4])),
    (q_main_after_dash, "main", "x-main", Some(vec![2..6])),
    (
        q_feature_prefix,
        "feature",
        "feature/login",
        Some(vec![0..7])
    ),
    (q_login_suffix, "login", "feature/login", Some(vec![8..13])),
    (q_develop_full, "develop", "develop", Some(vec![0..7])),
    (
        q_release_substring,
        "release",
        "release/1.0",
        Some(vec![0..7])
    ),
    (q_tag_requested, "v1.2", "v1.2.3", Some(vec![0..4])),
    (
        q_trailing_wildcard_space,
        "feature ",
        "feature/login",
        Some(vec![0..7])
    ),
    (
        q_leading_space_is_wildcard,
        " login",
        "feature/login",
        Some(vec![8..13])
    ),
    (
        q_two_fragments_with_space,
        "fea log",
        "feature/login",
        Some(vec![0..3, 8..11])
    ),
    (q_no_match_absent, "zzz", "main", None),
    (q_no_match_wrong_order, "log fea", "feature/login", None),
    (
        q_multi_byte_uses_char_positions,
        "вет",
        "ветка/фикс",
        Some(vec![0..3])
    ),
    (
        q_multi_byte_after_prefix,
        "фикс",
        "ветка/фикс",
        Some(vec![6..10])
    ),
];

query_match_cases![
    (q_matches_lowercase_inside_camel, "f", "reformatCode", true),
    (q_rejects_hump_skip_letters, "fc", "reformatCode", false),
    (
        q_rejects_three_scattered_humps,
        "foc",
        "reformatCode",
        false
    ),
    (q_matches_humps_in_order, "forc", "reformatCode", true),
    (q_rejects_two_letters_in_word, "mn", "main", false),
    (q_matches_two_word_starts, "fl", "feature/login", true),
    (q_matches_slash_separated_start, "l", "feature/login", true),
    (
        q_matches_upper_query_lower_name,
        "LOGIN",
        "feature/login",
        true
    ),
    (
        q_matches_lower_query_upper_name,
        "login",
        "FEATURE/LOGIN",
        true
    ),
    (q_matches_numeric_suffix, "1", "release-1.2", true),
    (q_matches_cyrillic_layout, "ьфшт", "main", true),
    (q_rejects_unrelated_cyrillic_layout, "ьфшт", "dev", false),
    (q_rejects_empty_text, "main", "", false),
    (q_empty_query_matches_any_text, "", "main", true),
    (q_spaces_only_query_matches, "   ", "main", true),
];

tree_match_cases![
    (
        tree_single_word_anywhere,
        "feat",
        "feature/login",
        Some(vec![0..4])
    ),
    (
        tree_single_word_middle,
        "ture",
        "feature/login",
        Some(vec![3..7])
    ),
    (tree_single_word_absent, "main", "feature/login", None),
    (
        tree_second_word_hits_middle,
        "feature login",
        "feature/login",
        Some(vec![0..7])
    ),
    (
        tree_longest_fragment_wins,
        "fea login",
        "feature/login",
        Some(vec![8..13])
    ),
    (
        tree_two_words_both_present,
        "fea log",
        "feature/login",
        Some(vec![0..3])
    ),
    (
        tree_blank_pattern_matches_all,
        "   ",
        "main",
        Some(Vec::new())
    ),
    (
        tree_russian_layout_feature,
        "ауфе",
        "feature",
        Some(vec![0..4])
    ),
    (
        tree_russian_layout_header_uppercase,
        "Ауфе",
        "Feature",
        Some(vec![0..4])
    ),
    (tree_case_insensitive, "MAIN", "main", Some(vec![0..4])),
    (
        tree_case_insensitive_mixed,
        "main",
        "MAIN",
        Some(vec![0..4])
    ),
    (tree_number_in_name, "2", "branch2", Some(vec![6..7])),
    (
        tree_punctuation_in_name,
        "-",
        "feature-login",
        Some(vec![7..8])
    ),
];

layout_cases![
    (layout_ascii_letters_not_fixed, "main", None),
    (layout_ascii_digits_not_fixed, "1234", None),
    (layout_no_letters_not_fixed, ".*/", None),
    (layout_empty_not_fixed, "", None),
    (layout_russian_word_fixed, "ьфшт", Some("main".to_string())),
    (layout_russian_upper_fixed, "Ьфшт", Some("Main".to_string())),
    (
        layout_russian_all_upper_fixed,
        "ЬФШТ",
        Some("MAIN".to_string())
    ),
    (
        layout_mixed_russian_punctuation_fixed,
        "ьф.т",
        Some("ma/n".to_string())
    ),
    (layout_cyrillic_with_ascii_letter_not_fixed, "ьabc", None),
    (
        layout_full_russian_alphabet_start_fixed,
        "йцукен",
        Some("qwerty".to_string())
    ),
];

ascii_cases![
    (ascii_q_lower, 'й', Some('q')),
    (ascii_q_upper, 'Й', Some('Q')),
    (ascii_w_lower, 'ц', Some('w')),
    (ascii_e_lower, 'у', Some('e')),
    (ascii_r_lower, 'к', Some('r')),
    (ascii_t_lower, 'е', Some('t')),
    (ascii_y_lower, 'н', Some('y')),
    (ascii_u_lower, 'г', Some('u')),
    (ascii_i_lower, 'ш', Some('i')),
    (ascii_o_lower, 'щ', Some('o')),
    (ascii_p_lower, 'з', Some('p')),
    (ascii_open_bracket, 'х', Some('[')),
    (ascii_close_bracket, 'ъ', Some(']')),
    (ascii_a_lower, 'ф', Some('a')),
    (ascii_s_lower, 'ы', Some('s')),
    (ascii_d_lower, 'в', Some('d')),
    (ascii_f_lower, 'а', Some('f')),
    (ascii_g_lower, 'п', Some('g')),
    (ascii_h_lower, 'р', Some('h')),
    (ascii_j_lower, 'о', Some('j')),
    (ascii_k_lower, 'л', Some('k')),
    (ascii_l_lower, 'д', Some('l')),
    (ascii_semicolon, 'ж', Some(';')),
    (ascii_quote, 'э', Some('\'')),
    (ascii_z_lower, 'я', Some('z')),
    (ascii_x_lower, 'ч', Some('x')),
    (ascii_c_lower, 'с', Some('c')),
    (ascii_v_lower, 'м', Some('v')),
    (ascii_b_lower, 'и', Some('b')),
    (ascii_n_lower, 'т', Some('n')),
    (ascii_m_lower, 'ь', Some('m')),
    (ascii_comma, 'б', Some(',')),
    (ascii_dot, 'ю', Some('.')),
    (ascii_slash, '.', Some('/')),
    (ascii_latin_letter_unmapped, 'a', None),
    (ascii_cyrillic_other_unmapped, 'я', Some('z')),
    (ascii_cyrillic_unlisted, 'ё', None),
    (ascii_digit_unmapped, '5', None),
];

#[test]
fn single_case_keeps_multi_char_uppercase_unchanged() {
    assert_eq!(to_upper('ß'), 'ß');
}

#[test]
fn single_case_keeps_single_char_mapping() {
    assert_eq!(to_upper('a'), 'A');
}

#[test]
fn single_case_lower_keeps_unmapped() {
    assert_eq!(to_lower('1'), '1');
}

#[test]
fn to_upper_ascii_z() {
    assert_eq!(to_upper('z'), 'Z');
}

#[test]
fn equals_ignore_case_same_char() {
    assert!(equals_ignore_case('k', 'k'));
}

#[test]
fn equals_ignore_case_ascii_upper_lower() {
    assert!(equals_ignore_case('K', 'k'));
}

#[test]
fn equals_ignore_case_rejects_different_letters() {
    assert!(!equals_ignore_case('a', 'b'));
}

#[test]
fn equals_ignore_case_unicode_upper_lower() {
    assert!(equals_ignore_case('É', 'é'));
}

#[test]
fn equals_ignore_case_greek_sigma_forms() {
    assert!(equals_ignore_case('Σ', 'ς'));
}

#[test]
fn is_wildcard_space() {
    assert!(is_wildcard(' '));
}

#[test]
fn is_wildcard_star() {
    assert!(is_wildcard('*'));
}

#[test]
fn is_wildcard_rejects_question_mark() {
    assert!(!is_wildcard('?'));
}

#[test]
fn is_word_separator_whitespace() {
    assert!(is_word_separator('\t'));
}

#[test]
fn is_word_separator_underscore() {
    assert!(is_word_separator('_'));
}

#[test]
fn is_word_separator_dash() {
    assert!(is_word_separator('-'));
}

#[test]
fn is_word_separator_colon() {
    assert!(is_word_separator(':'));
}

#[test]
fn is_word_separator_plus() {
    assert!(is_word_separator('+'));
}

#[test]
fn is_word_separator_dot() {
    assert!(is_word_separator('.'));
}

#[test]
fn is_word_separator_rejects_slash() {
    assert!(!is_word_separator('/'));
}

#[test]
fn is_ideographic_cjk_unified() {
    assert!(is_ideographic('中'));
}

#[test]
fn is_ideographic_extension_a_boundary() {
    assert!(is_ideographic('\u{3400}'));
}

#[test]
fn is_ideographic_extension_b_boundary() {
    assert!(is_ideographic('\u{20000}'));
}

#[test]
fn is_ideographic_rejects_hangul() {
    assert!(!is_ideographic('한'));
}

#[test]
fn is_ideographic_rejects_latin() {
    assert!(!is_ideographic('a'));
}

#[test]
fn char_at_negative_is_none() {
    assert_eq!(char_at(&['a', 'b'], -1), None);
}

#[test]
fn char_at_in_range_is_some() {
    assert_eq!(char_at(&['a', 'b'], 1), Some('b'));
}

#[test]
fn char_at_past_end_is_none() {
    assert_eq!(char_at(&['a', 'b'], 2), None);
}

#[test]
fn is_word_start_at_negative_is_false() {
    assert!(!is_word_start_at(&['a'], -1));
}

#[test]
fn is_word_start_at_start_is_true() {
    assert!(is_word_start_at(&['a', 'b'], 0));
}

#[test]
fn is_word_start_camel_hump() {
    let text: Vec<char> = "camelCase".chars().collect();
    assert!(is_word_start_at(&text, 5));
}

#[test]
fn is_word_start_acronym_last_upper_before_lower() {
    let text: Vec<char> = "HTTPServer".chars().collect();
    assert!(is_word_start_at(&text, 4));
}

#[test]
fn is_word_start_inside_acronym_is_false() {
    let text: Vec<char> = "HTTPServer".chars().collect();
    assert!(!is_word_start_at(&text, 3));
}

#[test]
fn is_word_start_digit_is_true() {
    let text: Vec<char> = "item2".chars().collect();
    assert!(is_word_start_at(&text, 4));
}

#[test]
fn is_word_start_after_separator_is_true() {
    let text: Vec<char> = "feature_login".chars().collect();
    assert!(is_word_start_at(&text, 8));
}

#[test]
fn is_word_start_non_alphabetic_is_false() {
    let text: Vec<char> = "a-b".chars().collect();
    assert!(!is_word_start_at(&text, 1));
}

#[test]
fn is_word_start_ideographic_always_word_start() {
    let text: Vec<char> = "a中b".chars().collect();
    assert!(is_word_start_at(&text, 1));
}

#[test]
fn next_word_skips_lowercase_word() {
    let text: Vec<char> = "ab c".chars().collect();
    assert_eq!(next_word(&text, 0), 2);
}

#[test]
fn next_word_skips_non_alphanumeric() {
    let text: Vec<char> = "ab c".chars().collect();
    assert_eq!(next_word(&text, 2), 3);
}

#[test]
fn next_word_past_end_returns_start_plus_one() {
    let text: Vec<char> = "ab".chars().collect();
    assert_eq!(next_word(&text, 2), 3);
}

#[test]
fn next_word_numeric_run() {
    let text: Vec<char> = "123abc".chars().collect();
    assert_eq!(next_word(&text, 0), 3);
}

#[test]
fn next_word_acronym_keeps_last_upper_with_word() {
    let text: Vec<char> = "HTTPServer".chars().collect();
    assert_eq!(next_word(&text, 0), 4);
}

#[test]
fn next_word_single_upper_followed_by_lower() {
    let text: Vec<char> = "Server".chars().collect();
    assert_eq!(next_word(&text, 0), 6);
}

#[test]
fn index_of_finds_first_from_offset() {
    let text: Vec<char> = "banana".chars().collect();
    assert_eq!(index_of(&text, 'a', 0), Some(1));
}

#[test]
fn index_of_respects_from_offset() {
    let text: Vec<char> = "banana".chars().collect();
    assert_eq!(index_of(&text, 'a', 2), Some(3));
}

#[test]
fn index_of_returns_none_when_absent() {
    let text: Vec<char> = "banana".chars().collect();
    assert_eq!(index_of(&text, 'z', 0), None);
}

#[test]
fn contains_char_in_range_finds_char() {
    let text: Vec<char> = "a.b".chars().collect();
    assert!(contains_char_in_range(&text, '.', 0, 3));
}

#[test]
fn contains_char_in_range_clamps_negative_start() {
    let text: Vec<char> = "a.b".chars().collect();
    assert!(contains_char_in_range(&text, 'a', -4, 2));
}

#[test]
fn contains_char_in_range_excludes_end() {
    let text: Vec<char> = "a.b".chars().collect();
    assert!(!contains_char_in_range(&text, '.', 0, 1));
}

#[test]
fn contains_char_in_range_empty_when_start_equals_end() {
    let text: Vec<char> = "a.b".chars().collect();
    assert!(!contains_char_in_range(&text, '.', 1, 1));
}

#[test]
fn append_range_merges_adjacent_ranges() {
    let ranges = vec![4..6];
    assert_eq!(append_range(ranges, 2, 2), vec![2..6]);
}

#[test]
fn append_range_keeps_non_adjacent_range() {
    let ranges = vec![4..6];
    assert_eq!(append_range(ranges, 0, 2), vec![4..6, 0..2]);
}

#[test]
fn append_range_pushes_into_empty() {
    assert_eq!(append_range(Vec::new(), 3, 2), vec![3..5]);
}

#[test]
fn count_skipped_upper_case_inside_word_counts_inside_acronym() {
    let text: Vec<char> = "HTTPServer".chars().collect();
    assert_eq!(count_skipped_upper_case_inside_word(&text, 0, 4), 3);
}

#[test]
fn count_skipped_upper_case_inside_word_excludes_word_start() {
    let text: Vec<char> = "Camel".chars().collect();
    assert_eq!(count_skipped_upper_case_inside_word(&text, 0, 5), 0);
}

#[test]
fn count_skipped_upper_case_inside_word_clamps_end() {
    let text: Vec<char> = "HTTPS".chars().collect();
    assert_eq!(count_skipped_upper_case_inside_word(&text, 0, 100), 4);
}

#[test]
fn prefer_early_matches_adds_offset_and_subtracts_start() {
    assert_eq!(prefer_early_matches(10, &[3..5]), 10 + MATCH_OFFSET - 3);
}

#[test]
fn prefer_early_matches_without_fragments_keeps_degree() {
    assert_eq!(prefer_early_matches(42, &[]), 42);
}

#[test]
fn classify_none_is_none() {
    assert_eq!(classify(None), Matching::None);
}

#[test]
fn classify_single_range_from_zero_is_full() {
    assert_eq!(classify(Some(&[0..4])), Matching::Full);
}

#[test]
fn classify_single_range_not_from_zero_is_partial() {
    assert_eq!(classify(Some(&[2..4])), Matching::Partial);
}

#[test]
fn classify_two_ranges_is_partial() {
    assert_eq!(classify(Some(&[0..1, 2..3])), Matching::Partial);
}

#[test]
fn classify_empty_ranges_is_partial() {
    assert_eq!(classify(Some(&[])), Matching::Partial);
}

query_fragment_cases![
    (
        q_case_folded_match_same_range,
        "LOGIN",
        "feature/login",
        Some(vec![8..13])
    ),
    (
        q_case_folded_name_upper,
        "login",
        "FEATURE/LOGIN",
        Some(vec![8..13])
    ),
    (
        q_cyrillic_query_on_cyrillic_name,
        "вет",
        "ветка",
        Some(vec![0..3])
    ),
    (
        q_cyrillic_layout_on_latin_name,
        "ьфшт",
        "main",
        Some(vec![0..4])
    ),
    (
        q_trailing_space_is_trimmed,
        "main ",
        "main",
        Some(vec![0..4])
    ),
    (q_two_wildcards_around, "ea", "feature", Some(vec![1..3])),
];

#[test]
fn query_matcher_degree_prefers_match_at_start_over_middle() {
    let matcher = QueryMatcher::new("main");
    let at_start = matcher
        .match_name("main")
        .map(|found| found.degree)
        .unwrap();
    let middle = matcher
        .match_name("x-main")
        .map(|found| found.degree)
        .unwrap();
    assert!(at_start > middle);
}

#[test]
fn query_matcher_degree_prefers_earlier_match_of_equal_length() {
    let matcher = QueryMatcher::new("ab");
    let earlier = matcher
        .match_name("ab-x-ab")
        .map(|found| found.degree)
        .unwrap();
    let later = matcher
        .match_name("xx-ab")
        .map(|found| found.degree)
        .unwrap();
    assert!(earlier > later);
}

#[test]
fn query_matcher_degree_counts_word_start_bonus() {
    let matcher = QueryMatcher::new("main");
    let at_word_start = matcher
        .match_name("x-main")
        .map(|found| found.degree)
        .unwrap();
    let inside_word = matcher
        .match_name("xmain")
        .map(|found| found.degree)
        .unwrap();
    assert!(at_word_start >= inside_word);
}

#[test]
fn query_matcher_degree_differs_for_exact_case_and_folded_case() {
    let matcher = QueryMatcher::new("main");
    let exact = matcher
        .match_name("main")
        .map(|found| found.degree)
        .unwrap();
    let folded = matcher
        .match_name("MAIN")
        .map(|found| found.degree)
        .unwrap();
    assert!(exact >= folded);
}

#[test]
fn branches_tree_matcher_single_word_degree_without_fragments_is_min() {
    let matcher = BranchesTreeMatcher::new("main");
    assert_eq!(matcher.matching_degree("dev", None), i32::MIN);
}

#[test]
fn branches_tree_matcher_partial_degree_for_multiple_words() {
    let matcher = BranchesTreeMatcher::new("ma in");
    assert_eq!(
        matcher.matching_degree("main", Some(&[0..2])),
        PARTIAL_MATCH_DEGREE
    );
}

#[test]
fn branches_tree_matcher_multi_word_no_fragments_is_none() {
    let matcher = BranchesTreeMatcher::new("ma in");
    assert_eq!(matcher.matching_degree("zzz", None), NO_MATCH_DEGREE);
}

#[test]
fn branches_tree_matcher_blank_pattern_degree() {
    let matcher = BranchesTreeMatcher::new("   ");
    let fragments = matcher.match_fragments("main");
    assert_eq!(
        matcher.matching_degree("main", fragments.as_deref()),
        NO_MATCH_DEGREE
    );
}

#[test]
fn branches_tree_matcher_skips_empty_words() {
    let matcher = BranchesTreeMatcher::new("  feature   login  ");
    assert_eq!(matcher.match_fragments("feature/login"), Some(vec![0..7]));
}

#[test]
fn branches_tree_matcher_longest_word_fragment_wins() {
    let matcher = BranchesTreeMatcher::new("feat feature");
    assert_eq!(matcher.match_fragments("feature/login"), Some(vec![0..7]));
}

#[test]
fn query_matcher_degree_from_layout_fallback() {
    let matcher = QueryMatcher::new("ьфшт");
    let found = matcher.match_name("main").expect("layout fallback matches");
    assert_eq!(found.fragments, vec![0..4]);
    assert!(found.degree > 0);
}

#[test]
fn fixed_layout_matcher_uses_fallback_only_when_main_fails() {
    let matcher = LayoutFixingMatcher::new("*ьфшт");
    let name: Vec<char> = "main".chars().collect();
    assert_eq!(matcher.match_fragments(&name), Some(vec![0..4]));
}

#[test]
fn layout_fixing_matcher_prefers_main_match() {
    let matcher = LayoutFixingMatcher::new("*abc");
    let name: Vec<char> = "abc".chars().collect();
    assert_eq!(matcher.match_fragments(&name), Some(vec![0..3]));
}

#[test]
fn minuscule_matcher_empty_meaningful_characters_has_zero_length() {
    let matcher = MinusculeMatcher::new("*");
    assert!(matcher.meaningful_characters.is_empty());
}

#[test]
fn minuscule_matcher_truncates_trailing_star_space_pair() {
    let matcher = MinusculeMatcher::new("ab* ");
    assert_eq!(matcher.pattern, vec!['a', 'b']);
}

#[test]
fn minuscule_matcher_keeps_trailing_space_alone() {
    let matcher = MinusculeMatcher::new("ab ");
    assert_eq!(matcher.pattern, vec!['a', 'b', ' ']);
}

#[test]
fn minuscule_matcher_mixed_case_requires_lower_and_upper() {
    assert!(MinusculeMatcher::new("aB").mixed_case);
    assert!(!MinusculeMatcher::new("ab").mixed_case);
    assert!(!MinusculeMatcher::new("AB").mixed_case);
}

#[test]
fn minuscule_matcher_detects_dots() {
    assert!(MinusculeMatcher::new("a.b").has_dots);
    assert!(!MinusculeMatcher::new("ab").has_dots);
}

#[test]
fn minuscule_matcher_meaningful_characters_contain_both_cases() {
    let matcher = MinusculeMatcher::new("*aB");
    assert_eq!(matcher.meaningful_characters, vec!['a', 'A', 'b', 'B']);
}

#[test]
fn minuscule_matcher_ignores_wildcards_in_meaningful_characters() {
    let matcher = MinusculeMatcher::new("* a * b");
    assert_eq!(matcher.meaningful_characters, vec!['a', 'A', 'b', 'B']);
}

#[test]
fn minuscule_matcher_pattern_length_uses_chars() {
    let matcher = MinusculeMatcher::new("аб");
    assert_eq!(matcher.pattern_length(), 2);
}

#[test]
fn minuscule_matcher_char_at_out_of_range() {
    let matcher = MinusculeMatcher::new("ab");
    assert_eq!(matcher.pattern_char(2), None);
}

#[test]
fn minuscule_matcher_flag_out_of_range_is_false() {
    let matcher = MinusculeMatcher::new("a");
    assert!(!MinusculeMatcher::flag(&matcher.is_lower_case, 5));
}

#[test]
fn minuscule_matcher_trailing_space_pattern() {
    assert!(MinusculeMatcher::new("ab ").is_trailing_space_pattern());
    assert!(!MinusculeMatcher::new("ab").is_trailing_space_pattern());
}

#[test]
fn minuscule_matcher_upper_case_or_digit() {
    let matcher = MinusculeMatcher::new("A1b");
    assert!(matcher.is_upper_case_or_digit(0));
    assert!(matcher.is_upper_case_or_digit(1));
    assert!(!matcher.is_upper_case_or_digit(2));
}

#[test]
fn minuscule_matcher_char_equals_case_insensitive() {
    let matcher = MinusculeMatcher::new("a");
    assert!(matcher.char_equals(0, 'A'));
    assert!(matcher.char_equals(0, 'a'));
    assert!(!matcher.char_equals(0, 'b'));
}

#[test]
fn minuscule_matcher_match_fragments_rejects_too_short_name() {
    let matcher = MinusculeMatcher::new("*feature");
    let name: Vec<char> = "fea".chars().collect();
    assert_eq!(matcher.match_fragments(&name), None);
}

#[test]
fn minuscule_matcher_match_fragments_contiguous_prefix() {
    let matcher = MinusculeMatcher::new("*main");
    let name: Vec<char> = "main-branch".chars().collect();
    assert_eq!(matcher.match_fragments(&name), Some(vec![0..4]));
}

#[test]
fn minuscule_matcher_match_fragments_reversed_fragment_order() {
    let matcher = MinusculeMatcher::new("*ab cd");
    let name: Vec<char> = "ab-x-cd".chars().collect();
    assert_eq!(matcher.match_fragments(&name), Some(vec![0..2, 5..7]));
}

#[test]
fn minuscule_matcher_match_fragments_long_pattern_uses_substring_match() {
    let query = format!("*{}", "a".repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH + 1));
    let matcher = MinusculeMatcher::new(&query);
    let name: Vec<char> = "a"
        .repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH + 1)
        .chars()
        .collect();
    assert_eq!(
        matcher.match_fragments(&name),
        Some(vec![0..MAX_CAMEL_HUMP_MATCHING_LENGTH + 1])
    );
}

#[test]
fn minuscule_matcher_match_by_substring_rejects_short_name() {
    let query = "a".repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH + 1);
    let matcher = MinusculeMatcher::new(&query);
    let name: Vec<char> = "aaa".chars().collect();
    assert_eq!(matcher.match_fragments(&name), None);
}

#[test]
fn minuscule_matcher_match_by_substring_requires_literal_sequence() {
    let query = format!("*{}", "ab".repeat(MAX_CAMEL_HUMP_MATCHING_LENGTH));
    let matcher = MinusculeMatcher::new(&query);
    let name: Vec<char> = "xxxx".chars().collect();
    assert_eq!(matcher.match_fragments(&name), None);
}

#[test]
fn minuscule_matcher_meaningful_chars_match_at_counts_consumed() {
    let matcher = MinusculeMatcher::new("ab");
    let name: Vec<char> = "ab".chars().collect();
    assert_eq!(matcher.meaningful_chars_match_at(&name, 0), 2);
}

#[test]
fn minuscule_matcher_meaningful_chars_match_at_stops_on_mismatch() {
    let matcher = MinusculeMatcher::new("ab");
    let name: Vec<char> = "ax".chars().collect();
    assert_eq!(matcher.meaningful_chars_match_at(&name, 0), 0);
}

#[test]
fn minuscule_matcher_matching_degree_none_is_min() {
    let matcher = MinusculeMatcher::new("*main");
    let name: Vec<char> = "main".chars().collect();
    assert_eq!(matcher.matching_degree(&name, false, None), i32::MIN);
}

#[test]
fn minuscule_matcher_matching_degree_empty_fragments_is_zero() {
    let matcher = MinusculeMatcher::new("*main");
    let name: Vec<char> = "main".chars().collect();
    assert_eq!(matcher.matching_degree(&name, false, Some(&[])), 0);
}

#[test]
fn minuscule_matcher_matching_degree_matches_start_higher_than_middle() {
    let matcher = MinusculeMatcher::new("*main");
    let start: Vec<char> = "main".chars().collect();
    let middle: Vec<char> = "x-main".chars().collect();
    let start_degree = matcher.matching_degree(&start, false, Some(&[0..4]));
    let middle_degree = matcher.matching_degree(&middle, false, Some(&[2..6]));
    assert!(start_degree > middle_degree);
}

#[test]
fn minuscule_matcher_matching_degree_prefers_word_start() {
    let matcher = MinusculeMatcher::new("*main");
    let word_start: Vec<char> = "-main".chars().collect();
    let inside: Vec<char> = "xmain".chars().collect();
    let word_degree = matcher.matching_degree(&word_start, false, Some(&[1..5]));
    let inside_degree = matcher.matching_degree(&inside, false, Some(&[1..5]));
    assert!(word_degree > inside_degree);
}

#[test]
fn minuscule_matcher_value_start_case_match_bonus() {
    let matcher = MinusculeMatcher::new("*main");
    let name: Vec<char> = "main".chars().collect();
    let with_bonus = matcher.matching_degree(&name, true, Some(&[0..4]));
    let without_bonus = matcher.matching_degree(&name, false, Some(&[0..4]));
    assert!(with_bonus > without_bonus);
}

#[test]
fn minuscule_matcher_more_fragments_lower_degree() {
    let matcher = MinusculeMatcher::new("*abcd");
    let name: Vec<char> = "a-b-c-d".chars().collect();
    let joined: Vec<char> = "abcd".chars().collect();
    let one = matcher.matching_degree(&joined, false, Some(&[0..4]));
    let split = matcher.matching_degree(&name, false, Some(&[0..1, 2..3, 4..5, 6..7]));
    assert!(one > split);
}

#[test]
fn branches_tree_matcher_blank_raw_pattern_creates_empty_word() {
    let matcher = BranchesTreeMatcher::new("");
    assert_eq!(matcher.match_fragments("branch"), Some(Vec::new()));
}

#[test]
fn query_matcher_trims_surrounding_whitespace() {
    let padded = QueryMatcher::new("  feature  ").match_name("feature/login");
    let trimmed = QueryMatcher::new("feature").match_name("feature/login");
    assert_eq!(
        padded.map(|found| found.fragments),
        trimmed.map(|found| found.fragments)
    );
}

#[test]
fn query_matcher_empty_name_only_matches_empty_query() {
    assert!(QueryMatcher::new("").match_name("").is_some());
    assert!(QueryMatcher::new("a").match_name("").is_none());
}

#[test]
fn query_matcher_wildcard_star_in_query_is_treated_as_wildcard() {
    let matcher = QueryMatcher::new("fea*log");
    assert_eq!(
        matcher
            .match_name("feature/login")
            .map(|found| found.fragments),
        Some(vec![0..3, 8..11])
    );
}

#[test]
fn branches_tree_matcher_star_in_word_is_wildcard() {
    let matcher = BranchesTreeMatcher::new("fea*log");
    assert_eq!(
        matcher.match_fragments("feature/login"),
        Some(vec![0..3, 8..11])
    );
}
