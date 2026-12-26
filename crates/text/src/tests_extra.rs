#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1212 lines")
)]
use std::{
    borrow::Cow,
    cmp::Ordering,
    sync::Arc,
    time::{Duration, Instant},
};

use super::*;

fn make_buffer(text: &str) -> Buffer {
    Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), text)
}

fn bid() -> BufferId {
    BufferId::new(1).unwrap()
}

macro_rules! edit_case {
    ($name:ident, initial: $initial:expr, range: $range:expr, text: $text:expr, expected: $expected:expr) => {
        #[test]
        fn $name() {
            let mut buffer = make_buffer($initial);
            buffer.edit([($range, $text)]);
            assert_eq!(buffer.text(), $expected);
            buffer.check_invariants();
        }
    };
}

macro_rules! indent_case {
    ($name:ident, $input:expr, tabs: $tabs:expr, spaces: $spaces:expr, blank: $blank:expr) => {
        #[test]
        fn $name() {
            let indent = LineIndent::from($input);
            assert_eq!(indent.tabs, $tabs);
            assert_eq!(indent.spaces, $spaces);
            assert_eq!(indent.is_line_blank(), $blank);
            assert_eq!(indent.raw_len(), $tabs + $spaces);
        }
    };
}

macro_rules! line_ending_detect_case {
    ($name:ident, $text:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(LineEnding::detect($text), $expected);
        }
    };
}

macro_rules! buffer_offset_point_case {
    ($name:ident, text: $text:expr, offset: $offset:expr, row: $row:expr, col: $col:expr) => {
        #[test]
        fn $name() {
            let buffer = make_buffer($text);
            let point = Point::new($row, $col);
            assert_eq!(buffer.offset_to_point($offset), point);
            assert_eq!(buffer.point_to_offset(point), $offset.min($text.len()));
        }
    };
}

macro_rules! selection_head_tail_case {
    ($name:ident, start: $start:expr, end: $end:expr, reversed: $reversed:expr, head: $head:expr, tail: $tail:expr) => {
        #[test]
        fn $name() {
            let selection = Selection {
                id: 1,
                start: $start,
                end: $end,
                reversed: $reversed,
                goal: SelectionGoal::None,
            };
            assert_eq!(selection.head(), $head);
            assert_eq!(selection.tail(), $tail);
            assert_eq!(selection.is_empty(), $start == $end);
            assert_eq!(selection.range(), $start..$end);
        }
    };
}

macro_rules! patch_push_case {
    ($name:ident, initial: [$(($os:expr, $oe:expr, $ns:expr, $ne:expr)),*], push: ($pos:expr, $poe:expr, $pns:expr, $pne:expr), expected: [$(($eos:expr, $eoe:expr, $ens:expr, $ene:expr)),*]) => {
        #[test]
        fn $name() {
            let mut patch = Patch::new(vec![
                $(Edit { old: $os..$oe, new: $ns..$ne }),*
            ]);
            patch.push(Edit {
                old: $pos..$poe,
                new: $pns..$pne,
            });
            assert_eq!(
                patch.edits(),
                &[$(Edit { old: $eos..$eoe, new: $ens..$ene }),*]
            );
        }
    };
}

#[test]
fn buffer_id_new_and_display() {
    let id = BufferId::new(42).unwrap();
    assert_eq!(id.to_string(), "42");
    assert_eq!(id.to_proto(), 42);
    assert_eq!(u64::from(id), 42);
    assert!(BufferId::new(0).is_err());
}

#[test]
fn buffer_id_next_returns_old() {
    let mut id = BufferId::new(5).unwrap();
    let old = id.next();
    assert_eq!(old.to_proto(), 5);
    assert_eq!(id.to_proto(), 6);
    let old = id.next();
    assert_eq!(old.to_proto(), 6);
    assert_eq!(id.to_proto(), 7);
}

#[test]
fn buffer_id_next_saturates() {
    let mut id = BufferId::new(u64::MAX).unwrap();
    let old = id.next();
    assert_eq!(old.to_proto(), u64::MAX);
    assert_eq!(id.to_proto(), u64::MAX);
}

#[test]
fn buffer_id_from_nonzero_and_ordering() {
    use std::num::NonZeroU64;
    let id = BufferId::from(NonZeroU64::new(9).unwrap());
    assert_eq!(id.to_proto(), 9);
    assert!(BufferId::new(1).unwrap() < BufferId::new(2).unwrap());
    assert_eq!(BufferId::new(3).unwrap(), BufferId::new(3).unwrap());
}

#[test]
fn edit_is_empty_cases() {
    let empty_insert = Edit {
        old: 2..2usize,
        new: 2..2usize,
    };
    assert!(empty_insert.is_empty());
    let insert = Edit {
        old: 2..2usize,
        new: 2..5usize,
    };
    assert!(!insert.is_empty());
    let delete = Edit {
        old: 2..4usize,
        new: 2..2usize,
    };
    assert!(!delete.is_empty());
    let replace = Edit {
        old: 1..3usize,
        new: 1..2usize,
    };
    assert!(!replace.is_empty());
}

#[test]
fn edit_lengths_and_flatten() {
    let edit = Edit {
        old: 2..5usize,
        new: 10..12usize,
    };
    assert_eq!(edit.old_len(), 3);
    assert_eq!(edit.new_len(), 2);
    let flat = Edit {
        old: (1usize, 10usize)..(4usize, 20usize),
        new: (2usize, 15usize)..(5usize, 25usize),
    };
    let (first, second) = flat.flatten();
    assert_eq!(
        first,
        Edit {
            old: 1..4,
            new: 2..5
        }
    );
    assert_eq!(
        second,
        Edit {
            old: 10..20,
            new: 15..25
        }
    );
}

indent_case!(indent_spaces, "   foo", tabs: 0, spaces: 3, blank: false);
indent_case!(indent_tabs, "\t\tbar", tabs: 2, spaces: 0, blank: false);
indent_case!(indent_mixed, " \t  \t x", tabs: 2, spaces: 4, blank: false);
indent_case!(indent_blank_spaces, "    ", tabs: 0, spaces: 4, blank: true);
indent_case!(indent_blank_tabs, "\t\t", tabs: 2, spaces: 0, blank: true);
indent_case!(indent_empty, "", tabs: 0, spaces: 0, blank: true);
indent_case!(indent_newline, "\n", tabs: 0, spaces: 0, blank: true);
indent_case!(indent_no_indent, "foo", tabs: 0, spaces: 0, blank: false);
indent_case!(indent_only_spaces_before_newline, "  \nnext", tabs: 0, spaces: 2, blank: true);

#[test]
fn line_indent_constructors_and_len() {
    let spaces = LineIndent::spaces(4);
    assert_eq!(spaces.tabs, 0);
    assert_eq!(spaces.spaces, 4);
    assert!(spaces.is_line_blank());
    assert!(!spaces.is_line_empty());
    assert_eq!(spaces.raw_len(), 4);
    assert_eq!(spaces.len(4), 4);
    let tabs = LineIndent::tabs(2);
    assert_eq!(tabs.tabs, 2);
    assert_eq!(tabs.spaces, 0);
    assert!(tabs.is_line_blank());
    assert_eq!(tabs.raw_len(), 2);
    assert_eq!(tabs.len(8), 16);
    assert_eq!(tabs.len(2), 4);
    let empty = LineIndent {
        tabs: 0,
        spaces: 0,
        line_blank: true,
    };
    assert!(empty.is_line_empty());
    assert!(empty.is_line_blank());
    assert_eq!(empty.raw_len(), 0);
}

#[test]
fn line_indent_from_chunks_matches_from_str() {
    let rope = Rope::from("  \tfoo\n\tbar");
    let mut chunks = rope.chunks();
    let first = LineIndent::from_chunks(&mut chunks);
    assert_eq!(first, LineIndent::from("  \tfoo"));
    assert!(chunks.next_line());
    let second = LineIndent::from_chunks(&mut chunks);
    assert_eq!(second, LineIndent::from("\tbar"));
}

line_ending_detect_case!(detect_unix_simple, "a\nb", LineEnding::Unix);
line_ending_detect_case!(detect_unix_leading_newline, "\nabc", LineEnding::Unix);
line_ending_detect_case!(detect_windows_simple, "a\r\nb", LineEnding::Windows);
line_ending_detect_case!(
    detect_windows_leading_newline,
    "\r\nabc",
    LineEnding::Windows
);
line_ending_detect_case!(detect_mixed_uses_first, "a\r\nb\nc", LineEnding::Windows);
line_ending_detect_case!(detect_mixed_unix_first, "a\nb\r\nc", LineEnding::Unix);
line_ending_detect_case!(detect_lone_cr_newline, "a\rb\nc", LineEnding::Unix);
line_ending_detect_case!(detect_cr_only_no_lf, "a\rb", LineEnding::default());
line_ending_detect_case!(detect_no_newlines, "abcdef", LineEnding::default());

#[test]
fn line_ending_properties() {
    assert_eq!(LineEnding::Unix.as_str(), "\n");
    assert_eq!(LineEnding::Windows.as_str(), "\r\n");
    assert_eq!(LineEnding::Unix.label(), "LF");
    assert_eq!(LineEnding::Windows.label(), "CRLF");
    assert_ne!(LineEnding::Unix, LineEnding::Windows);
    let default = LineEnding::default();
    if cfg!(unix) {
        assert_eq!(default, LineEnding::Unix);
    } else {
        assert_eq!(default, LineEnding::Windows);
    }
}

#[test]
fn line_ending_normalize_variants() {
    let mut text = String::from("a\r\nb\rc\nd");
    LineEnding::normalize(&mut text);
    assert_eq!(text, "a\nb\nc\nd");
    let mut plain = String::from("a\nb");
    LineEnding::normalize(&mut plain);
    assert_eq!(plain, "a\nb");
    let arc: Arc<str> = Arc::from("x\r\ny\rz");
    let normalized = LineEnding::normalize_arc(arc);
    assert_eq!(&*normalized, "x\ny\nz");
    let borrowed = Cow::Borrowed("no changes");
    assert_eq!(
        LineEnding::normalize_cow(borrowed),
        Cow::Borrowed("no changes")
    );
    let owned = LineEnding::normalize_cow(Cow::Owned(String::from("m\r\nn")));
    assert_eq!(owned.as_ref(), "m\nn");
}

#[test]
fn line_ending_apply_cases() {
    assert_eq!(LineEnding::Windows.apply(String::from("a\nb")), "a\r\nb");
    assert_eq!(LineEnding::Unix.apply(String::from("a\r\nb")), "a\nb");
    assert_eq!(LineEnding::Unix.apply(String::from("a\nb")), "a\nb");
    assert_eq!(LineEnding::Windows.apply(String::from("a\r\nb")), "a\r\nb");
}

#[test]
fn line_ending_detection_after_a_long_first_line() {
    let mut text = "a".repeat(100_000);
    assert_eq!(LineEnding::detect(&text), LineEnding::default());
    text.push_str("\r\n");
    assert_eq!(LineEnding::detect(&text), LineEnding::Windows);
}

#[test]
fn buffer_initial_metadata() {
    let buffer = Buffer::new(ReplicaId::new(3), bid(), "hello");
    assert_eq!(buffer.replica_id(), ReplicaId::new(3));
    assert_eq!(buffer.remote_id(), bid());
    assert_eq!(buffer.text(), "hello");
    assert_eq!(buffer.len(), 5);
    assert!(!buffer.is_empty());
    assert_eq!(buffer.base_text().to_string(), "hello");
    assert_eq!(buffer.row_count(), 1);
    assert_eq!(buffer.max_point(), Point::new(0, 5));
}

#[test]
fn buffer_empty_metadata() {
    let buffer = make_buffer("");
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.row_count(), 1);
    assert_eq!(buffer.max_point(), Point::zero());
    assert_eq!(buffer.snapshot().text_summary(), TextSummary::default());
    assert!(buffer.chars().collect::<String>().is_empty());
}

#[test]
fn buffer_normalizes_line_endings_on_new() {
    let buffer = make_buffer("one\r\ntwo\rthree\nfour");
    assert_eq!(buffer.text(), "one\ntwo\nthree\nfour");
    assert_eq!(buffer.line_ending(), LineEnding::Windows);
    assert_eq!(
        buffer.text_with_line_endings(),
        "one\r\ntwo\r\nthree\r\nfour"
    );
}

#[test]
fn buffer_set_line_ending_changes_render() {
    let mut buffer = make_buffer("a\nb\nc");
    assert_eq!(buffer.text_with_line_endings(), "a\nb\nc");
    buffer.set_line_ending(LineEnding::Windows);
    assert_eq!(buffer.line_ending(), LineEnding::Windows);
    assert_eq!(buffer.text_with_line_endings(), "a\r\nb\r\nc");
    buffer.set_line_ending(LineEnding::Unix);
    assert_eq!(buffer.text_with_line_endings(), "a\nb\nc");
}

#[test]
fn buffer_branch_metadata_and_text() {
    let buffer = make_buffer("hello\nworld");
    let branch = buffer.branch();
    assert_eq!(branch.text(), buffer.text());
    assert_eq!(branch.remote_id(), buffer.remote_id());
    assert_eq!(branch.replica_id(), ReplicaId::LOCAL_BRANCH);
    assert_eq!(
        branch.base_text().to_string(),
        buffer.base_text().to_string()
    );
}

edit_case!(edit_insert_start, initial: "abc", range: 0..0, text: "X", expected: "Xabc");
edit_case!(edit_insert_middle, initial: "abc", range: 1..1, text: "X", expected: "aXbc");
edit_case!(edit_insert_end, initial: "abc", range: 3..3, text: "X", expected: "abcX");
edit_case!(edit_delete_start, initial: "abcdef", range: 0..2, text: "", expected: "cdef");
edit_case!(edit_delete_middle, initial: "abcdef", range: 2..4, text: "", expected: "abef");
edit_case!(edit_delete_end, initial: "abcdef", range: 4..6, text: "", expected: "abcd");
edit_case!(edit_delete_all, initial: "abcdef", range: 0..6, text: "", expected: "");
edit_case!(edit_replace_single, initial: "abcdef", range: 1..2, text: "X", expected: "aXcdef");
edit_case!(edit_replace_range_longer, initial: "abcdef", range: 1..3, text: "XYZ", expected: "aXYZdef");
edit_case!(edit_replace_range_shorter, initial: "abcdef", range: 1..5, text: "X", expected: "aXf");
edit_case!(edit_insert_newline, initial: "abc", range: 1..1, text: "\n", expected: "a\nbc");
edit_case!(edit_replace_with_newline, initial: "abcdef", range: 2..4, text: "\n\n", expected: "ab\n\nef");
edit_case!(edit_unicode_replace, initial: "aéb", range: 1..3, text: "e", expected: "aeb");
edit_case!(edit_emoji_replace, initial: "a😀b", range: 1..5, text: "🦀", expected: "a🦀b");
edit_case!(edit_insert_unicode, initial: "abc", range: 2..2, text: "é", expected: "abéc");
edit_case!(edit_normalizes_crlf, initial: "abc", range: 1..1, text: "x\r\ny", expected: "ax\nybc");

#[test]
fn buffer_multiple_edits_sequential() {
    let mut buffer = make_buffer("abcdef");
    buffer.edit([(1..2, "12")]);
    assert_eq!(buffer.text(), "a12cdef");
    buffer.edit([(5..6, "34")]);
    assert_eq!(buffer.text(), "a12cd34f");
    buffer.edit([(0..2, "")]);
    assert_eq!(buffer.text(), "2cd34f");
    assert_eq!(buffer.len(), 6);
}

#[test]
fn buffer_simultaneous_edits_apply_in_reverse_order() {
    let mut buffer = make_buffer("abcdef");
    buffer.edit([(1..2, "X"), (4..5, "Y")]);
    assert_eq!(buffer.text(), "aXcdYf");
}

#[test]
fn buffer_operation_metadata() {
    let mut buffer = make_buffer("abc");
    let op = buffer.edit([(3..3, "d")]);
    assert!(op.is_edit());
    assert!(op.as_edit().is_some());
    assert_eq!(op.timestamp().replica_id, ReplicaId::LOCAL);
    let edit = op.as_edit().unwrap();
    assert_eq!(edit.new_text.len(), 1);
    assert_eq!(&*edit.new_text[0], "d");
    assert_eq!(edit.ranges.len(), 1);
}

#[test]
fn buffer_undo_and_redo_single_edit() {
    let mut buffer = make_buffer("abc");
    let first = buffer.edit([(3..3, "def")]);
    assert_eq!(buffer.text(), "abcdef");
    let (_, undone) = buffer.undo().unwrap();
    assert!(undone.as_edit().is_none());
    assert_eq!(buffer.text(), "abc");
    assert!(buffer.undo().is_none());
    let (_, redone) = buffer.redo().unwrap();
    assert!(redone.as_edit().is_none());
    assert_eq!(buffer.text(), "abcdef");
    assert!(buffer.redo().is_none());
    assert!(first.is_edit());
}

#[test]
fn buffer_undo_multiple_edits() {
    let mut buffer = make_buffer("abc");
    buffer.edit([(3..3, "d")]);
    buffer.edit([(4..4, "e")]);
    buffer.edit([(0..0, "X")]);
    assert_eq!(buffer.text(), "Xabcde");
    buffer.undo();
    assert_eq!(buffer.text(), "abcde");
    buffer.undo();
    assert_eq!(buffer.text(), "abcd");
    buffer.undo();
    assert_eq!(buffer.text(), "abc");
    buffer.redo();
    assert_eq!(buffer.text(), "abcd");
    buffer.redo();
    assert_eq!(buffer.text(), "abcde");
}

#[test]
fn buffer_edit_clears_redo_stack() {
    let mut buffer = make_buffer("abc");
    buffer.edit([(3..3, "d")]);
    buffer.undo();
    assert_eq!(buffer.text(), "abc");
    buffer.edit([(0..0, "X")]);
    assert_eq!(buffer.text(), "Xabc");
    assert!(buffer.redo().is_none());
}

#[test]
fn buffer_transaction_grouping() {
    let now = Instant::now();
    let mut buffer = make_buffer("123456");
    buffer.set_group_interval(Duration::from_millis(300));
    buffer.start_transaction_at(now);
    buffer.edit([(1..2, "a")]);
    buffer.end_transaction_at(now).unwrap();
    buffer.start_transaction_at(now + Duration::from_millis(100));
    buffer.edit([(2..3, "b")]);
    buffer
        .end_transaction_at(now + Duration::from_millis(100))
        .unwrap();
    assert_eq!(buffer.text(), "1ab456");
    buffer.undo();
    assert_eq!(buffer.text(), "123456");
}

#[test]
fn buffer_empty_transaction_returns_none() {
    let now = Instant::now();
    let mut buffer = make_buffer("abc");
    assert!(buffer.start_transaction_at(now).is_some());
    assert!(buffer.end_transaction_at(now).is_none());
    assert!(buffer.peek_undo_stack().is_none());
}

#[test]
fn buffer_peek_stacks_and_transaction_api() {
    let mut buffer = make_buffer("abc");
    assert!(buffer.peek_undo_stack().is_none());
    assert!(buffer.peek_redo_stack().is_none());
    buffer.edit([(0..0, "X")]);
    assert!(buffer.peek_undo_stack().is_some());
    buffer.undo();
    assert!(buffer.peek_undo_stack().is_none());
    assert!(buffer.peek_redo_stack().is_some());
    buffer.redo();
    assert!(buffer.peek_undo_stack().is_some());
    assert!(buffer.peek_redo_stack().is_none());
}

#[test]
fn buffer_base_text_unchanged_by_edits() {
    let mut buffer = make_buffer("base");
    buffer.edit([(0..4, "changed")]);
    assert_eq!(buffer.text(), "changed");
    assert_eq!(buffer.base_text().to_string(), "base");
}

#[test]
fn buffer_deleted_text_tracks_deletions() {
    let mut buffer = make_buffer("abcdef");
    assert_eq!(buffer.deleted_text(), "");
    buffer.edit([(2..4, "")]);
    assert_eq!(buffer.text(), "abef");
    assert_eq!(buffer.deleted_text(), "cd");
    buffer.edit([(0..1, "")]);
    assert_eq!(buffer.text(), "bef");
    assert_eq!(buffer.deleted_text(), "acd");
}

#[test]
fn buffer_apply_remote_operation() {
    let mut first = Buffer::new(ReplicaId::new(1), bid(), "abcdef");
    let mut second = Buffer::new(ReplicaId::new(2), bid(), "abcdef");
    let op = first.edit([(1..2, "X")]);
    assert_eq!(first.text(), "aXcdef");
    second.apply_ops([op.clone()]);
    assert_eq!(second.text(), "aXcdef");
    second.apply_ops([op]);
    assert_eq!(second.text(), "aXcdef");
}

#[test]
fn buffer_apply_remote_edits_converge() {
    let mut first = Buffer::new(ReplicaId::new(1), bid(), "abcdef");
    let mut second = Buffer::new(ReplicaId::new(2), bid(), "abcdef");
    let op1 = first.edit([(1..2, "12")]);
    let op2 = second.edit([(4..5, "45")]);
    first.apply_ops([op2]);
    second.apply_ops([op1]);
    assert_eq!(first.text(), "a12cd45f");
    assert_eq!(second.text(), "a12cd45f");
}

#[test]
fn buffer_snapshot_versions_and_edits_since() {
    let mut buffer = make_buffer("abcdef");
    let before = buffer.version();
    let old_snapshot_version = before;
    let op = buffer.edit([(2..2, "XYZ")]);
    assert_eq!(buffer.text(), "abXYZcdef");
    assert!(buffer.has_edits_since(&old_snapshot_version));
    assert!(!buffer.has_edits_since(&buffer.version()));
    let edits: Vec<Edit<usize>> = buffer.edits_since::<usize>(&old_snapshot_version).collect();
    assert_eq!(
        edits,
        vec![Edit {
            old: 2..2,
            new: 2..5
        }]
    );
    assert!(op.timestamp().value >= 1);
    assert!(buffer.version().observed(op.timestamp()));
}

#[test]
fn buffer_range_to_version_collapses_insertions() {
    let mut buffer = make_buffer("abcdef");
    let old_version = buffer.version();
    buffer.edit([(2..2, "XYZ")]);
    assert_eq!(buffer.text(), "abXYZcdef");
    assert_eq!(buffer.range_to_version(2..5, &old_version), 2..2);
    assert_eq!(buffer.range_to_version(6..8, &old_version), 3..5);
    assert_eq!(buffer.range_to_version(0..2, &old_version), 0..2);
}

#[test]
fn buffer_undo_redo_operations() {
    let mut buffer = make_buffer("abcdef");
    buffer.edit([(1..3, "XY")]);
    assert_eq!(buffer.text(), "aXYdef");
    let transaction_id = buffer.peek_undo_stack().unwrap().transaction_id();
    let op = buffer.undo_transaction(transaction_id);
    assert!(op.is_some());
    assert_eq!(buffer.text(), "abcdef");
}

#[test]
fn buffer_line_len_cases() {
    let buffer = make_buffer("abc\ndefgh\n\nx");
    assert_eq!(buffer.line_len(0), 3);
    assert_eq!(buffer.line_len(1), 5);
    assert_eq!(buffer.line_len(2), 0);
    assert_eq!(buffer.line_len(3), 1);
    let buffer = make_buffer("");
    assert_eq!(buffer.line_len(0), 0);
}

#[test]
fn buffer_line_indents_and_blanks() {
    let buffer = make_buffer("  foo\n\tbar\n   \n\nbaz");
    assert_eq!(
        buffer.line_indent_for_row(0),
        LineIndent {
            tabs: 0,
            spaces: 2,
            line_blank: false
        }
    );
    assert_eq!(
        buffer.line_indent_for_row(1),
        LineIndent {
            tabs: 1,
            spaces: 0,
            line_blank: false
        }
    );
    assert_eq!(
        buffer.line_indent_for_row(2),
        LineIndent {
            tabs: 0,
            spaces: 3,
            line_blank: true
        }
    );
    assert_eq!(
        buffer.line_indent_for_row(3),
        LineIndent {
            tabs: 0,
            spaces: 0,
            line_blank: true
        }
    );
    assert_eq!(
        buffer.line_indent_for_row(4),
        LineIndent {
            tabs: 0,
            spaces: 0,
            line_blank: false
        }
    );
    assert!(!buffer.is_line_blank(0));
    assert!(!buffer.is_line_blank(1));
    assert!(buffer.is_line_blank(2));
    assert!(buffer.is_line_blank(3));
    assert!(!buffer.is_line_blank(4));
}

#[test]
fn buffer_line_indents_in_row_range() {
    let buffer = make_buffer("  a\n\tb\n    c\nd");
    let indents: Vec<_> = buffer.line_indents_in_row_range(1..4).collect();
    assert_eq!(indents.len(), 3);
    assert_eq!(indents[0].0, 1);
    assert_eq!(indents[0].1, LineIndent::from("\tb"));
    assert_eq!(indents[1].0, 2);
    assert_eq!(indents[1].1, LineIndent::from("    c"));
    assert_eq!(indents[2].0, 3);
    assert_eq!(indents[2].1, LineIndent::from("d"));
}

#[test]
fn buffer_point_from_external_input_cases() {
    let buffer = make_buffer("aéøbcdef\nsecond");
    assert_eq!(buffer.point_from_external_input(0, 0), Point::new(0, 0));
    assert_eq!(buffer.point_from_external_input(0, 2), Point::new(0, 3));
    assert_eq!(buffer.point_from_external_input(0, 4), Point::new(0, 6));
    assert_eq!(buffer.point_from_external_input(0, 100), Point::new(0, 10));
    assert_eq!(buffer.point_from_external_input(1, 3), Point::new(1, 3));
    assert_eq!(buffer.point_from_external_input(5, 3), Point::new(1, 3));
}

#[test]
fn buffer_chars_at_and_ranges() {
    let buffer = make_buffer("abc\ndefé\nghi");
    assert_eq!(buffer.chars_at(0).collect::<String>(), "abc\ndefé\nghi");
    assert_eq!(
        buffer.chars_at(Point::new(1, 0)).collect::<String>(),
        "defé\nghi"
    );
    assert_eq!(buffer.chars_for_range(0..3).collect::<String>(), "abc");
    assert_eq!(buffer.chars_for_range(4..9).collect::<String>(), "defé");
    assert_eq!(
        buffer.reversed_chars_for_range(0..9).collect::<String>(),
        "éfed\ncba"
    );
    assert_eq!(buffer.text_for_range(4..7).collect::<String>(), "def");
    let bytes: Vec<u8> = buffer
        .bytes_in_range(0..3)
        .flat_map(|chunk| chunk.iter().copied())
        .collect();
    assert_eq!(bytes, b"abc");
}

#[test]
fn buffer_contains_str_at_cases() {
    let buffer = make_buffer("hello world");
    assert!(buffer.contains_str_at(0, "hello"));
    assert!(buffer.contains_str_at(6, "world"));
    assert!(buffer.contains_str_at(4, "o world"));
    assert!(!buffer.contains_str_at(0, "world"));
    assert!(!buffer.contains_str_at(6, "hello"));
    assert!(!buffer.contains_str_at(0, "hello world!"));
    assert!(buffer.contains_str_at(11, ""));
}

#[test]
fn buffer_common_prefix_at_unicode() {
    let buffer = make_buffer("a = str; b = δα");
    let str_offset = buffer.text().find("str").unwrap() + 3;
    let delta_offset = buffer.text().find("δα").unwrap() + "δα".len();
    assert_eq!(
        buffer.common_prefix_at(str_offset, "string"),
        str_offset - 3..str_offset
    );
    assert_eq!(
        buffer.common_prefix_at(str_offset, "tree"),
        str_offset - 2..str_offset
    );
    assert_eq!(
        buffer.common_prefix_at(str_offset, "Strαngε"),
        str_offset - 3..str_offset
    );
    assert_eq!(
        buffer.common_prefix_at(delta_offset, "ΔΑΜΝ"),
        delta_offset - "δα".len()..delta_offset
    );
    assert_eq!(
        buffer.common_prefix_at(str_offset, "other"),
        str_offset..str_offset
    );
}

buffer_offset_point_case!(buf_point_start, text: "abc\ndefgh\nx", offset: 0, row: 0, col: 0);
buffer_offset_point_case!(buf_point_line0, text: "abc\ndefgh\nx", offset: 3, row: 0, col: 3);
buffer_offset_point_case!(buf_point_line1, text: "abc\ndefgh\nx", offset: 4, row: 1, col: 0);
buffer_offset_point_case!(buf_point_line1_mid, text: "abc\ndefgh\nx", offset: 9, row: 1, col: 5);
buffer_offset_point_case!(buf_point_line2, text: "abc\ndefgh\nx", offset: 10, row: 2, col: 0);
buffer_offset_point_case!(buf_point_end, text: "abc\ndefgh\nx", offset: 11, row: 2, col: 1);

#[test]
fn buffer_utf16_conversions() {
    let buffer = make_buffer("a😀b\nc");
    assert_eq!(buffer.len(), 8);
    assert_eq!(buffer.max_point(), Point::new(1, 1));
    assert_eq!(buffer.max_point_utf16(), PointUtf16::new(1, 1));
    assert_eq!(buffer.offset_to_offset_utf16(1), OffsetUtf16(1));
    assert_eq!(buffer.offset_to_offset_utf16(5), OffsetUtf16(3));
    assert_eq!(buffer.offset_utf16_to_offset(OffsetUtf16(3)), 5);
    assert_eq!(
        buffer.point_to_offset_utf16(Point::new(0, 5)),
        OffsetUtf16(3)
    );
    assert_eq!(buffer.point_utf16_to_offset(PointUtf16::new(0, 3)), 5);
    assert_eq!(
        buffer.point_to_point_utf16(Point::new(0, 5)),
        PointUtf16::new(0, 3)
    );
    assert_eq!(
        buffer.point_utf16_to_point(PointUtf16::new(0, 3)),
        Point::new(0, 5)
    );
}

#[test]
fn buffer_text_summary_for_range() {
    let buffer = make_buffer("ab\nefg\nhklm");
    let summary = buffer.text_summary_for_range::<TextSummary, _>(3..6);
    assert_eq!(summary.len, 3);
    assert_eq!(summary.chars, 3);
    assert_eq!(summary.lines, Point::new(0, 3));
    assert_eq!(summary.first_line_chars, 3);
    assert_eq!(summary.longest_row_chars, 3);
}

#[test]
fn buffer_anchors_and_resolution() {
    let mut buffer = make_buffer("abcdef");
    let before = buffer.anchor_before(3);
    let after = buffer.anchor_after(3);
    assert_eq!(buffer.offset_for_anchor(&before), 3);
    assert_eq!(buffer.offset_for_anchor(&after), 3);
    buffer.edit([(3..3, "XYZ")]);
    assert_eq!(buffer.text(), "abcXYZdef");
    assert_eq!(buffer.offset_for_anchor(&before), 3);
    assert_eq!(buffer.offset_for_anchor(&after), 6);
    assert_eq!(buffer.anchor_before(0), Anchor::min_for_buffer(bid()));
    assert_eq!(
        buffer.anchor_after(buffer.len()),
        Anchor::max_for_buffer(bid())
    );
    assert!(buffer.anchor_before(0).is_min());
    assert!(buffer.anchor_after(buffer.len()).is_max());
}

#[test]
fn buffer_anchor_bias_and_validity() {
    let buffer = make_buffer("abcdef");
    let left = buffer.anchor_before(2);
    let right = buffer.anchor_after(2);
    assert_eq!(left.bias, Bias::Left);
    assert_eq!(right.bias, Bias::Right);
    assert_eq!(left.bias_right(&buffer), buffer.anchor_after(2));
    assert_eq!(right.bias_left(&buffer), buffer.anchor_before(2));
    assert_eq!(left.bias_left(&buffer), left);
    assert_eq!(right.bias_right(&buffer), right);
    assert!(left.is_valid(&buffer));
    assert!(right.is_valid(&buffer));
    let other_buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(2).unwrap(), "abcdef");
    assert!(!left.is_valid(&other_buffer));
    assert!(!buffer.can_resolve(&left_with_buffer(left, other_buffer.remote_id())));
}

fn left_with_buffer(anchor: Anchor, buffer_id: BufferId) -> Anchor {
    let mut result = anchor;
    result.buffer_id = buffer_id;
    result
}

#[test]
fn buffer_anchor_cmp_and_ranges() {
    let buffer = make_buffer("abcdef");
    let a0 = buffer.anchor_before(0);
    let a2 = buffer.anchor_before(2);
    let a4 = buffer.anchor_before(4);
    assert_eq!(a0.cmp(&a2, &buffer), Ordering::Less);
    assert_eq!(a2.cmp(&a0, &buffer), Ordering::Greater);
    assert_eq!(a2.cmp(&a2, &buffer), Ordering::Equal);
    assert_eq!(a2.min(&a4, &buffer), &a2);
    assert_eq!(a2.max(&a4, &buffer), &a4);
    let range = a2..a4;
    let overlap = buffer.anchor_before(3)..buffer.anchor_before(5);
    let disjoint = buffer.anchor_before(4)..buffer.anchor_before(6);
    assert!(range.overlaps(&overlap, &buffer));
    assert!(!range.overlaps(&disjoint, &buffer));
    assert!(range.contains_anchor(buffer.anchor_before(3), &buffer));
    assert!(!range.contains_anchor(buffer.anchor_before(5), &buffer));
}

#[test]
fn buffer_anchor_summary_and_opaque_id() {
    let buffer = make_buffer("a\nbcdef");
    let anchor = buffer.anchor_before(4);
    assert_eq!(anchor.summary::<Point>(&buffer), Point::new(1, 2));
    assert_eq!(anchor.summary::<usize>(&buffer), 4);
    let id = anchor.opaque_id();
    assert_eq!(id.len(), 20);
    assert_eq!(id, anchor.opaque_id());
    assert_ne!(id, buffer.anchor_before(5).opaque_id());
    assert_eq!(
        buffer.summary_for_anchor::<Point>(&anchor),
        Point::new(1, 2)
    );
}

#[test]
fn buffer_anchor_offset_range_ext() {
    let buffer = make_buffer("abc\ndef");
    assert_eq!((0usize..4usize).to_offset(&buffer), 0..4);
    assert_eq!(
        (0usize..4usize).to_point(&buffer),
        Point::new(0, 0)..Point::new(1, 0)
    );
    assert_eq!(
        (Point::new(1, 0)..Point::new(1, 3)).to_offset(&buffer),
        4..7
    );
    assert_eq!(
        (0usize..7usize).to_point_utf16(&buffer),
        PointUtf16::new(0, 0)..PointUtf16::new(1, 3)
    );
}

#[test]
fn buffer_anchor_range_inside_outside() {
    let buffer = make_buffer("abcdef");
    let inside = buffer.anchor_range_inside(2..4);
    assert_eq!(inside.start, buffer.anchor_after(2));
    assert_eq!(inside.end, buffer.anchor_before(4));
    let outside = buffer.anchor_range_outside(2..4);
    assert_eq!(outside.start, buffer.anchor_before(2));
    assert_eq!(outside.end, buffer.anchor_after(4));
}

selection_head_tail_case!(sel_forward, start: 2, end: 5, reversed: false, head: 5, tail: 2);
selection_head_tail_case!(sel_reversed, start: 2, end: 5, reversed: true, head: 2, tail: 5);
selection_head_tail_case!(sel_empty, start: 3, end: 3, reversed: false, head: 3, tail: 3);
selection_head_tail_case!(sel_empty_reversed, start: 3, end: 3, reversed: true, head: 3, tail: 3);

#[test]
fn selection_set_head_cases() {
    let mut selection = Selection {
        id: 0,
        start: 2usize,
        end: 5,
        reversed: false,
        goal: SelectionGoal::None,
    };
    selection.set_head(7, SelectionGoal::HorizontalPosition(1.0));
    assert_eq!(selection.start, 2);
    assert_eq!(selection.end, 7);
    assert!(!selection.reversed);
    assert_eq!(selection.goal, SelectionGoal::HorizontalPosition(1.0));
    selection.set_head(1, SelectionGoal::None);
    assert_eq!(selection.start, 1);
    assert_eq!(selection.end, 2);
    assert!(selection.reversed);
    assert_eq!(selection.head(), 1);
    assert_eq!(selection.tail(), 2);
}

#[test]
fn selection_set_tail_cases() {
    let mut selection = Selection {
        id: 0,
        start: 2usize,
        end: 5,
        reversed: false,
        goal: SelectionGoal::None,
    };
    selection.set_tail(1, SelectionGoal::None);
    assert_eq!(selection.start, 1);
    assert_eq!(selection.end, 5);
    assert!(!selection.reversed);
    selection.set_tail(8, SelectionGoal::None);
    assert_eq!(selection.start, 5);
    assert_eq!(selection.end, 8);
    assert!(selection.reversed);
    assert_eq!(selection.head(), 5);
    assert_eq!(selection.tail(), 8);
}

#[test]
fn selection_set_head_tail_cases() {
    let mut selection = Selection {
        id: 0,
        start: 0usize,
        end: 0,
        reversed: false,
        goal: SelectionGoal::None,
    };
    selection.set_head_tail(2, 6, SelectionGoal::None);
    assert_eq!(selection.start, 2);
    assert_eq!(selection.end, 6);
    assert!(selection.reversed);
    assert_eq!(selection.head(), 2);
    assert_eq!(selection.tail(), 6);
    selection.set_head_tail(7, 3, SelectionGoal::None);
    assert_eq!(selection.start, 3);
    assert_eq!(selection.end, 7);
    assert!(!selection.reversed);
    assert_eq!(selection.head(), 7);
    assert_eq!(selection.tail(), 3);
}

#[test]
fn selection_swap_and_collapse() {
    let mut selection = Selection {
        id: 0,
        start: 2usize,
        end: 5,
        reversed: false,
        goal: SelectionGoal::None,
    };
    selection.swap_head_tail();
    assert_eq!(selection.start, 5);
    assert_eq!(selection.end, 2);
    assert!(!selection.reversed);
    selection.reversed = true;
    selection.swap_head_tail();
    assert!(!selection.reversed);
    assert_eq!(selection.start, 5);
    assert_eq!(selection.end, 2);
    selection.collapse_to(
        4,
        SelectionGoal::HorizontalRange {
            start: 1.0,
            end: 2.0,
        },
    );
    assert_eq!(selection.start, 4);
    assert_eq!(selection.end, 4);
    assert!(!selection.reversed);
    assert_eq!(selection.len(), 0);
    assert!(selection.is_empty());
    assert_eq!(
        selection.goal,
        SelectionGoal::HorizontalRange {
            start: 1.0,
            end: 2.0
        }
    );
}

#[test]
fn selection_map_preserves_fields() {
    let selection = Selection {
        id: 7,
        start: 1usize,
        end: 4,
        reversed: true,
        goal: SelectionGoal::HorizontalPosition(3.5),
    };
    let mapped = selection.map(|value| value * 10);
    assert_eq!(mapped.id, 7);
    assert_eq!(mapped.start, 10);
    assert_eq!(mapped.end, 40);
    assert!(mapped.reversed);
    assert_eq!(mapped.goal, selection.goal);
    assert_eq!(selection.len(), 3);
    assert_eq!(selection.range(), 1..4);
    assert!(selection.equals(&(1..4)));
    assert!(!selection.equals(&(1..5)));
}

#[test]
fn selection_resolve_anchors() {
    let buffer = make_buffer("abc\ndef");
    let start = buffer.anchor_before(2);
    let end = buffer.anchor_before(5);
    let selection = Selection {
        id: 3,
        start,
        end,
        reversed: false,
        goal: SelectionGoal::None,
    };
    let resolved = selection.resolve::<Point>(&buffer);
    assert_eq!(resolved.id, 3);
    assert_eq!(resolved.start, Point::new(0, 2));
    assert_eq!(resolved.end, Point::new(1, 1));
    assert!(!resolved.reversed);
    let resolved_offsets = selection.resolve::<usize>(&buffer);
    assert_eq!(resolved_offsets.start, 2);
    assert_eq!(resolved_offsets.end, 5);
}

#[test]
fn patch_empty_and_basic() {
    let empty: Patch<usize> = Patch::empty();
    assert!(empty.is_empty());
    assert!(empty.edits().is_empty());
    assert_eq!(empty.into_inner(), Vec::new());
    let edit = Edit {
        old: 1..3usize,
        new: 1..2usize,
    };
    let patch = Patch::new(vec![edit.clone()]);
    assert!(!patch.is_empty());
    assert_eq!(patch.edits(), std::slice::from_ref(&edit));
    assert_eq!(patch.into_inner(), vec![edit]);
}

#[test]
fn patch_invert_and_clear() {
    let mut patch = Patch::new(vec![Edit {
        old: 1..3usize,
        new: 1..5usize,
    }]);
    patch.invert();
    assert_eq!(
        patch.edits(),
        &[Edit {
            old: 1..5,
            new: 1..3
        }]
    );
    patch.clear();
    assert!(patch.is_empty());
}

#[test]
fn patch_push_ignores_empty_edits() {
    let mut patch = Patch::new(vec![Edit {
        old: 1..2usize,
        new: 1..2usize,
    }]);
    patch.push(Edit {
        old: 4..4,
        new: 4..4,
    });
    assert_eq!(patch.edits().len(), 1);
}

patch_push_case!(patch_push_disjoint, initial: [(1, 2, 1, 2)], push: (4, 5, 4, 5), expected: [(1, 2, 1, 2), (4, 5, 4, 5)]);
patch_push_case!(patch_push_adjacent, initial: [(1, 2, 1, 2)], push: (2, 3, 2, 3), expected: [(1, 3, 1, 3)]);
patch_push_case!(patch_push_overlapping, initial: [(1, 3, 1, 2)], push: (2, 5, 2, 4), expected: [(1, 5, 1, 4)]);
patch_push_case!(patch_push_first, initial: [], push: (2, 4, 2, 3), expected: [(2, 4, 2, 3)]);

#[test]
fn patch_old_to_new_cases() {
    let patch = Patch::new(vec![Edit {
        old: 1..3usize,
        new: 1..4usize,
    }]);
    assert_eq!(patch.old_to_new(0), 0);
    assert_eq!(patch.old_to_new(1), 1);
    assert_eq!(patch.old_to_new(2), 1);
    assert_eq!(patch.old_to_new(3), 4);
    assert_eq!(patch.old_to_new(4), 5);
    assert_eq!(patch.old_to_new(10), 11);
}

#[test]
fn patch_edit_for_old_position_cases() {
    let patch = Patch::new(vec![Edit {
        old: 1..3usize,
        new: 1..4usize,
    }]);
    assert_eq!(
        patch.edit_for_old_position(0),
        Edit {
            old: 0..0,
            new: 0..0
        }
    );
    assert_eq!(
        patch.edit_for_old_position(1),
        Edit {
            old: 1..3,
            new: 1..4
        }
    );
    assert_eq!(
        patch.edit_for_old_position(3),
        Edit {
            old: 1..3,
            new: 1..4
        }
    );
    assert_eq!(
        patch.edit_for_old_position(5),
        Edit {
            old: 5..5,
            new: 6..6
        }
    );
}

#[test]
fn patch_compose_identity_and_empty() {
    let empty: Patch<usize> = Patch::empty();
    assert!(empty.compose(Vec::<Edit<usize>>::new()).is_empty());
    let patch = Patch::new(vec![Edit {
        old: 1..2usize,
        new: 1..2usize,
    }]);
    assert_eq!(patch.compose(Vec::<Edit<usize>>::new()), patch);
    let insertion = Edit {
        old: 2..2usize,
        new: 2..4usize,
    };
    assert_eq!(
        empty.compose(vec![insertion.clone()]),
        Patch::new(vec![insertion])
    );
}

#[test]
fn patch_retain_mut_filters_edits() {
    let mut patch = Patch::new(vec![
        Edit {
            old: 1..2usize,
            new: 1..5usize,
        },
        Edit {
            old: 5..6usize,
            new: 6..7usize,
        },
    ]);
    patch.retain_mut(|edit| edit.old.start == 1);
    assert_eq!(
        patch.edits(),
        &[Edit {
            old: 1..2,
            new: 1..5
        }]
    );
}

#[test]
fn buffer_id_equality_hash() {
    use collections::HashSet;
    let mut set = HashSet::default();
    assert!(set.insert(BufferId::new(1).unwrap()));
    assert!(!set.insert(BufferId::new(1).unwrap()));
    assert!(set.insert(BufferId::new(2).unwrap()));
    assert_eq!(set.len(), 2);
}

#[test]
fn buffer_snapshot_remote_replica_accessors() {
    let buffer = Buffer::new(ReplicaId::new(5), BufferId::new(9).unwrap(), "abc");
    let snapshot = buffer.snapshot();
    assert_eq!(snapshot.remote_id(), BufferId::new(9).unwrap());
    assert_eq!(snapshot.replica_id(), ReplicaId::new(5));
    assert_eq!(snapshot.version(), &buffer.version());
    assert_eq!(snapshot.line_ending(), LineEnding::default());
}

#[test]
fn buffer_into_snapshot_keeps_text() {
    let mut buffer = make_buffer("abc");
    buffer.edit([(1..2, "X")]);
    let snapshot = buffer.into_snapshot();
    assert_eq!(snapshot.text(), "aXc");
    assert_eq!(snapshot.len(), 3);
    assert_eq!(snapshot.remote_id(), bid());
}
