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
