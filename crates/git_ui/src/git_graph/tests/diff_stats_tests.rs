use super::*;

#[test]
fn compute_diff_stats_counts_like_git_for_tricky_texts() {
    let file = |path: &str, old_text: Option<&str>, new_text: Option<&str>, is_binary| CommitFile {
        path: RepoPath::new(path).expect("the path is valid"),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: new_text.map(ToOwned::to_owned),
        is_binary,
        is_truncated: false,
    };
    let diff = CommitDiff {
        files: vec![
            file("added_noeol.txt", None, Some("no newline"), false),
            file("deleted.txt", Some("a\nb\n"), None, false),
            file("crlf.txt", Some("a\r\n"), Some("b\r\n"), false),
            file("eol_removed.txt", Some("a\n"), Some("a"), false),
            file("binary.bin", Some(""), Some(""), true),
            file("mode.sh", Some("same\n"), Some("same\n"), false),
        ],
        is_shallow_boundary: false,
    };
    assert_eq!(compute_diff_stats(&diff), (3, 4));
}
