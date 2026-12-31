//! A diff between two checkpoints gives each file its text at both ends.

use std::fs;

use gpui::TestAppContext;

use super::scenario_tests::{commit_file, init_repository, open};
use super::*;

#[gpui::test]
async fn test_checkpoint_diff_returns_both_texts_for_each_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("repository directory");
    let path = directory.path();
    init_repository(path);
    commit_file(path, "a.txt", "alpha\n", "a");
    commit_file(path, "b.txt", "bravo\n", "b");
    commit_file(path, "c.txt", "charlie\n", "c");
    let repository = open(path, cx);
    let base = repository.checkpoint().await.unwrap();
    fs::write(path.join("a.txt"), "alpha changed\n").unwrap();
    fs::remove_file(path.join("b.txt")).unwrap();
    fs::write(path.join("c.txt"), "charlie changed\n").unwrap();
    fs::write(path.join("d.txt"), "delta\n").unwrap();
    let target = repository.checkpoint().await.unwrap();
    let files = repository.checkpoint_diff(base, target).await.unwrap();
    let by_path: HashMap<String, (Option<String>, Option<String>)> = files
        .into_iter()
        .map(|file| {
            (
                file.path.as_unix_str().to_string(),
                (
                    file.old_content
                        .map(|bytes| String::from_utf8(bytes).unwrap()),
                    file.new_content
                        .map(|bytes| String::from_utf8(bytes).unwrap()),
                ),
            )
        })
        .collect();
    assert_eq!(
        by_path.get("a.txt"),
        Some(&(Some("alpha\n".into()), Some("alpha changed\n".into()))),
        "a.txt: {by_path:?}"
    );
    assert_eq!(
        by_path.get("b.txt"),
        Some(&(Some("bravo\n".into()), None)),
        "b.txt: {by_path:?}"
    );
    assert_eq!(
        by_path.get("c.txt"),
        Some(&(Some("charlie\n".into()), Some("charlie changed\n".into()))),
        "c.txt: {by_path:?}"
    );
    assert_eq!(
        by_path.get("d.txt"),
        Some(&(None, Some("delta\n".into()))),
        "d.txt: {by_path:?}"
    );
}
