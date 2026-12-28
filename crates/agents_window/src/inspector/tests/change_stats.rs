use super::super::file_tree::{ChangeStats, total_line_counts};
use super::*;

fn change_status(changes: &[ChangedFile], path: &Path) -> Option<Color> {
    ChangeStats::build(changes)
        .paths
        .get(path)
        .map(|entry| entry.status)
}

#[test]
fn created_and_modified_files_are_told_apart() {
    let changes = [
        changed("/code/app/new.rs", None, 3, 0),
        changed("/code/app/old.rs", Some("x"), 1, 1),
    ];
    assert_eq!(
        change_status(&changes, Path::new("/code/app/new.rs")),
        Some(Color::Created)
    );
    assert_eq!(
        change_status(&changes, Path::new("/code/app/old.rs")),
        Some(Color::Modified)
    );
    assert_eq!(
        change_status(&changes, Path::new("/code/app/other.rs")),
        None
    );
    assert_eq!(change_status(&[], Path::new("/code/app/new.rs")), None);
}

#[test]
fn an_emptied_file_still_counts_as_modified() {
    let changes = [changed("/a.rs", Some(""), 0, 0)];
    assert_eq!(
        change_status(&changes, Path::new("/a.rs")),
        Some(Color::Modified)
    );
}

#[test]
fn total_counts_add_every_change() {
    assert_eq!(total_line_counts(&[]), Some((0, 0)));
    assert_eq!(
        total_line_counts(&[changed("/a", None, 3, 0), changed("/b", Some("x"), 2, 5)]),
        Some((5, 5))
    );
}

#[test]
fn change_status_duplicate_path_uses_first_entry() {
    let changes = [
        changed("/a.rs", None, 1, 0),
        changed("/a.rs", Some("x"), 2, 1),
    ];
    assert_eq!(
        change_status(&changes, Path::new("/a.rs")),
        Some(Color::Created)
    );
}

#[test]
fn change_status_matches_exact_path_only() {
    let changes = [changed("/code/app/a.rs", None, 1, 0)];
    assert_eq!(change_status(&changes, Path::new("/code/app")), None);
    assert_eq!(change_status(&changes, Path::new("/code/app/b.rs")), None);
}

#[test]
fn total_line_counts_single_change() {
    assert_eq!(
        total_line_counts(&[changed("/a", None, 7, 3)]),
        Some((7, 3))
    );
}

#[test]
fn total_line_counts_zero_counts() {
    assert_eq!(
        total_line_counts(&[changed("/a", None, 0, 0), changed("/b", None, 0, 0)]),
        Some((0, 0))
    );
}
