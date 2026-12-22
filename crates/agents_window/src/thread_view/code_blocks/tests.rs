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
fn diff_line_numbers_lines_before_hunk_start_at_zero() {
    let lines = [DiffLine::Added("a".into())];
    assert_eq!(diff_line_numbers(&lines), [Some(0)]);
}
