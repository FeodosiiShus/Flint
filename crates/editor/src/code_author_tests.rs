use text::Point;

use crate::code_author::{DeclarationRow, code_author_label, code_authors, hunk_changes_rows};

const MAIN_AUTHOR: &str = "Oleksandr Kreminskyi";

fn committed(author: &str) -> DeclarationRow<'_> {
    DeclarationRow {
        blank: false,
        author: Some(author),
    }
}

fn uncommitted() -> DeclarationRow<'static> {
    DeclarationRow {
        blank: false,
        author: None,
    }
}

fn blank(author: Option<&str>) -> DeclarationRow<'_> {
    DeclarationRow {
        blank: true,
        author,
    }
}

fn code_author_text(rows: &[DeclarationRow<'_>], modified: bool) -> (String, bool) {
    let label = code_author_label(&code_authors(rows.iter().copied()), modified);
    (label.text.to_string(), label.show_icon)
}

#[test]
fn test_code_vision_author_shows_single_author() {
    assert_eq!(
        code_author_text(&[committed(MAIN_AUTHOR), committed(MAIN_AUTHOR)], false),
        (MAIN_AUTHOR.to_string(), true),
        "code written by one author should show the full blame name after the person icon"
    );
}

#[test]
fn test_code_vision_author_most_frequent_author_wins() {
    assert_eq!(
        code_author_text(
            &[
                committed("Alice Example"),
                committed(MAIN_AUTHOR),
                committed(MAIN_AUTHOR),
            ],
            false
        ),
        (format!("{MAIN_AUTHOR} +1"), true),
        "the author of most rows should be the main author"
    );
}

#[test]
fn test_code_vision_author_tie_breaks_alphabetically() {
    assert_eq!(
        code_author_text(
            &[committed("Bob Example"), committed("Alice Example")],
            false
        ),
        ("Alice Example +1".to_string(), true),
        "authors with the same row count should resolve to the alphabetically smallest name"
    );
    assert_eq!(
        code_author_text(
            &[
                committed("Bob Example"),
                committed("Bob Example"),
                committed("Aaron Example"),
                committed("Carol Example"),
                committed("Carol Example"),
            ],
            false
        ),
        ("Bob Example +2".to_string(), true),
        "the tie break should only choose among the most frequent authors"
    );
}

#[test]
fn test_code_vision_author_counts_other_authors() {
    assert_eq!(
        code_author_text(
            &[
                committed(MAIN_AUTHOR),
                committed(MAIN_AUTHOR),
                committed(MAIN_AUTHOR),
                committed("Alice Example"),
                committed("Bob Example"),
                committed("Alice Example"),
            ],
            false
        ),
        (format!("{MAIN_AUTHOR} +2"), true),
        "the count after the main author should be the number of distinct other authors"
    );
}

#[test]
fn test_code_vision_author_marks_modified_code() {
    assert_eq!(
        code_author_text(&[committed(MAIN_AUTHOR)], true),
        (format!("{MAIN_AUTHOR} *"), true),
        "modified code by one author should end with an asterisk"
    );
    assert_eq!(
        code_author_text(
            &[
                committed(MAIN_AUTHOR),
                committed(MAIN_AUTHOR),
                committed("Alice Example"),
            ],
            true
        ),
        (format!("{MAIN_AUTHOR} +1 *"), true),
        "modified code by several authors should end with an asterisk after the count"
    );
}

#[test]
fn test_code_vision_author_new_code_without_authors() {
    let cases = [
        (Vec::new(), "a declaration without rows"),
        (
            vec![uncommitted(), uncommitted()],
            "a declaration made only of uncommitted rows",
        ),
        (
            vec![committed("")],
            "a declaration whose blame has no author name",
        ),
    ];
    for (rows, description) in cases {
        for modified in [false, true] {
            assert_eq!(
                code_author_text(&rows, modified),
                ("new *".to_string(), false),
                "{description} should read as new code without the person icon"
            );
        }
    }
    assert!(
        code_authors([uncommitted(), committed(MAIN_AUTHOR)]).has_uncommitted_rows,
        "rows without blame should mark the declaration as changed when no diff is loaded"
    );
}

#[test]
fn test_code_vision_author_ignores_blank_rows() {
    let rows = [
        committed(MAIN_AUTHOR),
        blank(Some("Alice Example")),
        blank(None),
        committed(MAIN_AUTHOR),
    ];
    assert_eq!(
        code_author_text(&rows, false),
        (MAIN_AUTHOR.to_string(), true),
        "blank rows should neither choose the main author nor count as other authors"
    );
    assert!(
        !code_authors(rows).has_uncommitted_rows,
        "a blank row without blame should not mark the declaration as changed"
    );
}

#[test]
fn test_code_vision_author_modified_only_by_hunks_inside_declaration() {
    let declaration = 4..=9;
    let cases = [
        (
            Point::new(6, 0)..Point::new(7, 0),
            true,
            "a changed row inside",
        ),
        (
            Point::new(4, 0)..Point::new(5, 0),
            true,
            "a changed first row",
        ),
        (
            Point::new(9, 0)..Point::new(10, 0),
            true,
            "a changed last row",
        ),
        (
            Point::new(9, 0)..Point::new(9, 1),
            true,
            "a changed last row without a trailing newline",
        ),
        (
            Point::new(2, 0)..Point::new(4, 0),
            false,
            "rows changed right above",
        ),
        (
            Point::new(10, 0)..Point::new(12, 0),
            false,
            "rows changed right below",
        ),
        (
            Point::new(6, 0)..Point::new(6, 0),
            true,
            "rows deleted inside",
        ),
        (
            Point::new(4, 0)..Point::new(4, 0),
            false,
            "rows deleted right above",
        ),
        (
            Point::new(10, 0)..Point::new(10, 0),
            false,
            "rows deleted right below",
        ),
    ];
    for (hunk, expected, description) in cases {
        assert_eq!(
            hunk_changes_rows(&hunk, &declaration),
            expected,
            "{description} the declaration rows {declaration:?}"
        );
    }
}
