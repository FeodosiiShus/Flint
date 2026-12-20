use std::sync::{Arc, mpsc};

use gpui::TestAppContext;
use text::{Buffer, BufferId, ReplicaId};

use super::*;

fn make_diff(
    base: &str,
    buffer_text: &str,
    cx: &mut TestAppContext,
) -> (Buffer, BufferDiffSnapshot) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        buffer_text.to_string(),
    );
    let diff = BufferDiffSnapshot::new_sync(&buffer, base.to_string(), cx);
    (buffer, diff)
}

macro_rules! diff_hunk_case {
    ($name:ident, $base:expr, $buffer_text:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut TestAppContext) {
            let buffer = Buffer::new(
                ReplicaId::LOCAL,
                BufferId::new(1).unwrap(),
                $buffer_text.to_string(),
            );
            let diff = BufferDiffSnapshot::new_sync(&buffer, $base.to_string(), cx);
            assert_hunks::<&str, _>(diff.hunks(&buffer), &buffer, $base, $expected);
        }
    };
}

diff_hunk_case!(
    diff_modify_single_line,
    "one\ntwo\nthree\n",
    "one\nHELLO\nthree\n",
    &[(1..2, "two\n", "HELLO\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_insert_at_start,
    "one\ntwo\n",
    "zero\none\ntwo\n",
    &[(0..1, "", "zero\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_insert_in_middle,
    "one\ntwo\n",
    "one\nmiddle\ntwo\n",
    &[(1..2, "", "middle\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_insert_at_end,
    "one\ntwo\n",
    "one\ntwo\nend\n",
    &[(2..3, "", "end\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_delete_at_start,
    "zero\none\ntwo\n",
    "one\ntwo\n",
    &[(0..0, "zero\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_delete_in_middle,
    "one\ntwo\nthree\n",
    "one\nthree\n",
    &[(1..1, "two\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_delete_at_end,
    "one\ntwo\nthree\n",
    "one\ntwo\n",
    &[(2..2, "three\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_replace_first_line,
    "old\nkeep\n",
    "new\nkeep\n",
    &[(0..1, "old\n", "new\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_replace_last_line,
    "keep\nold\n",
    "keep\nnew\n",
    &[(1..2, "old\n", "new\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_replace_whole_file,
    "a\nb\nc\n",
    "x\ny\nz\n",
    &[(
        0..3,
        "a\nb\nc\n",
        "x\ny\nz\n",
        DiffHunkStatus::modified_none()
    )]
);

diff_hunk_case!(
    diff_insert_multiple_lines,
    "a\nd\n",
    "a\nb\nc\nd\n",
    &[(1..3, "", "b\nc\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_delete_multiple_lines,
    "a\nb\nc\nd\n",
    "a\nd\n",
    &[(1..1, "b\nc\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_two_separated_modifications,
    "a\nb\nc\nd\ne\n",
    "a\nB\nc\nD\ne\n",
    &[
        (1..2, "b\n", "B\n", DiffHunkStatus::modified_none()),
        (3..4, "d\n", "D\n", DiffHunkStatus::modified_none())
    ]
);

diff_hunk_case!(
    diff_modification_and_insertion,
    "a\nb\nc\nd\n",
    "a\nB\nc\nNEW\nd\n",
    &[
        (1..2, "b\n", "B\n", DiffHunkStatus::modified_none()),
        (3..4, "", "NEW\n", DiffHunkStatus::added_none())
    ]
);

#[gpui::test]
async fn diff_trailing_newline_removed(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "one\ntwo".to_string(),
    );
    let diff = BufferDiffSnapshot::new_sync(&buffer, "one\ntwo\n".to_string(), cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].range, Point::new(1, 0)..Point::new(1, 3));
    assert_eq!(
        &"one\ntwo\n"[hunks[0].diff_base_byte_range.clone()],
        "two\n"
    );
    assert_eq!(
        buffer
            .text_for_range(hunks[0].range.clone())
            .collect::<String>(),
        "two"
    );
    assert_eq!(hunks[0].status(), DiffHunkStatus::modified_none());
}

diff_hunk_case!(
    diff_trailing_newline_added,
    "one\ntwo",
    "one\ntwo\n",
    &[(1..2, "two", "two\n", DiffHunkStatus::modified_none())]
);

#[gpui::test]
async fn diff_single_line_without_newline(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "world".to_string(),
    );
    let diff = BufferDiffSnapshot::new_sync(&buffer, "hello".to_string(), cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].range, Point::new(0, 0)..Point::new(0, 5));
    assert_eq!(&"hello"[hunks[0].diff_base_byte_range.clone()], "hello");
    assert_eq!(
        buffer
            .text_for_range(hunks[0].range.clone())
            .collect::<String>(),
        "world"
    );
    assert_eq!(hunks[0].status(), DiffHunkStatus::modified_none());
}

diff_hunk_case!(
    diff_empty_base_adds_content,
    "",
    "a\nb\n",
    &[(0..2, "", "a\nb\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_empty_buffer_deletes_content,
    "a\nb\n",
    "",
    &[(0..0, "a\nb\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_single_newline_buffer_replaces_content,
    "a\nb\n",
    "\n",
    &[(0..0, "a\nb", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_newline_base_replaced_with_line,
    "\n",
    "x\n",
    &[(0..1, "\n", "x\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_single_line_case_change,
    "abc\n",
    "ABC\n",
    &[(0..1, "abc\n", "ABC\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_internal_whitespace_change,
    "a b\n",
    "a  b\n",
    &[(0..1, "a b\n", "a  b\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_delete_blank_line,
    "a\n\nb\n",
    "a\nb\n",
    &[(1..1, "\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_insert_blank_line,
    "a\nb\n",
    "a\n\nb\n",
    &[(1..2, "", "\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_unicode_line_change,
    "café\n",
    "cafe\n",
    &[(0..1, "café\n", "cafe\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_emoji_line_change,
    "a😀\n",
    "a😃\n",
    &[(0..1, "a😀\n", "a😃\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_crlf_base_normalized_to_lf,
    "one\r\ntwo\r\n",
    "one\ntwo\n",
    &[]
);

diff_hunk_case!(
    diff_insert_multiple_lines_with_blank,
    "a\nz\n",
    "a\nb\n\nc\nz\n",
    &[(1..4, "", "b\n\nc\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_delete_multiple_lines_with_blank,
    "a\nb\n\nc\nz\n",
    "a\nz\n",
    &[(1..1, "b\n\nc\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_modify_middle_of_five_lines,
    "0\n1\n2\n3\n4\n",
    "0\n1\nTWO\n3\n4\n",
    &[(2..3, "2\n", "TWO\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_insert_after_first_line,
    "a\nb\n",
    "a\nx\nb\n",
    &[(1..2, "", "x\n", DiffHunkStatus::added_none())]
);

diff_hunk_case!(
    diff_modify_two_adjacent_lines,
    "a\nb\nc\nd\n",
    "a\nB\nC\nd\n",
    &[(1..3, "b\nc\n", "B\nC\n", DiffHunkStatus::modified_none())]
);

diff_hunk_case!(
    diff_replacement_with_different_line_count,
    "a\nold\nc\n",
    "a\nnew1\nnew2\nc\n",
    &[(
        1..3,
        "old\n",
        "new1\nnew2\n",
        DiffHunkStatus::modified_none()
    )]
);

diff_hunk_case!(
    diff_replacement_with_fewer_lines,
    "a\nold1\nold2\nc\n",
    "a\nnew\nc\n",
    &[(
        1..2,
        "old1\nold2\n",
        "new\n",
        DiffHunkStatus::modified_none()
    )]
);

diff_hunk_case!(
    diff_identical_content_has_no_hunks,
    "same\ntext\n",
    "same\ntext\n",
    &[]
);

diff_hunk_case!(diff_empty_both_has_no_hunks, "", "", &[]);

diff_hunk_case!(
    diff_single_line_deleted_to_special_newline,
    "a\n",
    "\n",
    &[(0..0, "a", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_single_line_deleted_to_empty,
    "a\n",
    "",
    &[(0..0, "a\n", "", DiffHunkStatus::deleted_none())]
);

diff_hunk_case!(
    diff_two_separated_insertions,
    "a\nc\n",
    "a\nb\nc\nd\n",
    &[
        (1..2, "", "b\n", DiffHunkStatus::added_none()),
        (3..4, "", "d\n", DiffHunkStatus::added_none())
    ]
);

diff_hunk_case!(
    diff_two_separated_deletions,
    "a\nb\nc\nd\ne\n",
    "a\nc\ne\n",
    &[
        (1..1, "b\n", "", DiffHunkStatus::deleted_none()),
        (2..2, "d\n", "", DiffHunkStatus::deleted_none())
    ]
);

diff_hunk_case!(
    diff_modification_then_deletion_then_insertion_merged,
    "a\nb\nc\nd\ne\nf\ng\n",
    "a\nB\nc\nNEW\ne\nf\ng\n",
    &[
        (1..2, "b\n", "B\n", DiffHunkStatus::modified_none()),
        (3..4, "d\n", "NEW\n", DiffHunkStatus::modified_none())
    ]
);

diff_hunk_case!(
    diff_insertion_before_modification,
    "a\nb\nc\nd\n",
    "a\nNEW\nb\nC\nd\n",
    &[
        (1..2, "", "NEW\n", DiffHunkStatus::added_none()),
        (3..4, "c\n", "C\n", DiffHunkStatus::modified_none())
    ]
);

diff_hunk_case!(
    diff_deletion_and_modification,
    "a\nb\nc\nd\ne\n",
    "a\nc\nD\ne\n",
    &[
        (1..1, "b\n", "", DiffHunkStatus::deleted_none()),
        (2..3, "d\n", "D\n", DiffHunkStatus::modified_none())
    ]
);

diff_hunk_case!(
    diff_leading_tab_replaced_by_spaces,
    "\tif x\n",
    "  if x\n",
    &[(
        0..1,
        "\tif x\n",
        "  if x\n",
        DiffHunkStatus::modified_none()
    )]
);

diff_hunk_case!(
    diff_long_line_replacement,
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n",
    &[(
        0..1,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n",
        DiffHunkStatus::modified_none()
    )]
);

#[gpui::test]
async fn diff_identical_reports_empty_and_counts(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("same\ntext\n", "same\ntext\n", cx);
    assert!(diff.is_empty());
    assert_eq!(diff.hunks(&buffer).count(), 0);
    assert_eq!(
        diff.raw_hunks_intersecting_range(
            Anchor::min_max_range_for_buffer(buffer.remote_id()),
            &buffer
        )
        .count(),
        0
    );
    assert_eq!(diff.changed_row_counts(), (0, 0));
    assert!(diff.base_text_exists());
    assert_eq!(diff.base_text_string().as_deref(), Some("same\ntext\n"));
    assert_eq!(diff.buffer_id(), buffer.remote_id());
    assert_eq!(
        diff.buffer_snapshot().version(),
        buffer.snapshot().version()
    );
    assert!(diff.base_texts_definitely_eq(&diff));
    assert!(diff.secondary_diff().is_none());
}

#[gpui::test]
async fn diff_base_text_string_returns_base(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("alpha\nbeta\n", "alpha\ngamma\n", cx);
    assert_eq!(diff.base_text_string().as_deref(), Some("alpha\nbeta\n"));
}

#[gpui::test]
async fn diff_base_text_string_empty_base_is_some_empty(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("", "content\n", cx);
    assert_eq!(diff.base_text_string().as_deref(), Some(""));
}

#[gpui::test]
async fn diff_base_texts_definitely_eq_false_for_different_bases(cx: &mut TestAppContext) {
    let (_, first) = make_diff("one\n", "one\n", cx);
    let (_, second) = make_diff("two\n", "one\n", cx);
    assert!(!first.base_texts_definitely_eq(&second));
}

#[gpui::test]
async fn diff_base_texts_definitely_eq_for_both_empty_bases(cx: &mut TestAppContext) {
    let (_, first) = make_diff("", "content\n", cx);
    let (_, second) = make_diff("", "other\n", cx);
    assert!(first.base_texts_definitely_eq(&second));
}

#[gpui::test]
async fn diff_hunks_order_and_ranges(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 3);
    assert_eq!(
        hunks
            .iter()
            .map(|hunk| hunk.range.clone())
            .collect::<Vec<_>>(),
        vec![
            Point::new(1, 0)..Point::new(2, 0),
            Point::new(3, 0)..Point::new(4, 0),
            Point::new(6, 0)..Point::new(7, 0)
        ]
    );
    assert_eq!(
        hunks
            .iter()
            .map(|hunk| hunk.diff_base_byte_range.clone())
            .collect::<Vec<_>>(),
        vec![2..4, 6..6, 10..12]
    );
    assert_eq!(
        hunks.iter().map(DiffHunk::status).collect::<Vec<_>>(),
        vec![
            DiffHunkStatus::modified_none(),
            DiffHunkStatus::added_none(),
            DiffHunkStatus::modified_none()
        ]
    );
}

#[gpui::test]
async fn diff_hunks_intersecting_subranges(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let count = |range: Range<Point>| {
        let anchors = buffer.anchor_before(range.start)..buffer.anchor_before(range.end);
        diff.hunks_intersecting_range(anchors, &buffer).count()
    };
    assert_eq!(count(Point::new(0, 0)..Point::new(0, 1)), 0);
    assert_eq!(count(Point::new(1, 0)..Point::new(2, 0)), 1);
    assert_eq!(count(Point::new(3, 0)..Point::new(4, 0)), 1);
    assert_eq!(count(Point::new(6, 0)..Point::new(7, 0)), 1);
    assert_eq!(count(Point::new(1, 0)..Point::new(4, 0)), 2);
    assert_eq!(count(Point::new(1, 0)..Point::new(7, 0)), 3);
}

#[gpui::test]
async fn diff_hunks_intersecting_range_rev_returns_reverse_order(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let anchors = Anchor::min_max_range_for_buffer(buffer.remote_id());
    let ranges: Vec<_> = diff
        .hunks_intersecting_range_rev(anchors, &buffer)
        .map(|hunk| hunk.range)
        .collect();
    assert_eq!(
        ranges,
        vec![
            Point::new(6, 0)..Point::new(7, 0),
            Point::new(3, 0)..Point::new(4, 0),
            Point::new(1, 0)..Point::new(2, 0)
        ]
    );
}

#[gpui::test]
async fn diff_raw_hunks_ignore_pending_status(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let raw: Vec<_> = diff
        .raw_hunks_intersecting_range(
            Anchor::min_max_range_for_buffer(buffer.remote_id()),
            &buffer,
        )
        .collect();
    assert_eq!(raw.len(), 3);
    assert!(
        raw.iter()
            .all(|hunk| hunk.secondary_status == DiffHunkSecondaryStatus::NoSecondaryHunk)
    );
}

#[gpui::test]
async fn diff_hunks_intersecting_base_text_range(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    assert_eq!(
        diff.hunks_intersecting_base_text_range(0..12, &buffer)
            .count(),
        3
    );
    assert_eq!(
        diff.hunks_intersecting_base_text_range(3..4, &buffer)
            .count(),
        1
    );
    assert_eq!(
        diff.hunks_intersecting_base_text_range(6..6, &buffer)
            .count(),
        1
    );
    assert_eq!(
        diff.hunks_intersecting_base_text_range(10..12, &buffer)
            .count(),
        1
    );
    assert_eq!(
        diff.hunks_intersecting_base_text_range(7..9, &buffer)
            .count(),
        0
    );
}

#[gpui::test]
async fn diff_hunks_intersecting_base_text_range_rev_order(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let ranges: Vec<_> = diff
        .hunks_intersecting_base_text_range_rev(0..12, &buffer)
        .map(|hunk| hunk.range)
        .collect();
    assert_eq!(
        ranges,
        vec![
            Point::new(6, 0)..Point::new(7, 0),
            Point::new(3, 0)..Point::new(4, 0),
            Point::new(1, 0)..Point::new(2, 0)
        ]
    );
}

#[gpui::test]
async fn diff_hunks_in_row_range(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let middle: Vec<_> = diff.hunks_in_row_range(3..4, &buffer).collect();
    assert_eq!(middle.len(), 1);
    assert_eq!(middle[0].range, Point::new(3, 0)..Point::new(4, 0));
    let first: Vec<_> = diff.hunks_in_row_range(1..2, &buffer).collect();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].range, Point::new(1, 0)..Point::new(2, 0));
}

#[gpui::test]
async fn diff_range_to_hunk_range_whole_buffer(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let anchors = Anchor::min_max_range_for_buffer(buffer.remote_id());
    let (anchor_range, base_range) = diff.range_to_hunk_range(anchors, &buffer);
    let anchor_range = anchor_range.expect("hunks exist");
    assert_eq!(anchor_range.start.to_point(&buffer), Point::new(1, 0));
    assert_eq!(anchor_range.end.to_point(&buffer), Point::new(7, 0));
    assert_eq!(base_range, Some(2..12));
}

#[gpui::test]
async fn diff_range_to_hunk_range_single_middle_hunk(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let range = buffer.anchor_before(Point::new(3, 0))..buffer.anchor_before(Point::new(4, 0));
    let (anchor_range, base_range) = diff.range_to_hunk_range(range, &buffer);
    let anchor_range = anchor_range.expect("hunk exists");
    assert_eq!(anchor_range.start.to_point(&buffer), Point::new(3, 0));
    assert_eq!(anchor_range.end.to_point(&buffer), Point::new(4, 0));
    assert_eq!(base_range, Some(6..6));
}

#[gpui::test]
async fn diff_range_to_hunk_range_without_hunks_is_none(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let range = buffer.anchor_before(Point::new(0, 0))..buffer.anchor_before(Point::new(0, 0));
    assert_eq!(diff.range_to_hunk_range(range, &buffer), (None, None));
}

#[gpui::test]
async fn diff_changed_row_counts_mixed_hunks(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    assert_eq!(diff.changed_row_counts(), (3, 2));
}

#[gpui::test]
async fn diff_changed_row_counts_additions_only(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("a\n", "a\nb\nc\n", cx);
    assert_eq!(diff.changed_row_counts(), (2, 0));
}

#[gpui::test]
async fn diff_changed_row_counts_deletions_only(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("a\nb\nc\n", "a\n", cx);
    assert_eq!(diff.changed_row_counts(), (0, 2));
}

#[gpui::test]
async fn diff_changed_row_counts_modifications_only(cx: &mut TestAppContext) {
    let (_, diff) = make_diff("a\nb\n", "A\nB\n", cx);
    assert_eq!(diff.changed_row_counts(), (2, 2));
}

#[gpui::test]
async fn diff_unchanged_range_identity_point_mapping(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("one\ntwo\nthree\n", "one\ntwo\nthree\n", cx);
    let point = Point::new(1, 2);
    assert_eq!(diff.buffer_point_to_base_text_point(point, &buffer), point);
    assert_eq!(diff.base_text_point_to_buffer_point(point, &buffer), point);
}

#[gpui::test]
async fn diff_unchanged_range_identity_range_mapping(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("one\ntwo\nthree\n", "one\ntwo\nthree\n", cx);
    let point = Point::new(2, 1);
    assert_eq!(
        diff.buffer_point_to_base_text_range(point, &buffer),
        point..point
    );
    assert_eq!(
        diff.base_text_point_to_buffer_range(point, &buffer),
        point..point
    );
}

#[gpui::test]
async fn diff_base_text_range_for_buffer_range_maps_unchanged_line(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let range = buffer.anchor_before(Point::new(4, 0))..buffer.anchor_before(Point::new(4, 1));
    assert_eq!(diff.base_text_range_for_buffer_range(range, &buffer), 6..7);
}

#[gpui::test]
async fn diff_word_diffs_for_single_word_change(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("hello world\n", "hello there\n", cx);
    let hunk = diff.hunks(&buffer).next().expect("hunk");
    assert!(!hunk.base_word_diffs.is_empty());
    assert_eq!(hunk.base_word_diffs.len(), hunk.buffer_word_diffs.len());
    assert!(
        hunk.base_word_diffs
            .iter()
            .any(|range| &"hello world\n"[range.clone()] == "world")
    );
    assert!(
        hunk.buffer_word_diffs
            .iter()
            .any(|range| &buffer.text()[range.to_offset(&buffer)] == "there")
    );
}

#[gpui::test]
async fn diff_word_diffs_empty_for_insertion(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nc\n", "a\nb\nc\n", cx);
    let hunk = diff.hunks(&buffer).next().expect("hunk");
    assert_eq!(hunk.status(), DiffHunkStatus::added_none());
    assert!(hunk.base_word_diffs.is_empty());
    assert!(hunk.buffer_word_diffs.is_empty());
}

#[gpui::test]
async fn diff_word_diffs_empty_for_deletion(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\n", "a\nc\n", cx);
    let hunk = diff.hunks(&buffer).next().expect("hunk");
    assert_eq!(hunk.status(), DiffHunkStatus::deleted_none());
    assert!(hunk.base_word_diffs.is_empty());
    assert!(hunk.buffer_word_diffs.is_empty());
}

#[gpui::test]
async fn diff_word_diffs_empty_for_many_lines(cx: &mut TestAppContext) {
    let base = "b1 one\nb2 two\nb3 three\nb4 four\nb5 five\nb6 six\n";
    let buffer_text = "c1 one\nc2 two\nc3 three\nc4 four\nc5 five\nc6 six\n";
    let (buffer, diff) = make_diff(base, buffer_text, cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].range, Point::new(0, 0)..Point::new(6, 0));
    assert!(hunks[0].base_word_diffs.is_empty());
    assert!(hunks[0].buffer_word_diffs.is_empty());
}

#[gpui::test]
async fn diff_secondary_status_overlap(cx: &mut TestAppContext) {
    let head = "a\nb\nc\nd\n";
    let index = "a\nB\nC!\nd\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB!\nC!\nd\n".to_string(),
    );
    let head_diff = cx.new(|cx| BufferDiff::new_with_base_text(head, &buffer, cx));
    let index_diff = cx.new(|cx| BufferDiff::new_with_base_text(index, &buffer, cx));
    head_diff.update(cx, |diff, _| diff.set_secondary_diff(index_diff));
    head_diff.update(cx, |diff, cx| {
        let hunks: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].secondary_status,
            DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk
        );
    });
}

#[gpui::test]
async fn diff_secondary_status_partial_overlap(cx: &mut TestAppContext) {
    let head = "a\nb\nc\nd\n";
    let index = "a\nB\nC\nd\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB!\nC!\nd\n".to_string(),
    );
    let head_diff = cx.new(|cx| BufferDiff::new_with_base_text(head, &buffer, cx));
    let index_diff = cx.new(|cx| BufferDiff::new_with_base_text(index, &buffer, cx));
    head_diff.update(cx, |diff, _| diff.set_secondary_diff(index_diff));
    head_diff.update(cx, |diff, cx| {
        let hunks: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].secondary_status,
            DiffHunkSecondaryStatus::HasSecondaryHunk
        );
    });
}

#[gpui::test]
async fn diff_operations_default_none_and_set(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new(&buffer, None, None, cx));
    assert!(diff.read_with(cx, |diff, _| diff.operations().is_none()));
    diff.update(cx, |diff, _| {
        diff.set_operations(Arc::new(RestoreDiffOperations))
    });
    let operations = diff
        .read_with(cx, |diff, _| diff.operations())
        .expect("operations set");
    assert!(!operations.supports_staging());
    assert!(!operations.supports_unstaging());
    assert!(operations.supports_restore());
}

#[gpui::test]
async fn diff_new_with_base_text_sets_test_operations(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("b\n", &buffer, cx));
    let operations = diff
        .read_with(cx, |diff, _| diff.operations())
        .expect("test operations set");
    assert!(operations.supports_staging());
    assert!(operations.supports_unstaging());
    assert!(operations.supports_restore());
}

#[gpui::test]
async fn diff_secondary_diff_getter_and_setter(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let first = cx.new(|cx| BufferDiff::new_with_base_text("b\n", &buffer, cx));
    let second = cx.new(|cx| BufferDiff::new_with_base_text("c\n", &buffer, cx));
    assert!(first.read_with(cx, |diff, _| diff.secondary_diff().is_none()));
    first.update(cx, |diff, _| diff.set_secondary_diff(second.clone()));
    assert_eq!(
        first.read_with(cx, |diff, _| diff
            .secondary_diff()
            .map(|diff| diff.entity_id())),
        Some(second.entity_id())
    );
}

#[gpui::test]
async fn diff_new_unchanged_has_empty_snapshot(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "content\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_unchanged(&buffer, None, None, cx));
    let snapshot = diff.read_with(cx, |diff, cx| diff.snapshot(cx));
    assert!(snapshot.is_empty());
    assert_eq!(snapshot.base_text_string().as_deref(), Some("content\n"));
}

#[gpui::test]
async fn diff_new_entity_snapshot_is_empty(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new(&buffer, None, None, cx));
    let snapshot = diff.read_with(cx, |diff, cx| diff.snapshot(cx));
    assert!(snapshot.is_empty());
}

#[gpui::test]
async fn diff_unstage_staged_hunks_produces_head_replacement(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "head\nTEXT\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("head\ntext\n", &buffer, cx));
    let hunks: Vec<_> = diff.read_with(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).collect());
    assert_eq!(hunks.len(), 1);
    let edits = diff.read_with(cx, |diff, _| diff.unstage_staged_hunks(&hunks, &buffer));
    let edits = edits.expect("edits available");
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].0, 5..10);
    assert_eq!(edits[0].1.as_ref(), "text\n");
}

#[gpui::test]
async fn diff_unstage_staged_hunks_without_snapshot_returns_empty(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new(&buffer, None, None, cx));
    let edits = diff.read_with(cx, |diff, _| diff.unstage_staged_hunks(&[], &buffer));
    assert_eq!(edits.map(|edits| edits.len()), Some(0));
}

#[gpui::test]
async fn diff_mark_all_hunks_pending_stage_sets_removal_pending(cx: &mut TestAppContext) {
    let head = "a\nb\nc\n";
    let index = "a\nB\nc\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB!\nc\n".to_string(),
    );
    let unstaged = cx.new(|cx| BufferDiff::new_with_base_text(index, &buffer, cx));
    let uncommitted = cx.new(|cx| {
        let mut diff = BufferDiff::new_with_base_text(head, &buffer, cx);
        diff.set_secondary_diff(unstaged.clone());
        diff
    });
    uncommitted.update(cx, |diff, cx| {
        let before: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
        assert_eq!(before.len(), 1);
        assert_eq!(
            before[0].secondary_status,
            DiffHunkSecondaryStatus::HasSecondaryHunk
        );
        diff.mark_all_hunks_pending(true, &buffer, cx);
        let after: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
        assert_eq!(after.len(), 1);
        assert_eq!(
            after[0].secondary_status,
            DiffHunkSecondaryStatus::SecondaryHunkRemovalPending
        );
    });
}

#[gpui::test]
async fn diff_mark_all_hunks_pending_unstage_sets_addition_pending(cx: &mut TestAppContext) {
    let head = "a\nb\nc\n";
    let index = "a\nB\nc\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\nc\n".to_string(),
    );
    let unstaged = cx.new(|cx| BufferDiff::new_with_base_text(index, &buffer, cx));
    let uncommitted = cx.new(|cx| {
        let mut diff = BufferDiff::new_with_base_text(head, &buffer, cx);
        diff.set_secondary_diff(unstaged.clone());
        diff
    });
    uncommitted.update(cx, |diff, cx| {
        diff.mark_all_hunks_pending(false, &buffer, cx);
        let after: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
        assert_eq!(after.len(), 1);
        assert_eq!(
            after[0].secondary_status,
            DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
        );
    });
}

#[gpui::test]
async fn diff_suppress_all_hunks_pending_hides_hunks(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("a\nb\n", &buffer, cx));
    diff.update(cx, |diff, cx| {
        assert_eq!(diff.snapshot(cx).hunks(&buffer).count(), 1);
        diff.suppress_all_hunks_pending(&buffer, cx);
        assert_eq!(diff.snapshot(cx).hunks(&buffer).count(), 0);
        assert_eq!(
            diff.snapshot(cx)
                .raw_hunks_intersecting_range(
                    Anchor::min_max_range_for_buffer(buffer.remote_id()),
                    &buffer
                )
                .count(),
            1
        );
    });
}

#[gpui::test]
async fn diff_clear_pending_hunks_restores_and_emits_event(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("a\nb\n", &buffer, cx));
    diff.update(cx, |diff, cx| {
        diff.suppress_all_hunks_pending(&buffer, cx);
    });
    let (tx, rx) = mpsc::channel();
    let subscription =
        cx.update(|cx| cx.subscribe(&diff, move |_, event, _| tx.send(event.clone()).unwrap()));
    diff.update(cx, |diff, cx| diff.clear_pending_hunks(cx));
    drop(subscription);
    let events: Vec<_> = rx.try_iter().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        BufferDiffEvent::DiffChanged(change) => {
            assert!(change.changed_range.is_some());
            assert!(change.base_text_changed_range.is_some());
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(
        diff.update(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).count()),
        1
    );
}

#[gpui::test]
async fn diff_clear_pending_hunks_without_pending_emits_nothing(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("a\nb\n", &buffer, cx));
    let (tx, rx) = mpsc::channel();
    let subscription =
        cx.update(|cx| cx.subscribe(&diff, move |_, event, _| tx.send(event.clone()).unwrap()));
    diff.update(cx, |diff, cx| diff.clear_pending_hunks(cx));
    drop(subscription);
    assert!(rx.try_iter().next().is_none());
}

#[gpui::test]
async fn diff_set_pending_hunks_empty_emits_nothing(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("a\nb\n", &buffer, cx));
    let (tx, rx) = mpsc::channel();
    let subscription =
        cx.update(|cx| cx.subscribe(&diff, move |_, event, _| tx.send(event.clone()).unwrap()));
    diff.update(cx, |diff, cx| diff.set_pending_hunks(&[], &buffer, cx));
    drop(subscription);
    assert!(rx.try_iter().next().is_none());
}

#[gpui::test]
async fn diff_set_pending_hunks_emits_changed_range(cx: &mut TestAppContext) {
    let base = "a\nb\nc\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\nc\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text(base, &buffer, cx));
    let hunk = diff.read_with(cx, |diff, cx| {
        diff.snapshot(cx).hunks(&buffer).next().unwrap()
    });
    let pending = PendingHunk::new(
        hunk.buffer_range,
        hunk.diff_base_byte_range,
        buffer.version(),
        PendingSense::Suppress,
    );
    let (tx, rx) = mpsc::channel();
    let subscription =
        cx.update(|cx| cx.subscribe(&diff, move |_, event, _| tx.send(event.clone()).unwrap()));
    diff.update(cx, |diff, cx| {
        diff.set_pending_hunks(&[pending], &buffer, cx)
    });
    drop(subscription);
    let events: Vec<_> = rx.try_iter().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        BufferDiffEvent::DiffChanged(change) => {
            let range = change.changed_range.clone().expect("changed range");
            assert_eq!(range.start.to_point(&buffer), Point::new(1, 0));
            assert_eq!(range.end.to_point(&buffer), Point::new(2, 0));
            assert_eq!(change.base_text_changed_range, Some(2..4));
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(
        diff.read_with(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).count()),
        0
    );
}

macro_rules! status_case {
    ($name:ident, $ctor:ident, $kind:expr, $secondary:expr) => {
        #[test]
        fn $name() {
            let status = DiffHunkStatus::$ctor($secondary);
            assert_eq!(status.kind, $kind);
            assert_eq!(status.secondary, $secondary);
            assert_eq!(status.is_added(), $kind == DiffHunkStatusKind::Added);
            assert_eq!(status.is_modified(), $kind == DiffHunkStatusKind::Modified);
            assert_eq!(status.is_deleted(), $kind == DiffHunkStatusKind::Deleted);
            assert_eq!(
                status.has_secondary_hunk(),
                matches!(
                    $secondary,
                    DiffHunkSecondaryStatus::HasSecondaryHunk
                        | DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
                        | DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk
                )
            );
            assert_eq!(
                status.is_pending(),
                matches!(
                    $secondary,
                    DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
                        | DiffHunkSecondaryStatus::SecondaryHunkRemovalPending
                )
            );
        }
    };
}

status_case!(
    status_added_has_secondary,
    added,
    DiffHunkStatusKind::Added,
    DiffHunkSecondaryStatus::HasSecondaryHunk
);
status_case!(
    status_added_overlaps,
    added,
    DiffHunkStatusKind::Added,
    DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk
);
status_case!(
    status_added_none_secondary,
    added,
    DiffHunkStatusKind::Added,
    DiffHunkSecondaryStatus::NoSecondaryHunk
);
status_case!(
    status_added_addition_pending,
    added,
    DiffHunkStatusKind::Added,
    DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
);
status_case!(
    status_added_removal_pending,
    added,
    DiffHunkStatusKind::Added,
    DiffHunkSecondaryStatus::SecondaryHunkRemovalPending
);
status_case!(
    status_modified_has_secondary,
    modified,
    DiffHunkStatusKind::Modified,
    DiffHunkSecondaryStatus::HasSecondaryHunk
);
status_case!(
    status_modified_overlaps,
    modified,
    DiffHunkStatusKind::Modified,
    DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk
);
status_case!(
    status_modified_none_secondary,
    modified,
    DiffHunkStatusKind::Modified,
    DiffHunkSecondaryStatus::NoSecondaryHunk
);
status_case!(
    status_modified_addition_pending,
    modified,
    DiffHunkStatusKind::Modified,
    DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
);
status_case!(
    status_modified_removal_pending,
    modified,
    DiffHunkStatusKind::Modified,
    DiffHunkSecondaryStatus::SecondaryHunkRemovalPending
);
status_case!(
    status_deleted_has_secondary,
    deleted,
    DiffHunkStatusKind::Deleted,
    DiffHunkSecondaryStatus::HasSecondaryHunk
);
status_case!(
    status_deleted_overlaps,
    deleted,
    DiffHunkStatusKind::Deleted,
    DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk
);
status_case!(
    status_deleted_none_secondary,
    deleted,
    DiffHunkStatusKind::Deleted,
    DiffHunkSecondaryStatus::NoSecondaryHunk
);
status_case!(
    status_deleted_addition_pending,
    deleted,
    DiffHunkStatusKind::Deleted,
    DiffHunkSecondaryStatus::SecondaryHunkAdditionPending
);
status_case!(
    status_deleted_removal_pending,
    deleted,
    DiffHunkStatusKind::Deleted,
    DiffHunkSecondaryStatus::SecondaryHunkRemovalPending
);

#[test]
fn status_added_none_constructor() {
    let status = DiffHunkStatus::added_none();
    assert_eq!(status.kind, DiffHunkStatusKind::Added);
    assert_eq!(status.secondary, DiffHunkSecondaryStatus::NoSecondaryHunk);
    assert!(!status.has_secondary_hunk());
    assert!(!status.is_pending());
}

#[test]
fn status_modified_none_constructor() {
    let status = DiffHunkStatus::modified_none();
    assert_eq!(status.kind, DiffHunkStatusKind::Modified);
    assert_eq!(status.secondary, DiffHunkSecondaryStatus::NoSecondaryHunk);
    assert!(!status.has_secondary_hunk());
    assert!(!status.is_pending());
}

#[test]
fn status_deleted_none_constructor() {
    let status = DiffHunkStatus::deleted_none();
    assert_eq!(status.kind, DiffHunkStatusKind::Deleted);
    assert_eq!(status.secondary, DiffHunkSecondaryStatus::NoSecondaryHunk);
    assert!(!status.has_secondary_hunk());
    assert!(!status.is_pending());
}

#[test]
fn restore_diff_operations_support_flags() {
    assert!(!RestoreDiffOperations.supports_staging());
    assert!(!RestoreDiffOperations.supports_unstaging());
    assert!(RestoreDiffOperations.supports_restore());
}

#[test]
fn test_diff_operations_support_flags() {
    assert!(TestDiffOperations.supports_staging());
    assert!(TestDiffOperations.supports_unstaging());
    assert!(TestDiffOperations.supports_restore());
}

#[test]
fn max_word_diff_line_count_constant() {
    assert_eq!(MAX_WORD_DIFF_LINE_COUNT, 5);
}

#[test]
fn max_word_diff_line_count_is_positive() {
    assert!(MAX_WORD_DIFF_LINE_COUNT > 0);
}

#[test]
fn pending_hunk_new_stores_fields() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let range = buffer.anchor_before(Point::new(0, 0))..buffer.anchor_before(Point::new(1, 0));
    let version = buffer.version();
    let pending = PendingHunk::new(range.clone(), 1..3, version.clone(), PendingSense::Suppress);
    assert_eq!(pending.buffer_range, range);
    assert_eq!(pending.diff_base_byte_range, 1..3);
    assert_eq!(pending.buffer_version, version);
    assert_eq!(pending.sense, PendingSense::Suppress);
}

#[test]
fn pending_hunk_new_with_set_secondary_status() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let range = buffer.anchor_before(Point::new(0, 0))..buffer.anchor_before(Point::new(1, 0));
    let pending = PendingHunk::new(
        range,
        0..0,
        buffer.version(),
        PendingSense::SetSecondaryStatus { stage: true },
    );
    assert_eq!(
        pending.sense,
        PendingSense::SetSecondaryStatus { stage: true }
    );
    assert_ne!(
        pending.sense,
        PendingSense::SetSecondaryStatus { stage: false }
    );
}

#[test]
fn pending_sense_suppress_differs_from_set_status() {
    assert_ne!(
        PendingSense::Suppress,
        PendingSense::SetSecondaryStatus { stage: false }
    );
    assert_ne!(
        PendingSense::Suppress,
        PendingSense::SetSecondaryStatus { stage: true }
    );
}

#[test]
fn diff_hunk_created_file_true_for_full_empty_base_range() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let hunk = DiffHunk {
        range: Point::zero()..Point::new(2, 0),
        buffer_range: Anchor::min_max_range_for_buffer(buffer.remote_id()),
        diff_base_byte_range: 0..0,
        secondary_status: DiffHunkSecondaryStatus::NoSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert!(hunk.is_created_file());
    assert_eq!(hunk.status(), DiffHunkStatus::added_none());
}

#[test]
fn diff_hunk_created_file_false_for_nonempty_base_range() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let hunk = DiffHunk {
        range: Point::zero()..Point::new(2, 0),
        buffer_range: Anchor::min_max_range_for_buffer(buffer.remote_id()),
        diff_base_byte_range: 0..2,
        secondary_status: DiffHunkSecondaryStatus::NoSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert!(!hunk.is_created_file());
    assert_eq!(hunk.status(), DiffHunkStatus::modified_none());
}

#[test]
fn diff_hunk_status_deleted_when_buffer_range_empty() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let point = buffer.anchor_before(Point::new(1, 0));
    let hunk = DiffHunk {
        range: Point::new(1, 0)..Point::new(1, 0),
        buffer_range: point..point,
        diff_base_byte_range: 2..4,
        secondary_status: DiffHunkSecondaryStatus::NoSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert_eq!(hunk.status(), DiffHunkStatus::deleted_none());
}

#[test]
fn diff_hunk_status_modified_with_secondary() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let hunk = DiffHunk {
        range: Point::new(0, 0)..Point::new(1, 0),
        buffer_range: buffer.anchor_before(Point::new(0, 0))
            ..buffer.anchor_before(Point::new(1, 0)),
        diff_base_byte_range: 0..2,
        secondary_status: DiffHunkSecondaryStatus::HasSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert_eq!(
        hunk.status(),
        DiffHunkStatus::modified(DiffHunkSecondaryStatus::HasSecondaryHunk)
    );
}

#[test]
fn diff_hunk_created_file_false_for_partial_range() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let hunk = DiffHunk {
        range: Point::zero()..Point::new(1, 0),
        buffer_range: buffer.anchor_before(Point::new(0, 0))
            ..buffer.anchor_before(Point::new(1, 0)),
        diff_base_byte_range: 0..0,
        secondary_status: DiffHunkSecondaryStatus::NoSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert!(!hunk.is_created_file());
}

#[test]
fn diff_hunk_status_added_with_secondary_status() {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nb\n".to_string(),
    );
    let hunk = DiffHunk {
        range: Point::new(1, 0)..Point::new(2, 0),
        buffer_range: buffer.anchor_before(Point::new(1, 0))
            ..buffer.anchor_before(Point::new(2, 0)),
        diff_base_byte_range: 0..0,
        secondary_status: DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk,
        buffer_word_diffs: Vec::new(),
        base_word_diffs: Vec::new(),
    };
    assert_eq!(
        hunk.status(),
        DiffHunkStatus::added(DiffHunkSecondaryStatus::OverlapsWithSecondaryHunk)
    );
}
