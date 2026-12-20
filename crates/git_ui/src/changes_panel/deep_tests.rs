use git::status::{FileStatus, StatusCode, TrackedStatus, UnmergedStatus, UnmergedStatusCode};
use gpui::px;
use ui::Color;

use super::*;

fn tracked(index_status: StatusCode, worktree_status: StatusCode) -> FileStatus {
    FileStatus::Tracked(TrackedStatus {
        index_status,
        worktree_status,
    })
}

fn unmerged() -> FileStatus {
    FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Added,
        second_head: UnmergedStatusCode::Updated,
    })
}

macro_rules! diff_kind_cases {
    ($(($name:ident, $line:expr, $kind:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(diff_line_kind($line), $kind, "{:?}", $line);
            }
        )*
    };
}

diff_kind_cases![
    (
        diff_kind_file_header_full,
        "diff --git a/a b/a",
        DiffLineKind::FileHeader
    ),
    (
        diff_kind_file_header_minimal_space,
        "diff --git ",
        DiffLineKind::FileHeader
    ),
    (
        diff_kind_no_trailing_space_is_context,
        "diff --git",
        DiffLineKind::Context
    ),
    (
        diff_kind_similar_word_is_context,
        "diff --github",
        DiffLineKind::Context
    ),
    (diff_kind_hunk_header, "@@ -1 +1 @@", DiffLineKind::Hunk),
    (diff_kind_hunk_two_chars, "@@", DiffLineKind::Hunk),
    (diff_kind_hunk_many_ats, "@@@@@", DiffLineKind::Hunk),
    (diff_kind_single_at_is_context, "@", DiffLineKind::Context),
    (
        diff_kind_indented_hunk_is_context,
        " @@ -1 +1 @@",
        DiffLineKind::Context
    ),
    (diff_kind_added_line, "+added", DiffLineKind::Added),
    (diff_kind_added_single_plus, "+", DiffLineKind::Added),
    (diff_kind_added_plus_space, "+ ", DiffLineKind::Added),
    (diff_kind_plus_plus_is_added, "++a", DiffLineKind::Added),
    (
        diff_kind_plus_plus_plus_is_context,
        "+++",
        DiffLineKind::Context
    ),
    (
        diff_kind_plus_plus_plus_header_is_context,
        "+++ b/file",
        DiffLineKind::Context
    ),
    (diff_kind_removed_line, "-removed", DiffLineKind::Removed),
    (diff_kind_removed_single_dash, "-", DiffLineKind::Removed),
    (diff_kind_removed_dash_space, "- ", DiffLineKind::Removed),
    (diff_kind_dash_dash_is_removed, "--a", DiffLineKind::Removed),
    (
        diff_kind_dash_dash_dash_is_context,
        "---",
        DiffLineKind::Context
    ),
    (
        diff_kind_dash_dash_dash_header_is_context,
        "--- a/file",
        DiffLineKind::Context
    ),
    (diff_kind_empty_is_context, "", DiffLineKind::Context),
    (
        diff_kind_plain_text_is_context,
        "context",
        DiffLineKind::Context
    ),
    (
        diff_kind_leading_space_is_context,
        " context",
        DiffLineKind::Context
    ),
    (
        diff_kind_tab_is_context,
        "\tindented",
        DiffLineKind::Context
    ),
    (diff_kind_unicode_added, "+привет", DiffLineKind::Added),
    (diff_kind_unicode_removed, "-привет", DiffLineKind::Removed),
];

macro_rules! display_line_cases {
    ($(($name:ident, $line:expr, $displayed:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(display_diff_line($line), $displayed, "{:?}", $line);
            }
        )*
    };
}

display_line_cases![
    (display_line_strips_cr, "+added\r", "+added"),
    (display_line_strips_multiple_trailing_cr, "line\r\r", "line"),
    (display_line_empty_becomes_space, "", " "),
    (display_line_single_cr_becomes_space, "\r", " "),
    (display_line_cr_only_trailing, "a\rb\r", "a\rb"),
    (display_line_preserves_inner_cr, "a\rb", "a\rb"),
    (display_line_preserves_spaces, "   ", "   "),
    (display_line_preserves_plain, "plain text", "plain text"),
    (display_line_preserves_header, "+++ b/file", "+++ b/file"),
    (display_line_header_strips_cr, "--- a/file\r", "--- a/file"),
    (display_line_tab_preserved, "\tcontext", "\tcontext"),
    (display_line_unicode_preserved, "+ветка\r", "+ветка"),
    (display_line_only_newline_preserved, "\n", "\n"),
];

macro_rules! status_letter_cases {
    ($(($name:ident, $status:expr, $letter:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(status_letter($status), $letter);
            }
        )*
    };
}

status_letter_cases![
    (status_letter_untracked, FileStatus::Untracked, "U"),
    (status_letter_ignored, FileStatus::Ignored, "M"),
    (status_letter_conflicted, unmerged(), "!"),
    (
        status_letter_added_index,
        tracked(StatusCode::Added, StatusCode::Unmodified),
        "A"
    ),
    (
        status_letter_added_worktree,
        tracked(StatusCode::Unmodified, StatusCode::Added),
        "A"
    ),
    (
        status_letter_deleted_index,
        tracked(StatusCode::Deleted, StatusCode::Unmodified),
        "D"
    ),
    (
        status_letter_deleted_worktree,
        tracked(StatusCode::Unmodified, StatusCode::Deleted),
        "D"
    ),
    (
        status_letter_modified_index,
        tracked(StatusCode::Modified, StatusCode::Unmodified),
        "M"
    ),
    (
        status_letter_modified_worktree,
        tracked(StatusCode::Unmodified, StatusCode::Modified),
        "M"
    ),
    (
        status_letter_renamed,
        tracked(StatusCode::Renamed, StatusCode::Unmodified),
        "M"
    ),
    (
        status_letter_copied,
        tracked(StatusCode::Unmodified, StatusCode::Copied),
        "M"
    ),
    (
        status_letter_type_changed,
        tracked(StatusCode::TypeChanged, StatusCode::Unmodified),
        "M"
    ),
    (
        status_letter_unmodified,
        tracked(StatusCode::Unmodified, StatusCode::Unmodified),
        "M"
    ),
];

#[test]
fn status_letter_created_takes_precedence_over_deleted() {
    assert_eq!(
        status_letter(tracked(StatusCode::Added, StatusCode::Deleted)),
        "A"
    );
}

#[test]
fn status_letter_deleted_with_added_worktree_is_not_deleted() {
    assert_eq!(
        status_letter(tracked(StatusCode::Deleted, StatusCode::Added)),
        "A"
    );
}

#[test]
fn status_letter_conflicted_precedes_all_kinds() {
    let conflict = FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Deleted,
        second_head: UnmergedStatusCode::Deleted,
    });
    assert_eq!(status_letter(conflict), "!");
}

#[test]
fn status_color_untracked_is_success() {
    assert_eq!(status_color(FileStatus::Untracked), Color::Success);
}

#[test]
fn status_color_ignored_is_modified() {
    assert_eq!(status_color(FileStatus::Ignored), Color::Modified);
}

#[test]
fn status_color_conflicted_is_error() {
    assert_eq!(status_color(unmerged()), Color::Error);
}

#[test]
fn status_color_added_is_success() {
    assert_eq!(
        status_color(tracked(StatusCode::Added, StatusCode::Unmodified)),
        Color::Success
    );
    assert_eq!(
        status_color(tracked(StatusCode::Unmodified, StatusCode::Added)),
        Color::Success
    );
}

#[test]
fn status_color_deleted_is_error() {
    assert_eq!(
        status_color(tracked(StatusCode::Deleted, StatusCode::Unmodified)),
        Color::Error
    );
    assert_eq!(
        status_color(tracked(StatusCode::Unmodified, StatusCode::Deleted)),
        Color::Error
    );
}

#[test]
fn status_color_modified_and_renamed_are_modified() {
    assert_eq!(
        status_color(tracked(StatusCode::Modified, StatusCode::Unmodified)),
        Color::Modified
    );
    assert_eq!(
        status_color(tracked(StatusCode::Unmodified, StatusCode::Modified)),
        Color::Modified
    );
    assert_eq!(
        status_color(tracked(StatusCode::Renamed, StatusCode::Unmodified)),
        Color::Modified
    );
    assert_eq!(
        status_color(tracked(StatusCode::Copied, StatusCode::Unmodified)),
        Color::Modified
    );
}

#[test]
fn status_color_created_precedes_deleted() {
    assert_eq!(
        status_color(tracked(StatusCode::Added, StatusCode::Deleted)),
        Color::Success
    );
}

#[test]
fn status_color_unmodified_is_modified() {
    assert_eq!(
        status_color(tracked(StatusCode::Unmodified, StatusCode::Unmodified)),
        Color::Modified
    );
}

#[test]
fn panel_constants_are_stable() {
    assert_eq!(PANEL_KEY, "GitChangesPanel");
    assert_eq!(PANEL_NAME, "Changes");
    assert_eq!(DEFAULT_WIDTH, px(380.));
    assert_eq!(MIN_WIDTH, px(240.));
}
