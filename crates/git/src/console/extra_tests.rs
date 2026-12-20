use std::path::Path;

use time::{OffsetDateTime, UtcOffset};

use super::*;

macro_rules! escape_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(escape_parameter($input), $expected);
            }
        )*
    };
}

escape_cases! {
    escape_plain_word: "commit" => "commit",
    escape_empty_string: "" => "\"\"",
    escape_single_space: " " => "\" \"",
    escape_word_with_space: "hello world" => "\"hello world\"",
    escape_quotes_inside_word: "a\"b" => "a\\\"b",
    escape_quotes_and_space: "say \"hi\"" => "\"say \\\"hi\\\"\"",
    escape_pipe_character: "a|b" => "\"a|b\"",
    escape_tab_character: "a\tb" => "\"a\tb\"",
    escape_newline_character: "a\nb" => "\"a\nb\"",
    escape_trailing_backslash_unquoted: "abc\\" => "abc\\",
    escape_trailing_backslash_with_space: "a b\\" => "\"a b\"\\",
    escape_leading_and_trailing_spaces: " x " => "\" x \"",
    escape_unicode_with_space: "héllo wörld" => "\"héllo wörld\"",
    escape_unicode_without_space: "héllo" => "héllo",
    escape_lone_quote: "\"" => "\\\"",
    escape_double_backslash: "a\\\\b" => "a\\\\b",
    escape_path_separator_unchanged: "src/main.rs" => "src/main.rs",
}

macro_rules! short_flag_cases {
    ($($name:ident: ($argument:expr, $flags:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(has_short_flag($argument, $flags), $expected);
            }
        )*
    };
}

short_flag_cases! {
    short_flag_single_letter: ("-d", "dD") => true,
    short_flag_uppercase_letter: ("-D", "dD") => true,
    short_flag_cluster_contains: ("-ad", "dD") => true,
    short_flag_cluster_absent: ("-xyz", "abc") => false,
    short_flag_missing_dash: ("d", "dD") => false,
    short_flag_double_dash_not_short: ("--delete", "dD") => false,
    short_flag_just_dash: ("-", "dD") => false,
    short_flag_empty_flags: ("-d", "") => false,
    short_flag_repeated_letter: ("-ddd", "d") => true,
    short_flag_equals_value_still_short: ("-d=1", "d") => true,
    short_flag_after_other_letters: ("-fd", "d") => true,
    short_flag_unknown_then_known: ("-xda", "d") => true,
}

macro_rules! long_flag_cases {
    ($($name:ident: ($argument:expr, $flags:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(has_long_flag($argument, $flags), $expected);
            }
        )*
    };
}

long_flag_cases! {
    long_flag_exact_match: ("--delete", &["--delete", "--force"]) => true,
    long_flag_with_equals_value: ("--delete=force", &["--delete"]) => true,
    long_flag_trailing_other_letters: ("--deletex", &["--delete"]) => false,
    long_flag_prefix_too_short: ("--del", &["--delete"]) => false,
    long_flag_missing_dashes: ("delete", &["--delete"]) => false,
    long_flag_empty_value: ("--delete=", &["--delete"]) => true,
    long_flag_wrong_value_separator: ("--delete:force", &["--delete"]) => false,
    long_flag_matches_later_entry: ("--force=yes", &["--delete", "--force"]) => true,
    long_flag_no_flags: ("--delete", &[]) => false,
}

macro_rules! stash_query_cases {
    ($($name:ident: $arguments:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_stash_query($arguments), $expected);
            }
        )*
    };
}

stash_query_cases! {
    stash_query_list: &["list"] => true,
    stash_query_show: &["show"] => true,
    stash_query_list_with_flags: &["list", "--stat"] => true,
    stash_query_flags_before_list: &["--stat", "list"] => true,
    stash_query_short_flag_before_show: &["-q", "show"] => true,
    stash_query_push: &["push"] => false,
    stash_query_pop: &["pop"] => false,
    stash_query_apply: &["apply"] => false,
    stash_query_empty: &[] => false,
    stash_query_only_flags: &["--stat"] => false,
    stash_query_save: &["save", "message"] => false,
    stash_query_clean_mentions_list: &["clean", "list"] => false,
}

macro_rules! worktree_modification_cases {
    ($($name:ident: $arguments:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_worktree_modification($arguments), $expected);
            }
        )*
    };
}

worktree_modification_cases! {
    worktree_add: &["add", "../path"] => true,
    worktree_remove: &["remove", "path"] => true,
    worktree_lock: &["lock", "path"] => true,
    worktree_unlock: &["unlock", "path"] => true,
    worktree_move: &["move", "old", "new"] => true,
    worktree_repair: &["repair", "path"] => true,
    worktree_list: &["list"] => false,
    worktree_prune: &["prune"] => false,
    worktree_flag_before_add: &["-v", "add"] => true,
    worktree_empty: &[] => false,
    worktree_unknown: &["status"] => false,
}

macro_rules! branch_modification_cases {
    ($($name:ident: $arguments:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_branch_modification($arguments), $expected);
            }
        )*
    };
}

branch_modification_cases! {
    branch_delete_short: &["-d", "feature"] => true,
    branch_delete_force_short: &["-D"] => true,
    branch_delete_long_with_value: &["--delete=feature"] => true,
    branch_set_upstream: &["--set-upstream-to=origin/main"] => true,
    branch_move_short: &["-m", "old", "new"] => true,
    branch_copy_short: &["-c", "old", "new"] => true,
    branch_set_upstream_short: &["-u", "origin/main"] => true,
    branch_force_short: &["-f"] => true,
    branch_create_by_positional: &["feature"] => true,
    branch_create_from_start: &["feature", "main"] => true,
    branch_list_long: &["--list"] => false,
    branch_list_short: &["-l"] => false,
    branch_all_short: &["-a"] => false,
    branch_verbose_short: &["-v"] => false,
    branch_remotes_short: &["-r"] => false,
    branch_contains_long: &["--contains", "HEAD"] => false,
    branch_merged_long: &["--merged", "main"] => false,
    branch_show_current: &["--show-current"] => false,
    branch_sort_value: &["--sort=-committerdate"] => false,
    branch_empty: &[] => false,
}

macro_rules! tag_modification_cases {
    ($($name:ident: $arguments:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_tag_modification($arguments), $expected);
            }
        )*
    };
}

tag_modification_cases! {
    tag_create_positional: &["v1.0.0"] => true,
    tag_delete_short: &["-d", "v1.0.0"] => true,
    tag_delete_long_with_value: &["--delete=v1.0.0"] => true,
    tag_annotate_long: &["--annotate", "-m", "msg"] => true,
    tag_sign_short: &["-s", "v1.0.0"] => true,
    tag_force_short: &["-f", "v1.0.0"] => true,
    tag_message_short: &["-m", "message"] => true,
    tag_list_short: &["-l"] => false,
    tag_list_long: &["--list"] => false,
    tag_verbose_short: &["-v"] => false,
    tag_verify_long: &["--verify", "v1.0.0"] => false,
    tag_contains_long: &["--contains", "HEAD"] => false,
    tag_points_at_long: &["--points-at", "HEAD"] => false,
    tag_sort_long: &["--sort=version:refname"] => false,
    tag_format_long: &["--format", "%(refname)"] => false,
    tag_empty: &[] => false,
}

macro_rules! config_modification_cases {
    ($($name:ident: $arguments:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_config_modification($arguments), $expected);
            }
        )*
    };
}

config_modification_cases! {
    config_set_two_positionals: &["user.name", "Alice"] => true,
    config_get_named: &["get", "user.name"] => false,
    config_set_named: &["set", "user.name", "Alice"] => true,
    config_unset_named: &["unset", "user.name"] => true,
    config_list_named: &["list"] => false,
    config_single_positional_read: &["user.name"] => false,
    config_get_long_flag: &["--get", "user.name"] => false,
    config_list_long_flag: &["--list"] => false,
    config_list_short_flag: &["-l"] => false,
    config_unset_long_flag: &["--unset", "user.name"] => true,
    config_add_long_flag: &["--add", "user.name", "x"] => true,
    config_replace_all_long_flag: &["--replace-all", "user.name", "x"] => true,
    config_file_flag_with_get: &["--file", "config", "get", "a"] => false,
    config_file_flag_with_set: &["--file", "config", "user.name", "Alice"] => true,
    config_short_file_flag_with_read: &["-f", "config", "user.name"] => false,
    config_default_flag_with_get: &["--default", "x", "get", "a"] => false,
    config_get_ignores_extra_positional: &["get", "a", "extra"] => false,
    config_rename_section_named: &["rename-section", "a", "b"] => true,
    config_remove_section_flag: &["--remove-section", "a"] => true,
    config_empty: &[] => false,
}

macro_rules! split_lines_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(split_output_lines($input), $expected);
            }
        )*
    };
}

split_lines_cases! {
    split_lines_empty: "" => Vec::<&str>::new(),
    split_lines_without_terminator: "abc" => vec!["abc"],
    split_lines_trailing_lf: "abc\n" => vec!["abc"],
    split_lines_trailing_cr: "abc\r" => vec!["abc"],
    split_lines_trailing_crlf: "abc\r\n" => vec!["abc"],
    split_lines_bare_lf: "\n" => vec![""],
    split_lines_bare_crlf: "\r\n" => vec![""],
    split_lines_two_cr: "\r\r" => vec!["", ""],
    split_lines_mixed_endings: "a\r\nb\nc\rd" => vec!["a", "b", "c", "d"],
    split_lines_empty_between: "a\n\nb" => vec!["a", "", "b"],
    split_lines_lone_cr_then_lf: "a\rb\nc" => vec!["a", "b", "c"],
}

macro_rules! strip_ansi_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(strip_ansi_escapes($input), $expected);
            }
        )*
    };
}

strip_ansi_cases! {
    ansi_plain_text: "plain" => "plain",
    ansi_color_codes: "\u{1b}[31mred\u{1b}[0m" => "red",
    ansi_bold_and_reset: "\u{1b}[1mbold\u{1b}[0m normal" => "bold normal",
    ansi_private_mode_sequence: "\u{1b}[?25lhidden\u{1b}[?25h" => "hidden",
    ansi_incomplete_csi: "before\u{1b}[31" => "before",
    ansi_lone_escape: "after\u{1b}" => "after",
    ansi_unknown_escape_kind: "\u{1b}xkept" => "kept",
    ansi_osc_with_bell: "\u{1b}]0;title\u{7}body" => "body",
    ansi_osc_with_st: "\u{1b}]8;;https://example.com\u{1b}\\link\u{1b}]8;;\u{1b}\\" => "link",
    ansi_osc_unterminated: "text\u{1b}]0;title" => "text",
    ansi_empty_sequence: "\u{1b}[@" => "",
    ansi_unicode_preserved: "héllo \u{1b}[32mwörld\u{1b}[0m" => "héllo wörld",
    ansi_consecutive_sequences: "\u{1b}[1m\u{1b}[31mA\u{1b}[0mB" => "AB",
    ansi_escape_in_middle: "a\u{1b}[0mb" => "ab",
    ansi_osc_bell_embedded: "pre\u{1b}]title\u{7}post" => "prepost",
}

#[test]
fn shorten_message_keeps_exact_limit() {
    let message = "a".repeat(MAX_CONSOLE_OUTPUT_SIZE);
    assert_eq!(shorten_message(&message), message);
}

#[test]
fn shorten_message_keeps_short_message() {
    let message = "short message".to_string();
    assert_eq!(shorten_message(&message), message);
}

#[test]
fn shorten_message_truncates_one_over_limit() {
    let message = "a".repeat(MAX_CONSOLE_OUTPUT_SIZE + 1);
    let shortened = shorten_message(&message);
    assert_eq!(shortened.chars().count(), MAX_CONSOLE_OUTPUT_SIZE);
    assert!(shortened.contains(ELLIPSIS));
    assert_eq!(
        shortened,
        format!(
            "{}{}{}",
            "a".repeat(MAX_CONSOLE_OUTPUT_SIZE - SHORTENED_MESSAGE_SUFFIX_LENGTH - ELLIPSIS.len()),
            ELLIPSIS,
            "a".repeat(SHORTENED_MESSAGE_SUFFIX_LENGTH)
        )
    );
}

#[test]
fn shorten_message_counts_unicode_chars_not_bytes() {
    let message = "é".repeat(MAX_CONSOLE_OUTPUT_SIZE + 5);
    let shortened = shorten_message(&message);
    assert_eq!(shortened.chars().count(), MAX_CONSOLE_OUTPUT_SIZE);
    assert!(
        shortened.starts_with(
            &"é".repeat(MAX_CONSOLE_OUTPUT_SIZE - SHORTENED_MESSAGE_SUFFIX_LENGTH - 3)
        )
    );
    assert!(shortened.ends_with(&"é".repeat(SHORTENED_MESSAGE_SUFFIX_LENGTH)));
}

#[test]
fn shorten_chunks_keeps_threshold_length() {
    let chunks = vec![GitConsoleChunk {
        text: "x".repeat(SHORTENED_CHUNKS_THRESHOLD).into(),
        content_type: GitConsoleContentType::NormalOutput,
    }];
    let shortened = shorten_chunks(chunks.clone());
    assert_eq!(shortened, chunks);
}

#[test]
fn shorten_chunks_truncates_over_threshold() {
    let total = SHORTENED_CHUNKS_THRESHOLD + 1;
    let chunks = vec![GitConsoleChunk {
        text: "x".repeat(total).into(),
        content_type: GitConsoleContentType::ErrorOutput,
    }];
    let shortened = shorten_chunks(chunks);
    assert_eq!(shortened.len(), 2);
    assert_eq!(
        shortened[0].text.chars().count(),
        SHORTENED_CHUNKS_PREFIX_LENGTH + ELLIPSIS.len()
    );
    assert!(shortened[0].text.ends_with(ELLIPSIS));
    assert_eq!(
        shortened[1].text.chars().count(),
        SHORTENED_CHUNKS_SUFFIX_LENGTH
    );
    assert!(
        shortened
            .iter()
            .all(|chunk| chunk.content_type == GitConsoleContentType::ErrorOutput)
    );
}

#[test]
fn shorten_chunks_skips_empty_chunks_when_truncating() {
    let chunks = vec![
        GitConsoleChunk {
            text: "".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
        GitConsoleChunk {
            text: "x".repeat(SHORTENED_CHUNKS_THRESHOLD + 1).into(),
            content_type: GitConsoleContentType::SystemOutput,
        },
    ];
    let shortened = shorten_chunks(chunks);
    assert!(shortened.iter().all(|chunk| !chunk.text.is_empty()));
    let joined: String = shortened.iter().map(|chunk| chunk.text.as_str()).collect();
    assert_eq!(
        joined.chars().count(),
        SHORTENED_CHUNKS_PREFIX_LENGTH + ELLIPSIS.len() + SHORTENED_CHUNKS_SUFFIX_LENGTH
    );
}

#[test]
fn shorten_chunks_keeps_prefix_and_suffix_across_chunks() {
    let mut chunks = Vec::new();
    for index in 0..20 {
        chunks.push(GitConsoleChunk {
            text: format!("segment{index:02}").repeat(100).into(),
            content_type: if index % 2 == 0 {
                GitConsoleContentType::NormalOutput
            } else {
                GitConsoleContentType::ErrorOutput
            },
        });
    }
    let total = chunks
        .iter()
        .map(|chunk| chunk.text.chars().count())
        .sum::<usize>();
    let shortened = shorten_chunks(chunks);
    assert!(shortened.len() >= 2);
    let joined: String = shortened.iter().map(|chunk| chunk.text.as_str()).collect();
    assert_eq!(
        joined.chars().count(),
        SHORTENED_CHUNKS_PREFIX_LENGTH + ELLIPSIS.len() + SHORTENED_CHUNKS_SUFFIX_LENGTH
    );
    let full: String = (0..20)
        .map(|index| format!("segment{index:02}").repeat(100))
        .collect();
    let prefix: String = full.chars().take(SHORTENED_CHUNKS_PREFIX_LENGTH).collect();
    let suffix: String = full
        .chars()
        .skip(total - SHORTENED_CHUNKS_SUFFIX_LENGTH)
        .collect();
    assert_eq!(joined, format!("{prefix}{ELLIPSIS}{suffix}"));
}

#[test]
fn console_line_new_filters_blank_chunks() {
    let line = GitConsoleLine::new(vec![
        GitConsoleChunk {
            text: "   ".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
        GitConsoleChunk {
            text: "hello".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
    ])
    .unwrap();
    assert_eq!(line.chunks.len(), 1);
    assert_eq!(line.text(), "hello");
}

#[test]
fn console_line_new_returns_none_for_only_blank_chunks() {
    assert!(
        GitConsoleLine::new(vec![GitConsoleChunk {
            text: "\t ".into(),
            content_type: GitConsoleContentType::ErrorOutput,
        }])
        .is_none()
    );
    assert!(GitConsoleLine::new(Vec::new()).is_none());
}

#[test]
fn console_line_from_message_rejects_blank_message() {
    assert!(GitConsoleLine::from_message("   ", GitConsoleContentType::SystemOutput).is_none());
    assert!(GitConsoleLine::from_message("", GitConsoleContentType::NormalOutput).is_none());
}

#[test]
fn console_line_from_message_preserves_content_type() {
    let line = GitConsoleLine::from_message("hello", GitConsoleContentType::ErrorOutput).unwrap();
    assert_eq!(line.chunks.len(), 1);
    assert_eq!(
        line.chunks[0].content_type,
        GitConsoleContentType::ErrorOutput
    );
    assert_eq!(line.text(), "hello");
}

#[test]
fn console_line_text_joins_multiple_chunks() {
    let line = GitConsoleLine::new(vec![
        GitConsoleChunk {
            text: "one".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
        GitConsoleChunk {
            text: "two".into(),
            content_type: GitConsoleContentType::ErrorOutput,
        },
    ])
    .unwrap();
    assert_eq!(line.text(), "onetwo");
}

#[test]
fn output_lines_drops_whitespace_only_lines() {
    let lines = output_lines(b"   \n\t\n  \n", GitConsoleContentType::NormalOutput);
    assert!(lines.is_empty());
}

#[test]
fn output_lines_assigns_content_type_to_chunks() {
    let lines = output_lines(b"first\nsecond\n", GitConsoleContentType::SystemOutput);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|line| {
        line.chunks
            .iter()
            .all(|chunk| chunk.content_type == GitConsoleContentType::SystemOutput)
    }));
}

#[test]
fn output_lines_handles_invalid_utf8_lossily() {
    let lines = output_lines(b"before \xff after\n", GitConsoleContentType::ErrorOutput);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].text().contains('\u{fffd}'));
}

#[test]
fn format_time_formats_zero_time() {
    let time = OffsetDateTime::from_unix_timestamp(0)
        .unwrap()
        .to_offset(UtcOffset::UTC);
    assert_eq!(format_time(time), "00:00:00.000");
}

#[test]
fn format_time_formats_milliseconds_and_hours() {
    let time = OffsetDateTime::from_unix_timestamp_nanos(3_661_234_000_000)
        .unwrap()
        .to_offset(UtcOffset::UTC);
    assert_eq!(format_time(time), "01:01:01.234");
}

#[test]
fn command_started_line_quotes_special_arguments() {
    let time = OffsetDateTime::from_unix_timestamp(0)
        .unwrap()
        .to_offset(UtcOffset::UTC);
    let line = command_started_line(
        time,
        Path::new("/repo"),
        &[
            "commit".to_string(),
            "-m".to_string(),
            "a b".to_string(),
            "x|y".to_string(),
            "\"".to_string(),
        ],
    )
    .unwrap();
    assert_eq!(
        line.text(),
        "00:00:00.000: [/repo] git commit -m \"a b\" \"x|y\" \\\""
    );
    assert_eq!(
        line.chunks[0].content_type,
        GitConsoleContentType::SystemOutput
    );
}

#[test]
fn command_started_line_with_no_arguments_shows_git() {
    let time = OffsetDateTime::from_unix_timestamp(0)
        .unwrap()
        .to_offset(UtcOffset::UTC);
    let line = command_started_line(time, Path::new("/repo"), &[]).unwrap();
    assert_eq!(line.text(), "00:00:00.000: [/repo] git");
}

#[test]
fn console_policy_handles_stash_queries_and_push() {
    assert_eq!(console_policy(&["stash", "list"]), None);
    assert_eq!(console_policy(&["stash", "show", "-p"]), None);
    assert_eq!(
        console_policy(&["stash", "push", "-m", "work"]),
        Some(GitConsolePolicy { show_stdout: false })
    );
}

#[test]
fn console_policy_handles_unknown_subcommands() {
    assert_eq!(console_policy::<&str>(&[]), None);
    assert_eq!(console_policy(&["status"]), None);
    assert_eq!(
        console_policy(&["remote", "set-url", "origin", "url"]),
        None
    );
    assert_eq!(console_policy(&["worktree", "prune"]), None);
    assert_eq!(console_policy(&["config", "--get", "user.name"]), None);
}

#[test]
fn console_policy_logs_branch_and_tag_modifications() {
    assert_eq!(
        console_policy(&["branch", "--delete", "feature"]),
        Some(GitConsolePolicy { show_stdout: true })
    );
    assert_eq!(
        console_policy(&["tag", "--delete", "v1.0"]),
        Some(GitConsolePolicy { show_stdout: false })
    );
}

#[test]
fn console_policy_logs_worktree_add_and_remote_prune() {
    assert_eq!(
        console_policy(&["worktree", "add", "path"]),
        Some(GitConsolePolicy { show_stdout: true })
    );
    assert_eq!(
        console_policy(&["remote", "prune", "origin"]),
        Some(GitConsolePolicy { show_stdout: true })
    );
}

#[test]
fn sink_push_delivers_line_to_receiver() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    let line = GitConsoleLine::from_message("hello", GitConsoleContentType::SystemOutput).unwrap();
    sink.push(line.clone());
    assert_eq!(receiver.try_recv().unwrap(), line);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn sink_push_ignores_closed_receiver() {
    let (sender, receiver) = async_channel::unbounded();
    drop(receiver);
    let sink = GitConsoleSink::new(sender);
    let line = GitConsoleLine::from_message("hello", GitConsoleContentType::SystemOutput).unwrap();
    sink.push(line);
}

#[test]
fn command_started_unknown_subcommand_returns_none() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    assert!(
        sink.command_started(Path::new("/repo"), &["status".to_string()], 0)
            .is_none()
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn command_started_commit_pushes_system_line() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    let recorder = sink
        .command_started(
            Path::new("/repo"),
            &[
                "-c".to_string(),
                "core.x=1".to_string(),
                "commit".to_string(),
                "-m".to_string(),
                "hi".to_string(),
            ],
            2,
        )
        .unwrap();
    let line = receiver.try_recv().unwrap();
    assert!(line.text().contains("[/repo] git -c core.x=1 commit -m hi"));
    assert_eq!(
        line.chunks[0].content_type,
        GitConsoleContentType::SystemOutput
    );
    drop(recorder);
}

#[test]
fn command_started_missing_subcommand_index_returns_none() {
    let (sender, _receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    assert!(
        sink.command_started(Path::new("/repo"), &["commit".to_string()], 5)
            .is_none()
    );
}

#[test]
fn recorder_without_stdout_records_only_stderr() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    let recorder = sink
        .command_started(
            Path::new("/repo"),
            &["add".to_string(), "file".to_string()],
            0,
        )
        .unwrap();
    let _started = receiver.try_recv().unwrap();
    recorder.record_output(b"stdout line\n", b"stderr line\n");
    let line = receiver.try_recv().unwrap();
    assert_eq!(line.text(), "stderr line");
    assert_eq!(
        line.chunks[0].content_type,
        GitConsoleContentType::ErrorOutput
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn recorder_with_stdout_records_stderr_then_stdout() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    let recorder = sink
        .command_started(Path::new("/repo"), &["commit".to_string()], 0)
        .unwrap();
    let _started = receiver.try_recv().unwrap();
    recorder.record_output(b"stdout one\nstdout two\n", b"stderr one\n");
    let texts: Vec<_> = std::iter::from_fn(|| receiver.try_recv().ok())
        .map(|line| line.text())
        .collect();
    assert_eq!(texts, ["stderr one", "stdout one", "stdout two"]);
}

#[test]
fn recorder_strips_ansi_and_drops_blank_lines() {
    let (sender, receiver) = async_channel::unbounded();
    let sink = GitConsoleSink::new(sender);
    let recorder = sink
        .command_started(Path::new("/repo"), &["push".to_string()], 0)
        .unwrap();
    let _started = receiver.try_recv().unwrap();
    recorder.record_output(b"\x1b[32mok\x1b[0m\n\n", b"   \n");
    let line = receiver.try_recv().unwrap();
    assert_eq!(line.text(), "ok");
    assert!(receiver.try_recv().is_err());
}
