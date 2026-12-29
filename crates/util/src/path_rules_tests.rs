use std::path::{Path, PathBuf};

use crate::path_list::{PathList, SerializedPathList};
use crate::paths::{
    PathExt as _, PathMatcher, PathStyle, PathWithPosition, insert_subtree, is_absolute,
    normalize_lexically, path_within_subtree,
};
use path::rel_path::rel_path;

#[test]
fn normalizing_resolves_dots_without_leaving_the_root() {
    for (input, expected) in [
        ("", Some("")),
        ("a/./b", Some("a/b")),
        ("a/b/../..", Some("")),
        ("a/b/../../c", Some("c")),
        ("a//b///", Some("a/b")),
        ("/a/./b/..", Some("/a")),
        ("/a/..", Some("/")),
        ("///", Some("/")),
        ("a/.../b", Some("a/.../b")),
        ("über/café/../x", Some("über/x")),
        ("..", None),
        ("a/b/../../../c", None),
        ("/a/../../b", None),
    ] {
        assert_eq!(
            normalize_lexically(Path::new(input)).ok(),
            expected.map(PathBuf::from),
            "{input:?}"
        );
    }
}

#[test]
fn a_granted_folder_covers_everything_below_it() {
    let cases: &[(&[&str], &str, &[&str])] = &[
        (&[], "/a", &["/a"]),
        (&["/a"], "/a", &["/a"]),
        (&["/a"], "/a/b/c", &["/a"]),
        (&["/a/b", "/x", "/a/c"], "/a", &["/x", "/a"]),
        (&["/a"], "/ab", &["/a", "/ab"]),
        (&["/a"], "/", &["/"]),
        (&["a"], "a/b", &["a"]),
    ];
    for (granted, added, expected) in cases {
        let mut subtrees = granted.iter().map(PathBuf::from).collect();
        insert_subtree(&mut subtrees, PathBuf::from(added));
        assert_eq!(
            subtrees,
            expected.iter().map(PathBuf::from).collect::<Vec<_>>(),
            "{added} added to {granted:?}"
        );
    }
}

#[test]
fn only_paths_at_or_below_a_granted_folder_are_within_it() {
    let cases: &[(&str, &[&str], bool)] = &[
        ("/a/b", &[], false),
        ("/a/b/c", &["/a/b/c"], true),
        ("/a/b", &["/x", "/a"], true),
        ("/a/b/c", &["/a/b/c/d"], false),
        ("/a/bc", &["/a/b"], false),
        ("/a", &["/"], true),
        ("ab/c", &["a"], false),
        ("", &["/a"], false),
    ];
    for (path, granted, expected) in cases {
        assert_eq!(
            path_within_subtree(Path::new(path), granted.iter().map(Path::new)),
            *expected,
            "{path} within {granted:?}"
        );
    }
}

#[test]
fn absolute_paths_are_recognized_in_both_styles() {
    for (path, style, expected) in [
        ("/a", PathStyle::Unix, true),
        ("a", PathStyle::Unix, false),
        (r"\a", PathStyle::Unix, false),
        ("C:/a", PathStyle::Unix, false),
        (r"C:\a", PathStyle::Windows, true),
        ("C:/a", PathStyle::Windows, true),
        (r"\a", PathStyle::Windows, true),
        ("C:a", PathStyle::Windows, false),
        ("CD:/a", PathStyle::Windows, false),
        ("1:/a", PathStyle::Windows, false),
        ("", PathStyle::Windows, false),
    ] {
        assert_eq!(is_absolute(path, style), expected, "{path:?} {style:?}");
    }
}

#[test]
fn a_position_suffix_is_split_from_the_path() {
    for (input, path, row, column) in [
        ("test_file.rs:0:0", "test_file.rs", Some(0), Some(0)),
        ("test_file.rs:", "test_file.rs", None, None),
        ("test_file.rs:1:", "test_file.rs", Some(1), None),
        ("test_file:10:1:", "test_file", Some(10), Some(1)),
        ("test_file.rs::1", "test_file.rs", Some(1), None),
        ("test_file.rs:1::", "test_file.rs", Some(1), None),
        ("test_file.rs::1:2", "test_file.rs", Some(1), Some(2)),
        ("test_file.rs:1::2", "test_file.rs:1", Some(2), None),
        ("test_file.rs:1:2:3", "test_file.rs:1", Some(2), Some(3)),
        ("test_file.rs:a:b", "test_file.rs:a:b", None, None),
        ("te:22:5", "te", Some(22), Some(5)),
        ("test.c(22,5)", "test.c", Some(22), Some(5)),
        ("test.c(22):", "test.c", Some(22), None),
        ("main (1).log", "main (1).log", None, None),
        ("Types.hs:(617,9)-(670,28):", "Types.hs", Some(617), Some(9)),
        ("foo/bar:34:in", "foo/bar", Some(34), None),
        ("a:bc:.zip:1", "a:bc:.zip", Some(1), None),
        ("  foo.rs:12  ", "foo.rs", Some(12), None),
    ] {
        assert_eq!(
            PathWithPosition::parse_str(input),
            PathWithPosition {
                path: PathBuf::from(path),
                row,
                column,
            },
            "{input:?}"
        );
    }
}

#[test]
fn a_position_is_written_back_after_the_path() {
    for (row, column, expected) in [
        (None, None, "a.rs"),
        (Some(9), None, "a.rs:9"),
        (Some(9), Some(2), "a.rs:9:2"),
        (None, Some(2), "a.rs"),
    ] {
        let position = PathWithPosition {
            path: PathBuf::from("a.rs"),
            row,
            column,
        };
        assert_eq!(
            position.to_string(&|path| path.display().to_string()),
            expected
        );
    }
}

#[test]
fn glob_patterns_match_files_and_folders() {
    for (pattern, path, expected) in [
        ("**/.git", "nested/.git", true),
        ("**/.git", "nested/.gitignore", false),
        ("target/**", "target/debug/app", true),
        ("target/**", "src/target.rs", false),
        ("*.rs", "src/main.rs", true),
        ("*.rs", "main.md", false),
        ("src", "nested/src", true),
        ("src", "srcs/main.rs", false),
        ("ignored/", "ignored/file.txt", true),
        ("ignored/", "other/ignored.txt", false),
    ] {
        let matcher = PathMatcher::new([pattern], PathStyle::Unix).unwrap();
        assert_eq!(
            matcher.is_match(rel_path(path)),
            expected,
            "{pattern} on {path}"
        );
        assert_eq!(
            matcher.is_match_std_path(Path::new(path)),
            expected,
            "{pattern} on {path}"
        );
    }
    assert!(PathMatcher::new(["valid", "["], PathStyle::Unix).is_err());
    assert!(!PathMatcher::default().is_match(rel_path("a.rs")));
}

#[test]
fn a_path_is_quoted_for_the_shell_that_reads_it() {
    let quoted = |path: &str, kind| Path::new(path).try_shell_safe(kind).unwrap();
    let posix = crate::shell::ShellKind::Posix;
    assert_eq!(quoted("/tmp/simple", posix), "/tmp/simple");
    assert_eq!(
        shlex::split(&quoted("/tmp/hello world", posix)),
        Some(vec![String::from("/tmp/hello world")])
    );
    assert_eq!(
        quoted("/tmp/hello world", crate::shell::ShellKind::PowerShell),
        "'/tmp/hello world'"
    );
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_keeps_its_bytes() {
    use std::os::unix::ffi::OsStrExt as _;
    assert_eq!(
        <PathBuf as crate::paths::PathExt>::try_from_bytes(b"/a/\xff").unwrap(),
        PathBuf::from(std::ffi::OsStr::from_bytes(b"/a/\xff"))
    );
}

#[test]
fn removing_a_path_keeps_the_order_of_the_others() {
    let list = PathList::new(&["c", "a", "b"]);
    let removed = list.without_path(Path::new("b"));
    assert_eq!(
        removed.ordered_paths().collect::<Vec<_>>(),
        [Path::new("c"), Path::new("a")]
    );
    assert_eq!(list.without_path(Path::new("missing")), list);
}

#[test]
fn a_damaged_saved_path_list_is_repaired() {
    for (paths, order, expected_paths) in [
        ("b\na", "0,1", &["a", "b"][..]),
        ("a\nb", "1,bad", &["a", "b"][..]),
        ("a\nb", "1,0,2", &["a", "b"][..]),
        ("", "", &[][..]),
    ] {
        let list = PathList::deserialize(&SerializedPathList {
            paths: String::from(paths),
            order: String::from(order),
        });
        assert_eq!(
            list.paths(),
            expected_paths.iter().map(PathBuf::from).collect::<Vec<_>>(),
            "{paths:?} {order:?}"
        );
        assert_eq!(
            list.order(),
            (0..expected_paths.len()).collect::<Vec<_>>(),
            "{paths:?} {order:?}"
        );
    }
}
