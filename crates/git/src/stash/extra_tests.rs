use super::*;

macro_rules! stash_index_valid_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(parse_stash_index($input).unwrap(), $expected);
            }
        )*
    };
}

stash_index_valid_cases! {
    stash_index_zero: "stash@{0}" => 0,
    stash_index_one: "stash@{1}" => 1,
    stash_index_forty_two: "stash@{42}" => 42,
    stash_index_leading_zeroes: "stash@{0007}" => 7,
    stash_index_surrounding_whitespace: "  stash@{5}  " => 5,
    stash_index_max: "stash@{18446744073709551615}" => usize::MAX,
}

macro_rules! stash_index_invalid_cases {
    ($($name:ident: $input:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(parse_stash_index($input).is_err());
            }
        )*
    };
}

stash_index_invalid_cases! {
    stash_index_rejects_empty: "",
    stash_index_rejects_plain_number: "0",
    stash_index_rejects_missing_suffix: "stash@{0",
    stash_index_rejects_missing_prefix: "0}",
    stash_index_rejects_double_open: "stash@{{0}",
    stash_index_rejects_double_close: "stash@{0}}",
    stash_index_rejects_negative: "stash@{-1}",
    stash_index_rejects_word: "stash@{not_a_number}",
    stash_index_rejects_empty_braces: "stash@{}",
    stash_index_rejects_inner_spaces: "stash@{ 1 }",
    stash_index_rejects_decimal: "stash@{1.5}",
    stash_index_rejects_overflow: "stash@{18446744073709551616}",
}

macro_rules! stash_message_cases {
    ($($name:ident: $input:expr => ($branch:expr, $message:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(parse_stash_message($input), ($branch, $message));
            }
        )*
    };
}

stash_message_cases! {
    stash_message_wip_branch: "WIP on main: working on feature" => (Some("main"), "working on feature"),
    stash_message_on_branch: "On feature-branch: some changes" => (Some("feature-branch"), "some changes"),
    stash_message_plain: "just a regular message" => (None, "just a regular message"),
    stash_message_empty_branch_wip: "WIP on : empty branch" => (None, "WIP on : empty branch"),
    stash_message_empty_message_wip: "WIP on main: " => (None, "WIP on main: "),
    stash_message_empty_message_on: "On main: " => (None, "On main: "),
    stash_message_missing_separator: "On branch-name:" => (None, "On branch-name:"),
    stash_message_branch_with_slash: "WIP on feature/nested/branch: fix bug" => (Some("feature/nested/branch"), "fix bug"),
    stash_message_colon_inside_message: "On main: fix a: b issue" => (Some("main"), "fix a: b issue"),
    stash_message_nested_wip_in_message: "On main: WIP on other: nested" => (Some("main"), "WIP on other: nested"),
    stash_message_colon_without_space: "WIP on main:no space" => (None, "WIP on main:no space"),
    stash_message_double_space_after_colon: "WIP on main:  padded" => (Some("main"), " padded"),
    stash_message_leading_space_not_recognized: " WIP on main: text" => (None, " WIP on main: text"),
    stash_message_on_alone: "On " => (None, "On "),
    stash_message_wip_alone: "WIP on " => (None, "WIP on "),
    stash_message_empty: "" => (None, ""),
    stash_message_unicode_branch: "WIP on ветка: сообщение" => (Some("ветка"), "сообщение"),
    stash_message_only_on_prefix: "On: text" => (None, "On: text"),
    stash_message_branch_with_spaces: "WIP on my branch: message" => (Some("my branch"), "message"),
}

#[test]
fn stash_line_parses_wip_entry() {
    let line = "stash@{0}\x00abc123\x001234567890\x00WIP on main: test commit";
    let entry = parse_stash_line(line).unwrap();
    assert_eq!(entry.index, 0);
    assert_eq!(entry.message, "test commit");
    assert_eq!(entry.branch, Some("main".to_string()));
    assert_eq!(entry.timestamp, 1234567890);
    assert_eq!(entry.oid, "abc123".parse::<Oid>().unwrap());
}

#[test]
fn stash_line_parses_on_entry_without_branch_prefix() {
    let line = "stash@{3}\x00deadbeef\x00-42\x00On release/1.0: cherry picked";
    let entry = parse_stash_line(line).unwrap();
    assert_eq!(entry.index, 3);
    assert_eq!(entry.branch, Some("release/1.0".to_string()));
    assert_eq!(entry.message, "cherry picked");
    assert_eq!(entry.timestamp, -42);
}

#[test]
fn stash_line_parses_plain_message_without_branch() {
    let line = "stash@{1}\x00deadbeef\x00\x00custom message";
    assert!(parse_stash_line(line).is_err());
}

#[test]
fn stash_line_parses_plain_message_with_zero_timestamp() {
    let line = "stash@{1}\x00deadbeef\x000\x00custom message";
    let entry = parse_stash_line(line).unwrap();
    assert_eq!(entry.branch, None);
    assert_eq!(entry.message, "custom message");
    assert_eq!(entry.timestamp, 0);
}

#[test]
fn stash_line_rejects_too_few_parts() {
    assert!(parse_stash_line("stash@{0}\x00abc123\x00123").is_err());
    assert!(parse_stash_line("stash@{0}").is_err());
    assert!(parse_stash_line("").is_err());
}

#[test]
fn stash_line_rejects_invalid_index() {
    assert!(parse_stash_line("nope\x00abc123\x00123\x00message").is_err());
}

#[test]
fn stash_line_rejects_invalid_oid() {
    assert!(parse_stash_line("stash@{0}\x00nothex\x00123\x00message").is_err());
}

#[test]
fn stash_line_rejects_invalid_timestamp() {
    assert!(parse_stash_line("stash@{0}\x00abc123\x00yesterday\x00message").is_err());
}

#[test]
fn stash_line_allows_nul_inside_message() {
    let line = "stash@{0}\x00abc123\x00123\x00WIP on main: first\x00second";
    let entry = parse_stash_line(line).unwrap();
    assert_eq!(entry.branch, Some("main".to_string()));
    assert_eq!(entry.message, "first\x00second");
}

#[test]
fn stash_from_str_parses_two_entries() {
    let input = "stash@{0}\x00abc123\x001234567890\x00WIP on main: first stash\nstash@{1}\x00def456\x001234567891\x00On feature: second stash";
    let stash = GitStash::from_str(input).unwrap();
    assert_eq!(stash.entries.len(), 2);
    assert_eq!(stash.entries[0].index, 0);
    assert_eq!(stash.entries[0].branch.as_deref(), Some("main"));
    assert_eq!(stash.entries[1].index, 1);
    assert_eq!(stash.entries[1].branch.as_deref(), Some("feature"));
}

#[test]
fn stash_from_str_skips_blank_lines() {
    let input = "\nstash@{0}\x00abc123\x001\x00WIP on main: one\n\n\n";
    let stash = GitStash::from_str(input).unwrap();
    assert_eq!(stash.entries.len(), 1);
    assert_eq!(stash.entries[0].message, "one");
}

#[test]
fn stash_from_str_empty_inputs_return_empty() {
    assert!(GitStash::from_str("").unwrap().entries.is_empty());
    assert!(GitStash::from_str("   ").unwrap().entries.is_empty());
    assert!(GitStash::from_str("\n\t\n").unwrap().entries.is_empty());
}

#[test]
fn stash_from_str_all_invalid_lines_returns_error() {
    let input = "garbage\nalso garbage\n";
    let error = GitStash::from_str(input).unwrap_err();
    assert!(error.to_string().contains("Failed to parse stash entries"));
}

#[test]
fn stash_from_str_ignores_invalid_lines_when_valid_entries_exist() {
    let input = "garbage\nstash@{0}\x00abc123\x001\x00WIP on main: valid\n";
    let stash = GitStash::from_str(input).unwrap();
    assert_eq!(stash.entries.len(), 1);
    assert_eq!(stash.entries[0].message, "valid");
}

#[test]
fn stash_from_str_preserves_entry_order() {
    let input = concat!(
        "stash@{2}\x00aaa\x002\x00third\n",
        "stash@{0}\x00bbb\x000\x00first\n",
        "stash@{1}\x00ccc\x001\x00second\n",
    );
    let stash = GitStash::from_str(input).unwrap();
    let indices: Vec<_> = stash.entries.iter().map(|entry| entry.index).collect();
    assert_eq!(indices, [2, 0, 1]);
}

#[test]
fn stash_from_str_trims_crlf_line_endings() {
    let input = "stash@{0}\x00abc123\x001\x00WIP on main: first\r\nstash@{1}\x00def456\x002\x00On dev: second\r\n";
    let stash = GitStash::from_str(input).unwrap();
    assert_eq!(stash.entries.len(), 2);
    assert_eq!(stash.entries[0].message, "first");
    assert_eq!(stash.entries[1].message, "second");
}

#[test]
fn stash_apply_replaces_entries() {
    let mut target = GitStash::from_str("stash@{0}\x00abc\x001\x00WIP on main: old").unwrap();
    let replacement = GitStash::from_str("stash@{0}\x00def\x002\x00WIP on dev: new").unwrap();
    target.apply(replacement.clone());
    assert_eq!(target, replacement);
}

#[test]
fn stash_apply_default_empties_existing_entries() {
    let mut stash = GitStash::from_str("stash@{0}\x00abc\x001\x00WIP on main: old").unwrap();
    stash.apply(GitStash::default());
    assert!(stash.entries.is_empty());
}

#[test]
fn stash_entry_equality_compares_all_fields() {
    let line = "stash@{0}\x00abc123\x00100\x00WIP on main: message";
    let left = parse_stash_line(line).unwrap();
    let right = parse_stash_line(line).unwrap();
    assert_eq!(left, right);
    let mut different = right;
    different.timestamp += 1;
    assert_ne!(left, different);
}

#[test]
fn stash_line_accepts_sha256_oid() {
    let oid = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let line = format!("stash@{{7}}\x00{oid}\x0099\x00On main: sha256");
    let entry = parse_stash_line(&line).unwrap();
    assert_eq!(entry.index, 7);
    assert_eq!(entry.oid.to_string(), oid);
    assert_eq!(entry.branch.as_deref(), Some("main"));
}

#[test]
fn stash_line_accepts_uppercase_oid() {
    let line = "stash@{0}\x00ABCDEF0123456789ABCDEF0123456789ABCDEF01\x005\x00On main: upper";
    let entry = parse_stash_line(line).unwrap();
    assert_eq!(
        entry.oid.to_string(),
        "abcdef0123456789abcdef0123456789abcdef01"
    );
}
