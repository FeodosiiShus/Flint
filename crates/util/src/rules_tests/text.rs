use serde_json::json;

use crate::markdown::{
    MarkdownCodeBlock, MarkdownEscaped, MarkdownInlineCode, generate_heading_slug,
    source_position_from_fragment, split_local_url_fragment,
};
use crate::redact::{is_valid_environment_name, redact_command, should_redact};
use crate::{RangeExt as _, merge_non_null_json_value_into, truncate, truncate_to_byte_limit};

#[test]
fn truncating_by_characters_never_splits_one() {
    for (text, max_chars, expected) in [
        ("hello", 0, ""),
        ("hello", 3, "hel"),
        ("hello", 5, "hello"),
        ("", 3, ""),
        ("héllo", 2, "hé"),
        ("a🦀b", 2, "a🦀"),
    ] {
        assert_eq!(truncate(text, max_chars), expected, "{text:?} {max_chars}");
    }
}

#[test]
fn truncating_by_bytes_stays_below_the_limit() {
    for (text, max_bytes, expected) in [
        ("abc", 10, "abc"),
        ("abcdef", 6, "abcde"),
        ("abc", 1, ""),
        ("abc", 0, ""),
        ("aébc", 3, "a"),
        ("aébc", 4, "aé"),
    ] {
        assert_eq!(
            truncate_to_byte_limit(text, max_bytes),
            expected,
            "{text:?} {max_bytes}"
        );
    }
}

#[test]
fn merging_without_nulls_keeps_what_was_there() {
    for (source, target, expected) in [
        (
            json!({"b": null, "c": 2}),
            json!({"a": 1}),
            json!({"a": 1, "c": 2}),
        ),
        (
            json!({"a": null, "n": {"x": null, "y": 2}}),
            json!({"a": null, "n": {"x": 1}}),
            json!({"a": null, "n": {"x": 1, "y": 2}}),
        ),
        (json!({"a": 1}), json!(5), json!({"a": 1})),
        (json!(7), json!({"a": 1}), json!(7)),
        (json!(null), json!({"a": 1}), json!({"a": 1})),
    ] {
        let mut merged = target.clone();
        merge_non_null_json_value_into(source.clone(), &mut merged);
        assert_eq!(merged, expected, "{source} into {target}");
    }
}

#[test]
#[allow(clippy::reversed_empty_ranges)]
fn ranges_can_be_ordered_and_compared() {
    assert_eq!((5..2).sorted(), 2..5);
    assert_eq!((5..=2).sorted(), 2..=5);
    assert_eq!((2..5).to_inclusive(), 2..=5);
    assert!((0..5).overlaps(&(3..8)));
    assert!(!(0..5).overlaps(&(5..8)));
    assert!(!(2..2).overlaps(&(2..2)));
    assert!((0..=5).overlaps(&(3..8)));
    assert!((0..5).contains_inclusive(&(0..5)));
    assert!(!(0..5).contains_inclusive(&(0..6)));
    assert!(!(1..=5).contains_inclusive(&(0..5)));
}

#[test]
fn variables_that_hold_secrets_are_recognized_by_their_suffix() {
    for (name, expected) in [
        ("API_KEY", true),
        ("MY_TOKEN", true),
        ("DB_PASSWORD", true),
        ("CLIENT_SECRET", true),
        ("PASS", true),
        ("CREDENTIALS", true),
        ("LICENSE", true),
        ("api_key", false),
        ("PASSWORD_FILE", false),
        ("KEYBOARD", false),
        ("", false),
    ] {
        assert_eq!(should_redact(name), expected, "{name}");
    }
}

#[test]
fn only_values_of_secret_variables_are_redacted() {
    for (command, expected) in [
        ("cargo build", "cargo build"),
        ("API_KEY='a b'", r#"API_KEY="[REDACTED]""#),
        (
            "FOO=bar API_KEY=secret BAZ=qux",
            r#"FOO=bar API_KEY="[REDACTED]" BAZ=qux"#,
        ),
        ("PASSWORD_HASH=val", "PASSWORD_HASH=val"),
        ("API_KEY=", "API_KEY="),
        ("A_TOKEN=1\nB=2", "A_TOKEN=\"[REDACTED]\"\nB=2"),
        ("PATH=\"/a b\"", r#"PATH="/a b""#),
    ] {
        assert_eq!(redact_command(command), expected, "{command:?}");
    }
}

#[test]
fn environment_names_cannot_hold_equals_signs_or_control_characters() {
    for (name, expected) in [
        ("A_B_2", true),
        ("with space", true),
        ("日本", true),
        ("", false),
        ("A=B", false),
        ("A\nB", false),
        ("A\0B", false),
    ] {
        assert_eq!(is_valid_environment_name(name), expected, "{name:?}");
    }
}

#[test]
fn heading_slugs_drop_punctuation() {
    for (heading, expected) in [
        ("***", ""),
        ("snake_case_name", "snake_case_name"),
        ("a\tb", "ab"),
        ("ÜBER", "über"),
        ("C++ Guide", "c-guide"),
        ("Hello — World", "hello--world"),
    ] {
        assert_eq!(generate_heading_slug(heading), expected, "{heading:?}");
    }
}

#[test]
fn a_link_with_a_scheme_keeps_its_fragment() {
    for (link, expected) in [
        ("file##x", ("file", Some("#x"))),
        ("file#", ("file", None)),
        ("foo.bar:baz#f", ("foo.bar:baz#f", None)),
        ("foo+bar:baz#f", ("foo+bar:baz#f", None)),
        ("foo_bar:baz#f", ("foo_bar:baz", Some("f"))),
        ("a/b:c#f", ("a/b:c", Some("f"))),
    ] {
        assert_eq!(split_local_url_fragment(link), expected, "{link}");
    }
}

#[test]
fn incomplete_line_fragments_point_at_the_line_start() {
    for (fragment, expected) in [
        ("33:33", Some((32, 32))),
        ("12-14", Some((11, 0))),
        ("L12,4", Some((11, 3))),
        ("L12C", Some((11, 0))),
        ("L12,", Some((11, 0))),
        ("0", None),
        ("L0", None),
        ("l42", None),
        ("", None),
        ("999999999999999999999999", None),
    ] {
        assert_eq!(
            source_position_from_fragment(fragment),
            expected,
            "{fragment:?}"
        );
    }
}

#[test]
fn angle_brackets_are_escaped_as_entities() {
    assert_eq!(MarkdownEscaped("<a>").to_string(), "&lt;a&gt;");
}

#[test]
fn inline_code_is_fenced_longer_than_the_backticks_inside() {
    for (text, expected) in [
        ("", "``"),
        ("a\tb", "`a b`"),
        ("\n", "` `"),
        ("a`b", "``a`b``"),
        ("`a", "`` `a ``"),
        ("a`", "`` a` ``"),
        ("a``b", "```a``b```"),
    ] {
        assert_eq!(MarkdownInlineCode(text).to_string(), expected, "{text:?}");
    }
}

#[test]
fn a_code_block_is_fenced_longer_than_the_backticks_inside() {
    for (tag, text, expected) in [
        ("rust", "fn main() {}", "```rust\nfn main() {}\n```\n"),
        ("", "", "```\n\n```\n"),
        ("text", "``", "```text\n``\n```\n"),
        ("text", "```", "````text\n```\n````\n"),
        ("md", "`````", "``````md\n`````\n``````\n"),
    ] {
        assert_eq!(MarkdownCodeBlock { tag, text }.to_string(), expected);
    }
}
