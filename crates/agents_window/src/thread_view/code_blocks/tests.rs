use super::*;

#[test]
fn hunk_starts_reads_standard_header() {
    assert_eq!(hunk_starts("@@ -1,3 +2,4 @@"), Some((1, 2)));
}

#[test]
fn hunk_starts_reads_header_without_counts() {
    assert_eq!(hunk_starts("@@ -5 +9 @@ fn main"), Some((5, 9)));
}

#[test]
fn hunk_starts_reads_zero_starts() {
    assert_eq!(hunk_starts("@@ -0,0 +1,2 @@"), Some((0, 1)));
}

#[test]
fn hunk_starts_reads_large_line_numbers() {
    assert_eq!(hunk_starts("@@ -12345,6 +12400,7 @@"), Some((12345, 12400)));
}

#[test]
fn hunk_starts_rejects_missing_marker() {
    assert_eq!(hunk_starts("-1,3 +2,4"), None);
}

#[test]
fn hunk_starts_rejects_wrong_prefix() {
    assert_eq!(hunk_starts("@@-1,3 +2,4 @@"), None);
}

#[test]
fn hunk_starts_rejects_wrong_signs() {
    assert_eq!(hunk_starts("@@ +1,3 -2,4 @@"), None);
}

#[test]
fn hunk_starts_rejects_non_numeric() {
    assert_eq!(hunk_starts("@@ -a,3 +2,4 @@"), None);
}

#[test]
fn hunk_starts_rejects_missing_new_range() {
    assert_eq!(hunk_starts("@@ -1,3 @@"), None);
}

#[test]
fn diff_line_numbers_empty_slice() {
    assert!(diff_line_numbers(&[]).is_empty());
}

#[test]
fn diff_line_numbers_context_lines_use_new_file() {
    let lines = [
        DiffLine::Hunk("@@ -1,2 +1,2 @@".into()),
        DiffLine::Context("a".into()),
        DiffLine::Context("b".into()),
    ];
    assert_eq!(diff_line_numbers(&lines), [None, Some(1), Some(2)]);
}

#[test]
fn diff_line_numbers_added_lines_increment_new_file() {
    let lines = [
        DiffLine::Hunk("@@ -1,1 +1,2 @@".into()),
        DiffLine::Added("a".into()),
        DiffLine::Added("b".into()),
    ];
    assert_eq!(diff_line_numbers(&lines), [None, Some(1), Some(2)]);
}

#[test]
fn diff_line_numbers_removed_lines_increment_old_file() {
    let lines = [
        DiffLine::Hunk("@@ -3,2 +3,1 @@".into()),
        DiffLine::Removed("a".into()),
        DiffLine::Removed("b".into()),
    ];
    assert_eq!(diff_line_numbers(&lines), [None, Some(3), Some(4)]);
}

#[test]
fn diff_line_numbers_mixed_changes_advance_independently() {
    let lines = [
        DiffLine::Hunk("@@ -5,3 +5,4 @@".into()),
        DiffLine::Context("one".into()),
        DiffLine::Removed("two".into()),
        DiffLine::Added("2".into()),
        DiffLine::Added("2b".into()),
        DiffLine::Context("three".into()),
    ];
    assert_eq!(
        diff_line_numbers(&lines),
        [None, Some(5), Some(6), Some(6), Some(7), Some(8)]
    );
}

#[test]
fn diff_line_numbers_second_hunk_resets_counters() {
    let lines = [
        DiffLine::Hunk("@@ -1,1 +1,1 @@".into()),
        DiffLine::Context("a".into()),
        DiffLine::Hunk("@@ -10,1 +11,1 @@".into()),
        DiffLine::Added("b".into()),
    ];
    assert_eq!(diff_line_numbers(&lines), [None, Some(1), None, Some(11)]);
}

#[test]
fn diff_line_numbers_invalid_hunk_keeps_running_counters() {
    let lines = [
        DiffLine::Hunk("@@ -2,1 +4,1 @@".into()),
        DiffLine::Context("a".into()),
        DiffLine::Hunk("broken".into()),
        DiffLine::Added("b".into()),
    ];
    assert_eq!(diff_line_numbers(&lines), [None, Some(4), None, Some(5)]);
}

#[test]
fn diff_line_numbers_leave_an_unplaced_hunk_without_numbers() {
    let lines = [
        DiffLine::Hunk("@@".into()),
        DiffLine::Context("a".into()),
        DiffLine::Removed("b".into()),
        DiffLine::Added("c".into()),
        DiffLine::Hunk("@@ -7,1 +7,1 @@".into()),
        DiffLine::Added("d".into()),
    ];
    assert_eq!(
        diff_line_numbers(&lines),
        [None, None, None, None, None, Some(7)]
    );
}

#[test]
fn diff_line_numbers_lines_before_hunk_start_at_zero() {
    let lines = [DiffLine::Added("a".into())];
    assert_eq!(diff_line_numbers(&lines), [Some(0)]);
}

#[test]
fn tabs_advance_to_the_next_four_column_stop() {
    assert_eq!(line_width("\t"), 4);
    assert_eq!(line_width("a\tb"), 5);
    assert_eq!(line_width("ab\tc"), 5);
    assert_eq!(line_width("abcd\te"), 9);
    assert_eq!(line_width("é\tx"), 5);
}

#[test]
fn tabs_are_drawn_as_spaces_up_to_the_next_stop() {
    assert_eq!(expand_tabs("\tx").as_ref(), "    x");
    assert_eq!(expand_tabs("a\tb").as_ref(), "a   b");
    assert_eq!(expand_tabs("abcd\tx").as_ref(), "abcd    x");
    assert_eq!(expand_tabs("é\tx").as_ref(), "é  x");
    assert_eq!(expand_tabs("no tabs").as_ref(), "no tabs");
    for line in ["\tx", "a\tb", "ab\tc", "abcd\te", "é\tx"] {
        assert_eq!(line_width(line), line_width(expand_tabs(line).as_ref()));
    }
}

#[test]
fn a_tabbed_diff_is_measured_wide_and_copied_as_written() {
    let lines = vec![DiffLine::Added("\tlet value = 1;\t// end".into())];
    let diff = PreparedDiff::new(lines.into());
    assert_eq!(diff.longest_line, 28);
    assert_eq!(diff.text(), "+\tlet value = 1;\t// end\n");
}

fn prepared_output_the_old_way(output: &str, max_lines: usize) -> PreparedOutput {
    let original: SharedString = output.to_string().into();
    let output = crate::thread::printed(&original).map_or(original, SharedString::from);
    let lines = output.lines().collect::<Vec<_>>();
    let skipped = lines.len().saturating_sub(max_lines);
    let shown = lines.get(skipped..).unwrap_or_default().join("\n").into();
    PreparedOutput {
        full: output,
        shown,
        skipped,
    }
}

#[test]
fn prepared_output_matches_the_old_way_for_every_edge() {
    let long = (0..30)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let cases = vec![
        ("", 4),
        ("", 0),
        ("a", 4),
        ("a\n", 4),
        ("a\nb\nc", 2),
        ("a\nb\nc\n", 2),
        ("a\r\nb\r\nc\r\n", 2),
        ("a\r\nb\r\nc", 2),
        ("a\r\nb\r\nc", 4),
        ("a\n\nb\n", 2),
        ("a\nb\nc", 3),
        ("a\nb\nc\n", 3),
        ("a\nb\nc", 0),
        ("\n", 1),
        ("\r\n", 1),
        (long.as_str(), 400),
        (long.as_str(), 4),
        ("a\nb\nc\n", 400),
    ];
    for (text, max_lines) in cases {
        assert_eq!(
            PreparedOutput::new(text.to_string().into(), max_lines),
            prepared_output_the_old_way(text, max_lines),
            "{text:?} with {max_lines} lines"
        );
    }
    let with_controls = "\x1b[31mred\x1b[0m\nsecond\nthird";
    assert_eq!(
        PreparedOutput::new(with_controls.into(), 2),
        prepared_output_the_old_way(with_controls, 2)
    );
    let with_crlf = format!("{long}\r\n");
    assert_eq!(
        PreparedOutput::new(with_crlf.clone().into(), 4),
        prepared_output_the_old_way(&with_crlf, 4)
    );
}

#[test]
fn prepared_output_shares_the_text_when_nothing_is_skipped() {
    let text = "line ".repeat(40);
    let output = PreparedOutput::new(text.clone().into(), 400);
    assert_eq!(output.shown, text);
    let full: &str = &output.full;
    let shown: &str = &output.shown;
    assert!(std::ptr::eq(full, shown));
}

#[test]
fn a_diff_in_the_conversation_pairs_the_lines_and_has_no_hunk_header() {
    let lines: Vec<DiffLine> = vec![
        DiffLine::Hunk("@@ -41,3 +41,3 @@".into()),
        DiffLine::Context("[dependencies]".into()),
        DiffLine::Removed("a = 1".into()),
        DiffLine::Removed("b = 1".into()),
        DiffLine::Added("a = 2".into()),
        DiffLine::Added("b = 2".into()),
        DiffLine::Hunk("@@ -90 +90 @@".into()),
        DiffLine::Added("c = 2".into()),
    ];
    let diff = PreparedDiff::new(lines.clone().into());
    let rows = diff
        .rows
        .iter()
        .map(|row| (row.line, row.number))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (Some(1), Some(41)),
            (Some(2), Some(42)),
            (Some(4), Some(42)),
            (Some(3), Some(43)),
            (Some(5), Some(43)),
            (None, None),
            (Some(7), Some(90)),
        ]
    );
    assert!(
        diff.text().starts_with("@@ -41,3 +41,3 @@\n"),
        "copied as it is"
    );
    assert_eq!(PreparedDiff::whole(lines.into()).rows.len(), 7);
}

fn excerpt_lines() -> Vec<DiffLine> {
    vec![
        DiffLine::Hunk("@@ -100,3 +100,3 @@".into()),
        DiffLine::Context("line 100".into()),
        DiffLine::Removed("line 101".into()),
        DiffLine::Added("line 101".into()),
        DiffLine::Context("line 102".into()),
        DiffLine::Hunk("@@ -110,3 +110,3 @@".into()),
        DiffLine::Context("line 110".into()),
        DiffLine::Removed("line 111".into()),
        DiffLine::Added("line 111".into()),
        DiffLine::Context("line 112".into()),
    ]
}

fn excerpt_text(last: usize) -> String {
    (100..=last)
        .map(|number| format!("line {number}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn excerpt_file(old_text: Option<String>, new_text: String) -> Arc<FileDiff> {
    Arc::new(FileDiff {
        path: std::path::PathBuf::from("/code/app/file.rs"),
        old_text,
        new_text,
    })
}

/// The diff of an excerpt that starts at line 100.
fn excerpt_diff(file: Arc<FileDiff>) -> Rc<PreparedDiff> {
    let place = SourcePlace::of(&file, Some(99));
    PreparedDiff::with_file(excerpt_lines().into(), file, place)
}

fn gap_of(diff: &PreparedDiff) -> DiffRow {
    *diff
        .rows
        .iter()
        .find(|row| row.skipped > 0)
        .expect("a gap between the hunks")
}

fn assert_expanded_gap(diff: &PreparedDiff, gap: DiffRow) {
    let expanded = diff.expanded(&HashSet::from([gap.gap_index]));
    for number in 103..=109 {
        let row = expanded
            .rows
            .iter()
            .find(|row| row.number == Some(number))
            .unwrap_or_else(|| panic!("line {number} is shown"));
        let line = row
            .line
            .and_then(|line| expanded.lines.get(line))
            .expect("the line has its text");
        assert_eq!(line, &DiffLine::Context(format!("line {number}")));
    }
}

#[test]
fn an_excerpt_starting_at_line_100_expands_with_absolute_numbers() {
    let text = excerpt_text(119);
    let file = excerpt_file(Some(text.clone()), text);
    let diff = excerpt_diff(file);
    let gap = gap_of(&diff);
    assert_eq!(gap.skipped, 7);
    assert_eq!(gap.local_start, Some(3));
    assert_expanded_gap(&diff, gap);
}

#[test]
fn a_gap_without_its_text_in_the_excerpt_cannot_expand() {
    let text = excerpt_text(109);
    let file = excerpt_file(Some(text.clone()), text);
    let diff = excerpt_diff(file);
    let gap = gap_of(&diff);
    assert_eq!(gap.skipped, 7);
    assert_eq!(gap.local_start, None);
    let expanded = diff.expanded(&HashSet::from([gap.gap_index]));
    assert_eq!(
        expanded.rows.iter().filter(|row| row.skipped > 0).count(),
        1
    );
    assert_eq!(expanded.rows.len(), diff.rows.len());
}

#[test]
fn visible_rows_are_found_at_start_gap_and_end_of_a_long_diff() {
    let mut lines = vec![
        DiffLine::Hunk("@@ -1,1 +1,1 @@".into()),
        DiffLine::Context("start".into()),
        DiffLine::Hunk("@@ -10002,19998 +10002,19998 @@".into()),
    ];
    lines.extend((0..19_998).map(|index| DiffLine::Context(format!("line {index}"))));
    let diff = PreparedDiff::whole(lines.into());
    assert_eq!(diff.rows.len(), 20_000);
    let row_height = px(22.);
    let total = diff.total_height(row_height);
    assert_eq!(total, px(440_006.));
    let top = px(1000.);
    assert_eq!(
        diff.visible_rows(row_height, top, top..top + px(100.)),
        0..5
    );
    let gap_top = top + diff.row_top(1, row_height);
    assert_eq!(
        diff.visible_rows(row_height, top, gap_top + px(4.)..gap_top + px(20.)),
        1..2
    );
    let end = top + total;
    assert_eq!(
        diff.visible_rows(row_height, top, end - px(100.)..end),
        19_995..20_000
    );
    assert!(
        diff.visible_rows(row_height, top, end..end + px(100.))
            .is_empty()
    );
}

#[test]
fn a_deleted_excerpt_expands_from_its_old_text() {
    let text = excerpt_text(119);
    let file = excerpt_file(Some(text), String::new());
    let diff = excerpt_diff(file);
    let gap = gap_of(&diff);
    assert_eq!(gap.skipped, 7);
    assert_eq!(gap.local_start, Some(3));
    assert_expanded_gap(&diff, gap);
}

#[test]
fn preparing_a_diff_does_not_read_the_text() {
    // The text holds none of the lines its place promises, so reading it would tell.
    let file = excerpt_file(None, "something else".to_string());
    let place = SourcePlace {
        lines_before: 99,
        line_count: 20,
    };
    let diff = PreparedDiff::with_file(excerpt_lines().into(), file, Some(place));
    let gap = gap_of(&diff);
    assert_eq!(gap.local_start, Some(3));
    let expanded = diff.expanded(&HashSet::from([gap.gap_index]));
    assert_eq!(expanded.rows.len(), diff.rows.len(), "nothing to show");
}
