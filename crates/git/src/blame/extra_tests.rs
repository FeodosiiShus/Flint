use time::{OffsetDateTime, UtcOffset};

use super::*;

const SHA_A: &str = "6ad46b5257ba16d12c5ca9f0d4900320959df7f4";
const SHA_B: &str = "486c2409237a2c627230589e567024a96751d475";
const SHA_C: &str = "4aaba34cb86b12f3a749dd6ddbf185de88de6527";
const ZERO_SHA: &str = "0000000000000000000000000000000000000000";

macro_rules! unquote_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(unquote_git_path($input), $expected);
            }
        )*
    };
}

unquote_cases! {
    unquote_plain_path: "plain file.txt" => "plain file.txt",
    unquote_simple_quoted: r#""file.txt""# => "file.txt",
    unquote_escaped_quote: r#""a\"b""# => "a\"b",
    unquote_escaped_backslash: r#""a\\b""# => r#"a\b"#,
    unquote_bell_escape: r#""a\ab""# => "a\u{7}b",
    unquote_backspace_escape: r#""a\bb""# => "a\u{8}b",
    unquote_formfeed_escape: r#""a\fb""# => "a\u{c}b",
    unquote_newline_escape: r#""a\nb""# => "a\nb",
    unquote_carriage_return_escape: r#""a\rb""# => "a\rb",
    unquote_tab_escape: r#""a\tb""# => "a\tb",
    unquote_vertical_tab_escape: r#""a\vb""# => "a\u{b}b",
    unquote_octal_single_digit: r#""\1""# => "\u{1}",
    unquote_octal_two_digits: r#""\12""# => "\n",
    unquote_octal_three_digits: r#""\101""# => "A",
    unquote_octal_non_octal_digit_stops: r#""\18""# => "\u{1}8",
    unquote_octal_invalid_utf8_replaced: r#""\377""# => "\u{fffd}",
    unquote_octal_overflow_stops: r#""\400""# => " 0",
    unquote_unknown_escape_keeps_char: r#""a\qb""# => "aqb",
    unquote_trailing_backslash_dropped: r#""abc\""# => "abc",
    unquote_unmatched_open_quote: r#""abc"# => r#""abc"#,
    unquote_unmatched_close_quote: r#"abc""# => r#"abc""#,
    unquote_unquoted_backslashes_preserved: r#"a\nb"# => r#"a\nb"#,
    unquote_unicode_quoted: r#""ürlich.txt""# => "ürlich.txt",
    unquote_empty_quoted: r#""""# => "",
    unquote_quotes_without_escape_preserved: r#""a"b""# => r#"a"b"#,
}

#[test]
fn blame_entry_from_line_computes_single_line_range() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    assert_eq!(entry.sha.to_string(), SHA_A);
    assert_eq!(entry.original_line_number, 1);
    assert_eq!(entry.range, 0..1);
    assert_eq!(entry.filename, "");
    assert_eq!(entry.author, None);
    assert!(!entry.boundary);
}

#[test]
fn blame_entry_from_line_computes_offset_range() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 10 5 3")).unwrap();
    assert_eq!(entry.original_line_number, 10);
    assert_eq!(entry.range, 4..7);
}

#[test]
fn blame_entry_from_line_zero_final_line_saturates() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 0 2")).unwrap();
    assert_eq!(entry.range, 0..2);
}

#[test]
fn blame_entry_from_line_zero_count_yields_empty_range() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 4 8 0")).unwrap();
    assert_eq!(entry.range, 7..7);
}

#[test]
fn blame_entry_from_line_accepts_short_sha() {
    let entry = BlameEntry::new_from_blame_line("abc1234 1 1 1").unwrap();
    assert_eq!(entry.sha.display_short(), "abc1234");
}

#[test]
fn blame_entry_from_line_accepts_sha256() {
    let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let entry = BlameEntry::new_from_blame_line(&format!("{sha} 2 3 1")).unwrap();
    assert_eq!(entry.sha.to_string(), sha);
    assert_eq!(entry.range, 2..3);
}

#[test]
fn blame_entry_from_line_accepts_zero_sha() {
    let entry = BlameEntry::new_from_blame_line(&format!("{ZERO_SHA} 1 1 1")).unwrap();
    assert!(entry.sha.is_zero());
}

#[test]
fn blame_entry_from_line_ignores_trailing_fields() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 2 3 extra fields")).unwrap();
    assert_eq!(entry.range, 1..4);
}

#[test]
fn blame_entry_from_line_rejects_missing_fields() {
    assert!(BlameEntry::new_from_blame_line("").is_err());
    assert!(BlameEntry::new_from_blame_line(SHA_A).is_err());
    assert!(BlameEntry::new_from_blame_line(&format!("{SHA_A} 1")).is_err());
    assert!(BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 2")).is_err());
}

#[test]
fn blame_entry_from_line_rejects_invalid_sha() {
    assert!(BlameEntry::new_from_blame_line("not-a-sha 1 1 1").is_err());
}

#[test]
fn blame_entry_from_line_rejects_invalid_numbers() {
    assert!(BlameEntry::new_from_blame_line(&format!("{SHA_A} -1 1 1")).is_err());
    assert!(BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 x 1")).is_err());
    assert!(
        BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 999999999999999999999")).is_err()
    );
}

macro_rules! parse_lines {
    ($($line:expr),* $(,)?) => {{
        let mut parser = GitBlameParser::new();
        $(
            parser.push_line($line).unwrap();
        )*
        parser.entries
    }};
}

#[test]
fn parser_parses_complete_entry_with_all_metadata() {
    let entries = parse_lines!(
        format!("{SHA_A} 2 2 1").as_str(),
        "author Joe Schmoe",
        "author-mail <joe@example.com>",
        "author-time 1709741400",
        "author-tz +0100",
        "committer Jane Doe",
        "committer-mail <jane@example.com>",
        "committer-time 1709741500",
        "committer-tz -0500",
        "summary Cool commit",
        format!("previous {SHA_B} old.rs").as_str(),
        "filename src/new.rs",
    );
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.sha.to_string(), SHA_A);
    assert_eq!(entry.range, 1..2);
    assert_eq!(entry.author.as_deref(), Some("Joe Schmoe"));
    assert_eq!(entry.author_mail.as_deref(), Some("<joe@example.com>"));
    assert_eq!(entry.author_time, Some(1709741400));
    assert_eq!(entry.author_tz.as_deref(), Some("+0100"));
    assert_eq!(entry.committer_name.as_deref(), Some("Jane Doe"));
    assert_eq!(entry.committer_email.as_deref(), Some("<jane@example.com>"));
    assert_eq!(entry.committer_time, Some(1709741500));
    assert_eq!(entry.committer_tz.as_deref(), Some("-0500"));
    assert_eq!(entry.summary.as_deref(), Some("Cool commit"));
    assert_eq!(entry.filename, "src/new.rs");
    let expected_previous = format!("{SHA_B} old.rs");
    assert_eq!(entry.previous.as_deref(), Some(expected_previous.as_str()));
}

#[test]
fn parser_entry_is_only_pushed_after_filename() {
    let parser_lines = [
        format!("{SHA_A} 1 1 1"),
        "author Joe".to_string(),
        "summary In progress".to_string(),
    ];
    let mut parser = GitBlameParser::new();
    for line in &parser_lines {
        parser.push_line(line).unwrap();
    }
    assert!(parser.entries.is_empty());
    assert!(parser.current_entry.is_some());
    parser.push_line("filename done.rs").unwrap();
    assert_eq!(parser.entries.len(), 1);
    assert_eq!(parser.entries[0].filename, "done.rs");
}

#[test]
fn parser_reuses_metadata_for_repeated_sha() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "author Joe",
        "author-mail <joe@example.com>",
        "author-time 100",
        "author-tz +0000",
        "committer Jane",
        "committer-mail <jane@example.com>",
        "committer-time 200",
        "committer-tz +0100",
        "summary Shared summary",
        "filename first.rs",
        format!("{SHA_A} 5 5 2").as_str(),
        format!("previous {SHA_B} second.rs").as_str(),
        "filename second.rs",
    );
    assert_eq!(entries.len(), 2);
    let second = &entries[1];
    assert_eq!(second.author.as_deref(), Some("Joe"));
    assert_eq!(second.author_mail.as_deref(), Some("<joe@example.com>"));
    assert_eq!(second.author_time, Some(100));
    assert_eq!(second.committer_name.as_deref(), Some("Jane"));
    assert_eq!(second.committer_time, Some(200));
    assert_eq!(second.summary.as_deref(), Some("Shared summary"));
    assert_eq!(second.range, 4..6);
    assert_eq!(second.filename, "second.rs");
}

#[test]
fn parser_does_not_copy_previous_from_repeated_sha() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        format!("previous {SHA_B} first.rs").as_str(),
        "filename first.rs",
        format!("{SHA_A} 2 2 1").as_str(),
        "filename second.rs",
    );
    assert_eq!(entries.len(), 2);
    let expected_previous = format!("{SHA_B} first.rs");
    assert_eq!(
        entries[0].previous.as_deref(),
        Some(expected_previous.as_str())
    );
    assert_eq!(entries[1].previous, None);
}

#[test]
fn parser_reuses_boundary_flag_for_repeated_sha() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "boundary",
        "filename first.rs",
        format!("{SHA_A} 2 2 1").as_str(),
        "filename second.rs",
    );
    assert_eq!(entries.len(), 2);
    assert!(entries[0].boundary);
    assert!(entries[1].boundary);
}

#[test]
fn parser_marks_boundary_entries() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "boundary",
        "filename file.rs",
    );
    assert!(entries[0].boundary);
}

#[test]
fn parser_drops_zero_sha_annotations() {
    let entries = parse_lines!(
        format!("{ZERO_SHA} 1 1 1").as_str(),
        "author Nobody",
        "summary Uncommitted",
        "filename local.rs",
    );
    assert!(entries.is_empty());
}

#[test]
fn parser_ignores_metadata_lines_for_zero_sha() {
    let entries = parse_lines!(
        format!("{ZERO_SHA} 1 1 1").as_str(),
        "author-time 100",
        "summary Should not parse",
        "filename local.rs",
    );
    assert!(entries.is_empty());
}

#[test]
fn parser_unquotes_quoted_filename() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        r#"filename "dir/\303\274rlich file.txt""#,
    );
    assert_eq!(entries[0].filename, "dir/ürlich file.txt");
}

#[test]
fn parser_unquotes_previous_filename() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        format!(r#"previous {SHA_B} "old \"name\".txt""#).as_str(),
        "filename new.txt",
    );
    let expected_previous = format!("{SHA_B} old \"name\".txt");
    assert_eq!(
        entries[0].previous.as_deref(),
        Some(expected_previous.as_str())
    );
}

#[test]
fn parser_keeps_previous_without_filename() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        format!("previous {SHA_B}").as_str(),
        "filename new.txt",
    );
    assert_eq!(entries[0].previous.as_deref(), Some(SHA_B));
}

#[test]
fn parser_ignores_unknown_keys() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "unboundary something",
        "something-else value",
        "filename file.rs",
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].filename, "file.rs");
}

#[test]
fn parser_ignores_lines_without_space() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "junkline",
        "filename file.rs",
    );
    assert_eq!(entries.len(), 1);
}

#[test]
fn parser_errors_on_invalid_author_time() {
    let mut parser = GitBlameParser::new();
    parser.push_line(&format!("{SHA_A} 1 1 1")).unwrap();
    assert!(parser.push_line("author-time not-a-number").is_err());
}

#[test]
fn parser_errors_on_invalid_committer_time() {
    let mut parser = GitBlameParser::new();
    parser.push_line(&format!("{SHA_A} 1 1 1")).unwrap();
    assert!(parser.push_line("committer-time 12.5").is_err());
}

#[test]
fn parser_preserves_summary_with_spaces() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "summary Fix the: tricky, thing",
        "filename file.rs",
    );
    assert_eq!(
        entries[0].summary.as_deref(),
        Some("Fix the: tricky, thing")
    );
}

#[test]
fn parser_preserves_author_with_angle_brackets() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "author A <weird> Name",
        "filename file.rs",
    );
    assert_eq!(entries[0].author.as_deref(), Some("A <weird> Name"));
}

#[test]
fn parser_supports_multiple_entries_with_distinct_shas() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "author A",
        "filename a.rs",
        format!("{SHA_B} 2 2 1").as_str(),
        "author B",
        "filename b.rs",
        format!("{SHA_C} 3 3 1").as_str(),
        "author C",
        "filename c.rs",
    );
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].author.as_deref(), Some("A"));
    assert_eq!(entries[1].author.as_deref(), Some("B"));
    assert_eq!(entries[2].author.as_deref(), Some("C"));
}

#[test]
fn parser_push_current_entry_without_current_is_noop() {
    let mut parser = GitBlameParser::new();
    parser.push_current_entry();
    assert!(parser.entries.is_empty());
}

#[test]
fn blame_entry_previous_sha_and_filename_extracts_both() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.previous = Some(format!("{SHA_B} src/file.rs"));
    let (sha, filename) = entry.previous_sha_and_filename().unwrap();
    assert_eq!(sha.to_string(), SHA_B);
    assert_eq!(filename, "src/file.rs");
}

#[test]
fn blame_entry_previous_sha_and_filename_preserves_spaces() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.previous = Some(format!("{SHA_B} dir/a file name.rs"));
    let (_, filename) = entry.previous_sha_and_filename().unwrap();
    assert_eq!(filename, "dir/a file name.rs");
}

#[test]
fn blame_entry_previous_sha_and_filename_none_without_value() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    assert!(entry.previous_sha_and_filename().is_none());
}

#[test]
fn blame_entry_previous_sha_and_filename_none_without_space() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.previous = Some(SHA_B.to_string());
    assert!(entry.previous_sha_and_filename().is_none());
}

#[test]
fn blame_entry_previous_sha_and_filename_none_for_invalid_sha() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.previous = Some("badsha file.rs".to_string());
    assert!(entry.previous_sha_and_filename().is_none());
}

#[test]
fn blame_entry_previous_revision_target_builds_repo_path() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.previous = Some(format!("{SHA_B} dir/file.rs"));
    let (sha, path) = entry.previous_revision_target().unwrap();
    assert_eq!(sha.to_string(), SHA_B);
    assert_eq!(path, RepoPath::new("dir/file.rs").unwrap());
}

#[test]
fn blame_entry_previous_revision_target_none_without_previous() {
    let entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    assert!(entry.previous_revision_target().is_none());
}

#[test]
fn blame_entry_revision_target_none_for_zero_sha() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{ZERO_SHA} 1 1 1")).unwrap();
    entry.filename = "file.rs".to_string();
    assert!(entry.revision_target(None).is_none());
}

#[test]
fn blame_entry_revision_target_none_for_highlighted_sha() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.filename = "file.rs".to_string();
    let sha = SHA_A.parse::<Oid>().unwrap();
    assert!(entry.revision_target(Some(sha)).is_none());
}

#[test]
fn blame_entry_revision_target_some_for_other_sha() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.filename = "dir/file.rs".to_string();
    let other = SHA_B.parse::<Oid>().unwrap();
    let (sha, path) = entry.revision_target(Some(other)).unwrap();
    assert_eq!(sha.to_string(), SHA_A);
    assert_eq!(path, RepoPath::new("dir/file.rs").unwrap());
}

#[test]
fn blame_entry_revision_target_some_without_highlight() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.filename = "file.rs".to_string();
    assert!(entry.revision_target(None).is_some());
}

#[test]
fn blame_entry_author_offset_date_time_uses_timezone() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_time = Some(1709741400);
    entry.author_tz = Some("+0100".to_string());
    let actual = entry.author_offset_date_time().unwrap();
    let expected = OffsetDateTime::from_unix_timestamp(1709741400)
        .unwrap()
        .to_offset(UtcOffset::from_hms(1, 0, 0).unwrap());
    assert_eq!(actual, expected);
    assert_eq!(actual.offset().whole_hours(), 1);
}

#[test]
fn blame_entry_author_offset_date_time_supports_negative_offset() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_time = Some(1709741400);
    entry.author_tz = Some("-0530".to_string());
    let actual = entry.author_offset_date_time().unwrap();
    assert_eq!(actual.offset().whole_hours(), -5);
    assert_eq!(actual.offset().minutes_past_hour(), -30);
}

#[test]
fn blame_entry_author_offset_date_time_rejects_invalid_timezone() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_time = Some(1709741400);
    entry.author_tz = Some("bogus".to_string());
    assert!(entry.author_offset_date_time().is_err());
}

#[test]
fn blame_entry_author_offset_date_time_rejects_out_of_range_timestamp() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_time = Some(i64::MAX);
    entry.author_tz = Some("+0000".to_string());
    assert!(entry.author_offset_date_time().is_err());
}

#[test]
fn blame_entry_author_offset_date_time_falls_back_without_tz() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_time = Some(100);
    assert!(entry.author_offset_date_time().is_ok());
}

#[test]
fn blame_entry_author_offset_date_time_falls_back_without_time() {
    let mut entry = BlameEntry::new_from_blame_line(&format!("{SHA_A} 1 1 1")).unwrap();
    entry.author_tz = Some("+0100".to_string());
    assert!(entry.author_offset_date_time().is_ok());
}

#[test]
fn parser_round_trips_entry_through_serde_json() {
    let entries = parse_lines!(
        format!("{SHA_A} 1 1 1").as_str(),
        "author Joe",
        "author-time 123",
        "boundary",
        "filename file.rs",
    );
    let json = serde_json::to_string(&entries[0]).unwrap();
    let decoded: BlameEntry = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, entries[0]);
}

#[test]
fn blame_default_is_empty() {
    let blame = Blame::default();
    assert!(blame.entries.is_empty());
    assert!(blame.messages.is_empty());
    assert!(blame.tag_names.is_empty());
}
