use super::*;
use git::repository::RepoPath;
use std::path::PathBuf as StdPathBuf;

fn repo_path(path: &str) -> RepoPath {
    RepoPath::new(path).expect("a repository path")
}

fn diff(path: &str, old_text: Option<&str>, new_text: &str) -> ComputedDiff {
    ComputedDiff::new(FileDiff {
        path: StdPathBuf::from(path),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: new_text.to_string(),
    })
}

fn shown(rows: &[ComputedDiff]) -> Vec<(String, Option<String>, usize, usize)> {
    rows.iter()
        .map(|row| {
            (
                row.path().to_string_lossy().into_owned(),
                row.file.old_text.clone(),
                row.added,
                row.removed,
            )
        })
        .collect()
}

#[test]
fn several_reported_edits_of_one_file_are_one_file_with_the_combined_diff() {
    let rows = combine(vec![
        diff("/code/app/a.ts", Some("one\n"), "one\ntwo\n"),
        diff("/code/app/b.ts", Some("x\n"), "y\n"),
        diff("/code/app/a.ts", Some("one\ntwo\n"), "one\ntwo\nthree\n"),
    ]);
    assert_eq!(
        shown(&rows),
        vec![
            (
                "/code/app/a.ts".to_string(),
                Some("one\n".to_string()),
                2,
                0
            ),
            ("/code/app/b.ts".to_string(), Some("x\n".to_string()), 1, 1),
        ]
    );
    assert_eq!(
        rows.first().map(|row| row.file.new_text.as_str()),
        Some("one\ntwo\nthree\n")
    );
}

#[test]
fn a_file_edited_back_to_its_old_text_is_not_listed() {
    assert!(
        combine(vec![
            diff("/code/app/a.ts", Some("one\n"), "two\n"),
            diff("/code/app/a.ts", Some("two\n"), "one\n"),
        ])
        .is_empty()
    );
}

#[test]
fn a_reported_added_and_deleted_file_keep_their_kind() {
    let rows = combine(vec![
        diff("/code/app/new.ts", None, "new\n"),
        diff("/code/app/gone.ts", Some("gone\n"), ""),
    ]);
    assert_eq!(rows.len(), 2);
    assert!(rows.first().is_some_and(|row| row.file.old_text.is_none()));
    assert!(rows.get(1).is_some_and(
        |row| row.file.new_text.is_empty() && row.file.old_text.as_deref() == Some("gone\n")
    ));
}

#[test]
fn checkpoint_rows_name_added_deleted_and_renamed_files() {
    let work = Path::new("/code/app");
    let renamed = checkpoint_row(
        &CheckpointFile {
            path: repo_path("новое 😀.ts"),
            renamed_from: Some(repo_path("старое имя.ts")),
            old_content: Some(b"same\n".to_vec()),
            new_content: Some(b"same\n".to_vec()),
            is_binary: false,
            is_truncated: false,
            mode_changed: false,
        },
        work,
    )
    .expect("a rename is listed");
    assert_eq!(
        renamed.path().to_string_lossy().into_owned(),
        "/code/app/новое 😀.ts"
    );
    assert_eq!(renamed.added, 0);
    assert_eq!(renamed.removed, 0);
    assert_eq!(
        renamed
            .renamed_from
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned()),
        Some("/code/app/старое имя.ts".to_string())
    );

    let added = checkpoint_row(
        &CheckpointFile {
            path: repo_path("added.ts"),
            renamed_from: None,
            old_content: None,
            new_content: Some(b"new\n".to_vec()),
            is_binary: false,
            is_truncated: false,
            mode_changed: false,
        },
        work,
    )
    .expect("an added file is listed");
    assert!(added.file.old_text.is_none());
    assert_eq!((added.added, added.removed), (1, 0));

    let deleted = checkpoint_row(
        &CheckpointFile {
            path: repo_path("gone.ts"),
            renamed_from: None,
            old_content: Some(b"gone\n".to_vec()),
            new_content: None,
            is_binary: false,
            is_truncated: false,
            mode_changed: false,
        },
        work,
    )
    .expect("a deleted file is listed");
    assert_eq!(deleted.file.new_text, "");
    assert_eq!((deleted.added, deleted.removed), (0, 1));
}

#[test]
fn a_checkpoint_row_back_to_its_old_text_is_not_listed() {
    let row = checkpoint_row(
        &CheckpointFile {
            path: repo_path("a.ts"),
            renamed_from: None,
            old_content: Some(b"one\n".to_vec()),
            new_content: Some(b"one\n".to_vec()),
            is_binary: false,
            is_truncated: false,
            mode_changed: false,
        },
        Path::new("/code/app"),
    );
    assert!(row.is_none());
}

#[test]
fn a_reported_deletion_flagged_by_a_delete_tool_stays_deleted() {
    let mut gone = diff("/code/app/gone.ts", Some("gone\n"), "");
    gone.deleted = true;
    let mut emptied = diff("/code/app/emptied.ts", Some("x\n"), "");
    emptied.deleted = false;
    let rows = combine(vec![gone, emptied]);
    assert_eq!(rows.len(), 2);
    assert!(rows.first().is_some_and(|row| row.deleted), "delete tool");
    assert!(
        rows.get(1).is_some_and(|row| !row.deleted),
        "an edit to empty is not a deletion"
    );
}
