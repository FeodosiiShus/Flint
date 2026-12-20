use super::*;

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

fn collect_lines(chunks: &[&[u8]]) -> String {
    let mut splitter = ProgressLineSplitter::default();
    let mut lines: Vec<String> = Vec::new();
    for chunk in chunks {
        splitter.push(chunk, |line: &str| lines.push(line.to_string()));
    }
    splitter.finish(|line: &str| lines.push(line.to_string()));
    lines.join("|")
}

macro_rules! stage_property_cases {
    ($($name:ident: $stage:expr, $weight:expr, $labels:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_close($stage.weight(), $weight);
                let expected: &[&str] = $labels;
                assert_eq!($stage.labels(), expected);
            }
        )*
    };
}

stage_property_cases! {
    transfer_stage_counting_properties: TransferStage::CountingObjects, 0.05, &["counting objects:"],
    transfer_stage_compressing_properties: TransferStage::CompressingObjects, 0.1, &["compressing objects:"],
    transfer_stage_transferring_properties: TransferStage::TransferringObjects, 0.8, &["receiving objects:", "writing objects:"],
    transfer_stage_resolving_properties: TransferStage::ResolvingDeltas, 0.05, &["resolving deltas:"],
}

macro_rules! stage_progress_cases {
    ($($name:ident: $stage:expr, $line:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let actual = $stage.progress_in($line).expect("expected progress");
                assert_close(actual, $expected);
            }
        )*
    };
}

stage_progress_cases! {
    stage_counting_objects_100: TransferStage::CountingObjects, "counting objects: 100" => 0.02,
    stage_counting_objects_zero: TransferStage::CountingObjects, "counting objects: 0" => 0.0,
    stage_counting_objects_capped: TransferStage::CountingObjects, "counting objects: 5000" => 1.0,
    stage_counting_objects_case_insensitive: TransferStage::CountingObjects, "COUNTING OBJECTS: 2500" => 0.5,
    stage_counting_objects_prefixed: TransferStage::CountingObjects, "remote: Counting objects: 2500" => 0.5,
    stage_compressing_50_percent: TransferStage::CompressingObjects, "compressing objects: 50%" => 0.5,
    stage_compressing_100_percent: TransferStage::CompressingObjects, "Compressing objects: 100%" => 1.0,
    stage_compressing_0_percent: TransferStage::CompressingObjects, "compressing objects: 0%" => 0.0,
    stage_transfer_receiving_25: TransferStage::TransferringObjects, "receiving objects: 25%" => 0.25,
    stage_transfer_writing_75: TransferStage::TransferringObjects, "writing objects: 75%" => 0.75,
    stage_resolving_40: TransferStage::ResolvingDeltas, "resolving deltas: 40%" => 0.4,
    stage_resolving_100: TransferStage::ResolvingDeltas, "resolving deltas: 100%" => 1.0,
    stage_progress_picks_rightmost_label: TransferStage::TransferringObjects, "writing objects: 10%\rwritinG Objects: 90%" => 0.9,
}

#[test]
fn stage_counting_objects_rejects_non_numeric_count() {
    assert_eq!(
        TransferStage::CountingObjects.progress_in("counting objects: done"),
        None
    );
}

#[test]
fn stage_compressing_rejects_missing_space_before_value() {
    assert_eq!(
        TransferStage::CompressingObjects.progress_in("compressing objects:50%"),
        None
    );
}

#[test]
fn stage_progress_rejects_empty_line() {
    for stage in TransferStage::IN_ORDER {
        assert_eq!(stage.progress_in(""), None);
    }
}

#[test]
fn stage_progress_rejects_unrelated_label() {
    for stage in TransferStage::IN_ORDER {
        assert_eq!(stage.progress_in("Enumerating objects: 5"), None);
    }
}

macro_rules! rightmost_cases {
    ($($name:ident: ($line:expr, $labels:expr, $func:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(rightmost_progress_after($line, $labels, $func), $expected);
            }
        )*
    };
}

rightmost_cases! {
    rightmost_picks_single_percentage: ("progress 50%", &["progress"], percentage_progress) => Some(0.5),
    rightmost_picks_last_percentage: ("progress 10% more progress 90%", &["progress"], percentage_progress) => Some(0.9),
    rightmost_picks_any_of_labels: ("a: 20% b: 80%", &["a:", "b:"], percentage_progress) => Some(0.8),
    rightmost_returns_none_without_label: ("progress 50%", &["other"], percentage_progress) => None,
    rightmost_matches_label_at_end_with_no_value: ("progress", &["progress"], percentage_progress) => None,
    rightmost_handles_overlapping_label: ("xprogress 25%", &["progress"], percentage_progress) => Some(0.25),
}

macro_rules! strip_label_cases {
    ($($name:ident: ($text:expr, $labels:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(strip_any_label($text, $labels), $expected);
            }
        )*
    };
}

strip_label_cases! {
    strip_label_exact_prefix: (b"label rest", &["label"]) => Some(&b" rest"[..]),
    strip_label_case_insensitive: (b"LaBeL rest", &["label"]) => Some(&b" rest"[..]),
    strip_label_second_choice: (b"beta rest", &["alpha", "beta"]) => Some(&b" rest"[..]),
    strip_label_too_short: (b"lab", &["label"]) => None,
    strip_label_wrong_prefix: (b"other rest", &["label"]) => None,
    strip_label_empty_text: (b"", &["label"]) => None,
    strip_label_consumes_whole_text: (b"label", &["label"]) => Some(&b""[..]),
}

macro_rules! spaced_digits_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(spaced_digits($input), $expected);
            }
        )*
    };
}

spaced_digits_cases! {
    spaced_digits_simple: b" 123 rest" => Some((&b"123"[..], &b" rest"[..])),
    spaced_digits_multiple_spaces: b"   45%" => Some((&b"45"[..], &b"%"[..])),
    spaced_digits_no_leading_space: b"123" => None,
    spaced_digits_only_spaces: b"   " => None,
    spaced_digits_no_digits_after_spaces: b" abc" => None,
    spaced_digits_leading_zero: b" 007x" => Some((&b"007"[..], &b"x"[..])),
    spaced_digits_stops_at_non_digit: b" 12a34" => Some((&b"12"[..], &b"a34"[..])),
}

macro_rules! percentage_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(percentage_progress($input), $expected);
            }
        )*
    };
}

percentage_cases! {
    percentage_zero: b" 0%" => Some(0.0),
    percentage_fifty: b" 50%" => Some(0.5),
    percentage_hundred: b" 100%" => Some(1.0),
    percentage_with_suffix: b" 25% (1/4)" => Some(0.25),
    percentage_over_hundred: b" 999%" => Some(9.99),
    percentage_four_digits_rejected: b" 1000%" => None,
    percentage_missing_percent: b" 50" => None,
    percentage_space_before_percent: b" 50 %" => None,
    percentage_decimal_rejected: b" 50.5%" => None,
    percentage_negative_rejected: b" -5%" => None,
    percentage_no_leading_space: b"50%" => None,
}

macro_rules! counted_objects_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_close(counted_objects_progress($input).unwrap(), $expected);
            }
        )*
    };
}

counted_objects_cases! {
    counted_objects_zero: b" 0" => 0.0,
    counted_objects_one: b" 1" => 0.0002,
    counted_objects_2500: b" 2500" => 0.5,
    counted_objects_5000: b" 5000" => 1.0,
    counted_objects_capped: b" 999999" => 1.0,
    counted_objects_with_trailing_text: b" 100 done" => 0.02,
}

#[test]
fn counted_objects_progress_rejects_non_digits() {
    assert_eq!(counted_objects_progress(b" none"), None);
    assert_eq!(counted_objects_progress(b" "), None);
    assert_eq!(counted_objects_progress(b" 12%"), Some(12.0 / 5000.0));
}

macro_rules! decimal_cases {
    ($($name:ident: $digits:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_close(decimal_value($digits), $expected);
            }
        )*
    };
}

decimal_cases! {
    decimal_empty: b"" => 0.0,
    decimal_zero: b"0" => 0.0,
    decimal_nine: b"9" => 9.0,
    decimal_twelve: b"12" => 12.0,
    decimal_1234: b"1234" => 1234.0,
    decimal_leading_zeroes: b"0042" => 42.0,
}

#[test]
fn leading_count_counts_matching_prefix() {
    assert_eq!(leading_count(b"aaaaab", |byte| *byte == b'a'), 5);
    assert_eq!(leading_count(b"baaaa", |byte| *byte == b'a'), 0);
    assert_eq!(leading_count(b"", |byte| *byte == b'a'), 0);
    assert_eq!(
        leading_count(b"aaabbbccc", |byte| *byte == b'b' || *byte == b'c'),
        0
    );
}

#[test]
fn line_terminator_detection_matches_carriage_return_and_newline() {
    assert!(is_line_terminator(&b'\n'));
    assert!(is_line_terminator(&b'\r'));
    assert!(!is_line_terminator(&b'a'));
    assert!(!is_line_terminator(&0));
}

macro_rules! split_terminator_cases {
    ($($name:ident: $input:expr => ($content:expr, $terminator:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(split_line_terminator($input), ($content, $terminator));
            }
        )*
    };
}

split_terminator_cases! {
    split_terminator_plain: b"abc" => (&b"abc"[..], &b""[..]),
    split_terminator_lf: b"abc\n" => (&b"abc"[..], &b"\n"[..]),
    split_terminator_crlf: b"abc\r\n" => (&b"abc"[..], &b"\r\n"[..]),
    split_terminator_cr_only: b"abc\r" => (&b"abc\r"[..], &b""[..]),
    split_terminator_lf_only: b"\n" => (&b""[..], &b"\n"[..]),
    split_terminator_crlf_only: b"\r\n" => (&b""[..], &b"\r\n"[..]),
    split_terminator_empty: b"" => (&b""[..], &b""[..]),
}

macro_rules! cleaned_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let output = without_progress_rewrites($input);
                assert_eq!(String::from_utf8(output).unwrap(), $expected);
            }
        )*
    };
}

cleaned_cases! {
    cleaned_plain_text: b"plain line\n" => "plain line\n",
    cleaned_no_newline: b"plain line" => "plain line",
    cleaned_single_rewrite: b"50%\r100%\n" => "100%\n",
    cleaned_three_rewrites: b"10%\r20%\r30%\n" => "30%\n",
    cleaned_rewrite_without_newline: b"10%\r20%" => "20%",
    cleaned_trailing_cr_drops_line: b"50%\r" => "",
    cleaned_trailing_cr_after_newline: b"done\n50%\r" => "done\n",
    cleaned_crlf_preserved: b"line\r\n" => "line\r\n",
    cleaned_lf_preserved: b"\n" => "\n",
    cleaned_empty_line_crlf: b"\r\n" => "\r\n",
    cleaned_mixed_lines: b"a\r1\rab\nb\r\n" => "ab\nb\r\n",
    cleaned_unicode_rewrite: "é\rë\n".as_bytes() => "ë\n",
}

macro_rules! emitted_line_cases {
    ($($name:ident: $line:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let mut emitted: Vec<String> = Vec::new();
                emit_line($line, &mut |line: &str| emitted.push(line.to_string()));
                assert_eq!(emitted, $expected);
            }
        )*
    };
}

emitted_line_cases! {
    emit_empty_line: b"" => Vec::<String>::new(),
    emit_ascii_line: b"hello" => vec!["hello".to_string()],
    emit_invalid_utf8_replaced: b"a\xffb" => vec!["a\u{fffd}b".to_string()],
    emit_unicode_line: "héllo".as_bytes() => vec!["héllo".to_string()],
}

#[test]
fn splitter_buffers_partial_line_until_finish() {
    let mut splitter = ProgressLineSplitter::default();
    let mut lines: Vec<String> = Vec::new();
    splitter.push(b"partial", |line: &str| lines.push(line.to_string()));
    assert!(lines.is_empty());
    splitter.finish(|line: &str| lines.push(line.to_string()));
    assert_eq!(lines, ["partial"]);
}

#[test]
fn splitter_emits_complete_line_and_buffers_tail() {
    let mut splitter = ProgressLineSplitter::default();
    let mut lines: Vec<String> = Vec::new();
    splitter.push(b"first\nsecond", |line: &str| lines.push(line.to_string()));
    assert_eq!(lines, ["first"]);
    splitter.finish(|line: &str| lines.push(line.to_string()));
    assert_eq!(lines, ["first", "second"]);
}

#[test]
fn splitter_finish_without_data_emits_nothing() {
    let mut splitter = ProgressLineSplitter::default();
    let mut lines: Vec<String> = Vec::new();
    splitter.finish(|line: &str| lines.push(line.to_string()));
    assert!(lines.is_empty());
}

#[test]
fn splitter_collapses_consecutive_terminators() {
    assert_eq!(collect_lines(&[&b"a\n\nb"[..]]), "a|b");
    assert_eq!(collect_lines(&[&b"\n\n\n"[..]]), "");
    assert_eq!(collect_lines(&[&b"a\r\r\n\r\nb"[..]]), "a|b");
}

#[test]
fn splitter_handles_crlf_across_chunk_boundaries() {
    assert_eq!(collect_lines(&[&b"a\r"[..], &b"\nb"[..]]), "a|b");
}

#[test]
fn splitter_handles_lf_across_chunk_boundaries() {
    assert_eq!(collect_lines(&[&b"a"[..], &b"\nb"[..]]), "a|b");
}

#[test]
fn splitter_handles_cr_terminator_without_following_lf() {
    assert_eq!(collect_lines(&[&b"a\rb\r"[..]]), "a|b");
}

#[test]
fn splitter_reassembles_split_utf8_character() {
    assert_eq!(collect_lines(&[&b"caf\xc3"[..], &b"\xa9\n"[..]]), "café");
}

#[test]
fn splitter_handles_empty_chunks() {
    assert_eq!(
        collect_lines(&[&b""[..], &b""[..], &b"line\n"[..], &b""[..]]),
        "line"
    );
}

#[test]
fn splitter_finishes_empty_pending_without_output() {
    assert_eq!(collect_lines(&[&b"a\n"[..], &b""[..]]), "a");
}

#[test]
fn analyzer_returns_none_for_unmatched_line() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    assert_eq!(analyzer.analyze("To origin"), None);
}

#[test]
fn analyzer_reports_counting_progress() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("Counting objects: 2500").unwrap();
    assert_close(fraction, 0.025);
}

#[test]
fn analyzer_completes_previous_stage_on_later_stage() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("Compressing objects: 50%").unwrap();
    assert_close(fraction, 0.1);
}

#[test]
fn analyzer_reports_transfer_stage_with_earlier_stages_complete() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("Writing objects: 50%").unwrap();
    assert_close(fraction, 0.55);
}

#[test]
fn analyzer_reports_resolving_stage_with_earlier_stages_complete() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("Resolving deltas: 100%").unwrap();
    assert_close(fraction, 1.0);
}

#[test]
fn analyzer_clamps_fraction_at_one() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("Writing objects: 999%").unwrap();
    assert_close(fraction, 1.0);
}

#[test]
fn analyzer_ignores_unmatched_lines_after_progress() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let first = analyzer.analyze("Compressing objects: 100%").unwrap();
    assert_close(first, 0.15);
    assert_eq!(analyzer.analyze("Enumerating objects: 5"), None);
    let second = analyzer.analyze("Writing objects: 50%").unwrap();
    assert_close(second, 0.55);
}

#[test]
fn analyzer_total_fraction_starts_at_zero() {
    let analyzer = RemoteProgressAnalyzer::default();
    assert_close(analyzer.total_fraction(), 0.0);
}

#[test]
fn analyzer_weighted_progress_sums_to_one() {
    let total: f32 = TransferStage::IN_ORDER
        .into_iter()
        .map(TransferStage::weight)
        .sum();
    assert_close(total, 1.0);
}

#[test]
fn analyzer_progress_matches_case_insensitive_labels() {
    let mut analyzer = RemoteProgressAnalyzer::default();
    let fraction = analyzer.analyze("rEsOlViNg DeLtAs: 20%").unwrap();
    assert_close(fraction, 0.96);
}
