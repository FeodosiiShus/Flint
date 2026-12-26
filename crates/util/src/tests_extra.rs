#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2540 lines")
)]
use std::{
    borrow::Cow,
    cmp::Ordering,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::json;

use crate::{
    ConnectionResult, NumericPrefixWithSuffix, RangeExt, default, extend_sorted,
    is_utf8_char_boundary, merge_json_value_into, merge_non_null_json_value_into, parse_os_release,
    path_list::PathList,
    paths::{
        self, FILE_ROW_COLUMN_DELIMITER, PathExt as _, PathMatcher, PathStyle, PathWithPosition,
        RemotePathBuf, SanitizedPath, SortMode, SortOrder, compare_paths, compare_rel_paths,
        compare_rel_paths_by, component_matches_ignore_ascii_case, insert_subtree, is_absolute,
        natural_sort, normalize_lexically, path_ends_with, path_within_subtree, strip_path_suffix,
    },
    redact::{is_valid_environment_name, redact_command, should_redact},
    split_str_with_ranges, truncate, truncate_and_remove_front, truncate_and_trailoff,
    truncate_lines_and_trailoff, truncate_lines_to_byte_limit, truncate_to_byte_limit,
    union_json_value_into, word_consists_of_emojis,
};
use path::rel_path::rel_path;

macro_rules! lex_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                normalize_lexically(Path::new($input)),
                Ok(PathBuf::from($expected))
            );
        }
    };
}

macro_rules! lex_err_test {
    ($name:ident, $input:expr) => {
        #[test]
        fn $name() {
            assert!(normalize_lexically(Path::new($input)).is_err());
        }
    };
}

macro_rules! subtree_test {
    ($name:ident, [$($init:expr),*], $insert:expr, [$($expected:expr),*]) => {
        #[test]
        fn $name() {
            let mut subtrees = vec![$(PathBuf::from($init)),*];
            insert_subtree(&mut subtrees, PathBuf::from($insert));
            assert_eq!(subtrees, vec![$(PathBuf::from($expected)),*]);
        }
    };
}

macro_rules! within_test {
    ($name:ident, $path:expr, [$($subtree:expr),*], $expected:expr) => {
        #[test]
        fn $name() {
            let subtrees: Vec<PathBuf> = vec![$(PathBuf::from($subtree)),*];
            assert_eq!(
                path_within_subtree(
                    Path::new($path),
                    subtrees.iter().map(|path| path.as_path())
                ),
                $expected
            );
        }
    };
}

macro_rules! parse_case {
    ($name:ident, $input:expr, $path:expr, $row:expr, $col:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                PathWithPosition::parse_str($input),
                PathWithPosition {
                    path: PathBuf::from($path),
                    row: $row,
                    column: $col,
                }
            );
        }
    };
}

macro_rules! sort_test {
    ($name:ident, $left:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(natural_sort($left, $right), $expected);
        }
    };
}

macro_rules! trunc_test {
    ($name:ident, $input:expr, $max:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let result = truncate($input, $max);
            assert_eq!(result, $expected);
            assert!(result.len() <= $input.len());
        }
    };
}

macro_rules! bytes_limit_test {
    ($name:ident, $input:expr, $max:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(truncate_to_byte_limit($input, $max), $expected);
        }
    };
}

macro_rules! lines_limit_test {
    ($name:ident, $input:expr, $max:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(truncate_lines_to_byte_limit($input, $max), $expected);
        }
    };
}

macro_rules! split_range_test {
    ($name:ident, $input:expr, $pat:expr, [$($range:expr => $piece:expr),*]) => {
        #[test]
        fn $name() {
            let result = split_str_with_ranges($input, &$pat);
            assert_eq!(result, vec![$(($range, $piece)),*]);
        }
    };
}

macro_rules! marked_offset_test {
    ($name:ident, $input:expr, $text:expr, [$($offset:expr),*]) => {
        #[test]
        fn $name() {
            let result = marked_text_offsets($input);
            assert_eq!(result, (String::from($text), vec![$($offset),*]));
        }
    };
}

macro_rules! shell_new_test {
    ($name:ident, $program:expr, $is_windows:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(ShellKind::new($program, $is_windows), $expected);
        }
    };
}

macro_rules! shell_var_test {
    ($name:ident, $kind:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($kind.to_shell_variable($input), $expected);
        }
    };
}

macro_rules! args_test {
    ($name:ident, $kind:expr, $interactive:expr, $command:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                $kind.args_for_shell($interactive, String::from($command)),
                $expected
            );
        }
    };
}

macro_rules! redact_suffix_test {
    ($name:ident, $var:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(should_redact($var), $expected);
        }
    };
}

macro_rules! slug_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($crate::markdown::generate_heading_slug($input), $expected);
        }
    };
}

macro_rules! fragment_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(crate::markdown::split_local_url_fragment($input), $expected);
        }
    };
}

macro_rules! source_pos_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                crate::markdown::source_position_from_fragment($input),
                $expected
            );
        }
    };
}

macro_rules! markdown_escape_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                crate::markdown::MarkdownEscaped($input).to_string(),
                $expected
            );
        }
    };
}

macro_rules! inline_code_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                crate::markdown::MarkdownInlineCode($input).to_string(),
                $expected
            );
        }
    };
}

use crate::{
    markdown::{MarkdownCodeBlock, MarkdownString},
    shell::ShellKind,
    test::{
        TextRangeMarker, generate_marked_text, marked_text_offsets, marked_text_offsets_by,
        marked_text_ranges, marked_text_ranges_by,
    },
};

#[test]
fn utf8_boundary_ascii_low() {
    assert!(is_utf8_char_boundary(0));
    assert!(is_utf8_char_boundary(65));
    assert!(is_utf8_char_boundary(127));
}

#[test]
fn utf8_boundary_continuation() {
    assert!(!is_utf8_char_boundary(128));
    assert!(!is_utf8_char_boundary(129));
    assert!(!is_utf8_char_boundary(191));
}

#[test]
fn utf8_boundary_leading() {
    assert!(is_utf8_char_boundary(192));
    assert!(is_utf8_char_boundary(193));
    assert!(is_utf8_char_boundary(223));
    assert!(is_utf8_char_boundary(240));
    assert!(is_utf8_char_boundary(255));
}

#[test]
fn utf8_boundary_matches_std_everywhere() {
    for byte in 0..=255u8 {
        let expected = byte < 128 || byte >= 192;
        assert_eq!(is_utf8_char_boundary(byte), expected, "byte {byte}");
    }
}

lex_test!(lex_identity, "a", "a");
lex_test!(lex_nested, "a/b/c", "a/b/c");
lex_test!(lex_cur_dir, "a/./b", "a/b");
lex_test!(lex_parent, "a/b/../c", "a/c");
lex_test!(lex_parent_to_empty, "a/b/../..", "");
lex_test!(lex_parent_chain, "a/b/../../c", "c");
lex_test!(lex_empty, "", "");
lex_test!(lex_double_slashes, "a//b", "a/b");
lex_test!(lex_trailing_slashes, "a/b///", "a/b");
lex_test!(lex_absolute, "/a", "/a");
lex_test!(lex_absolute_cur, "/a/./b", "/a/b");
lex_test!(lex_absolute_parent, "/a/b/../c", "/a/c");
lex_test!(lex_absolute_to_root, "/a/..", "/");
lex_test!(lex_absolute_collapse, "/a/b/../..", "/");
lex_test!(lex_absolute_multi_slash, "/a//b///c", "/a/b/c");
lex_test!(lex_root, "/", "/");
lex_test!(lex_triple_root, "///", "/");
lex_test!(lex_hidden, ".hidden/x", ".hidden/x");
lex_test!(lex_unicode, "über/café/../x", "über/x");
lex_test!(lex_three_dots, "a/.../b", "a/.../b");
lex_test!(lex_spaces, "a b/ c /d", "a b/ c /d");
lex_err_test!(lex_err_leading_parent, "../a");
lex_err_test!(lex_err_parents, "../../a");
lex_err_test!(lex_err_dotdot, "..");
lex_err_test!(lex_err_escape, "a/b/../../../c");
lex_err_test!(lex_err_absolute_escape, "/../a");
lex_err_test!(lex_err_absolute_deep_escape, "/a/../../b");
lex_err_test!(lex_err_absolute_dotdot, "/..");

subtree_test!(subtree_add_root, [], "/a", ["/a"]);
subtree_test!(subtree_covered_child, ["/a"], "/a/b", ["/a"]);
subtree_test!(subtree_covered_equal, ["/a"], "/a", ["/a"]);
subtree_test!(subtree_prune_child, ["/a/b"], "/a", ["/a"]);
subtree_test!(subtree_prune_children, ["/a/b", "/a/c"], "/a", ["/a"]);
subtree_test!(subtree_unrelated, ["/a", "/b"], "/a/b", ["/a", "/b"]);
subtree_test!(
    subtree_prune_keeps_order,
    ["/a/b", "/x"],
    "/a",
    ["/x", "/a"]
);
subtree_test!(subtree_component_boundary, ["/a"], "/ab", ["/a", "/ab"]);
subtree_test!(
    subtree_component_boundary_reverse,
    ["/a/b"],
    "/a/bc",
    ["/a/b", "/a/bc"]
);
subtree_test!(subtree_root_covers_all, ["/a"], "/", ["/"]);
subtree_test!(subtree_root_existing, ["/"], "/a", ["/"]);
subtree_test!(
    subtree_sibling_append,
    ["/a/b", "/x/y"],
    "/a/c",
    ["/a/b", "/x/y", "/a/c"]
);
subtree_test!(
    subtree_already_covered_by_multiple,
    ["/a", "/b", "/c"],
    "/a/b",
    ["/a", "/b", "/c"]
);
subtree_test!(
    subtree_prune_many,
    ["/a/x", "/a/y", "/z"],
    "/a",
    ["/z", "/a"]
);
subtree_test!(subtree_nested_insert, ["/a"], "/a/b/c", ["/a"]);
subtree_test!(subtree_relative, ["a"], "a/b", ["a"]);
subtree_test!(subtree_relative_add, ["x"], "a/b", ["x", "a/b"]);
subtree_test!(subtree_empty_insert, [], "", [""]);
subtree_test!(subtree_empty_covered, [""], "a", [""]);

within_test!(within_none, "/a/b", [], false);
within_test!(within_match_parent, "/a/b/c", ["/a"], true);
within_test!(within_match_exact, "/a/b/c", ["/a/b/c"], true);
within_test!(within_match_deeper, "/a/b/c", ["/a/b/c/d"], false);
within_test!(within_second, "/a/b", ["/x", "/a"], true);
within_test!(within_component_boundary, "/a/bc", ["/a/b"], false);
within_test!(within_root, "/a", ["/"], true);
within_test!(within_root_exact, "/", ["/"], true);
within_test!(within_relative, "a/b", ["a"], true);
within_test!(within_relative_partial, "ab/c", ["a"], false);
within_test!(within_leaf, "/a/b", ["/a/b"], true);
within_test!(within_empty_path, "", ["/a"], false);

#[test]
fn util_is_absolute_variants() {
    assert!(is_absolute("/a", PathStyle::Unix));
    assert!(!is_absolute("a", PathStyle::Unix));
    assert!(!is_absolute(r"\a", PathStyle::Unix));
    assert!(!is_absolute("C:/a", PathStyle::Unix));
    assert!(is_absolute(r"C:\a", PathStyle::Windows));
    assert!(is_absolute("C:/a", PathStyle::Windows));
    assert!(is_absolute(r"\a", PathStyle::Windows));
    assert!(!is_absolute("C:a", PathStyle::Windows));
    assert!(!is_absolute("CD:/a", PathStyle::Windows));
    assert!(!is_absolute("1:/a", PathStyle::Windows));
    assert!(!is_absolute("", PathStyle::Windows));
}

#[test]
fn strip_suffix_util_cases() {
    assert_eq!(
        strip_path_suffix(Path::new("/a/b/c"), Path::new("c")),
        Some(Path::new("/a/b"))
    );
    assert_eq!(
        strip_path_suffix(Path::new("/a/b/c"), Path::new("b/c")),
        Some(Path::new("/a"))
    );
    assert_eq!(
        strip_path_suffix(Path::new("/a/b/c"), Path::new("a/b/c")),
        Some(Path::new(""))
    );
    assert_eq!(
        strip_path_suffix(Path::new("/a/b/c"), Path::new("/b/c")),
        None
    );
    assert_eq!(
        strip_path_suffix(Path::new("/a/bc"), Path::new("bc")),
        Some(Path::new("/a"))
    );
    assert_eq!(strip_path_suffix(Path::new("/a/bc"), Path::new("c")), None);
    assert_eq!(strip_path_suffix(Path::new("abc"), Path::new("bc")), None);
    assert_eq!(
        strip_path_suffix(Path::new("c"), Path::new("c")),
        Some(Path::new(""))
    );
    assert!(path_ends_with(Path::new("/a/b/c"), Path::new("b/c")));
    assert!(!path_ends_with(Path::new("/a/b/c"), Path::new("x/c")));
    assert!(path_ends_with(Path::new("/a"), Path::new("/a")));
}

#[test]
fn component_case_matching() {
    assert!(component_matches_ignore_ascii_case(
        OsStr::new(".ZED"),
        ".zed"
    ));
    assert!(component_matches_ignore_ascii_case(
        OsStr::new("target"),
        "TARGET"
    ));
    assert!(!component_matches_ignore_ascii_case(
        OsStr::new("target"),
        "targ"
    ));
    assert!(!component_matches_ignore_ascii_case(
        OsStr::new("über"),
        "ÜBER"
    ));
    assert!(component_matches_ignore_ascii_case(OsStr::new(""), ""));
}

#[test]
fn sanitized_path_non_windows_identity() {
    let path = SanitizedPath::new(Path::new("/a/b/c"));
    assert_eq!(path.as_path(), Path::new("/a/b/c"));
    assert_eq!(path.to_str(), Some("/a/b/c"));
    assert_eq!(path.to_path_buf(), PathBuf::from("/a/b/c"));
    assert_eq!(path.to_string(), "/a/b/c");
    assert_eq!(format!("{path:?}"), "\"/a/b/c\"");
    assert_eq!(path.file_name(), Some(OsStr::new("c")));
    assert_eq!(path.extension(), None);
    assert_eq!(path.join("d"), PathBuf::from("/a/b/c/d"));
    assert_eq!(path.parent().unwrap().as_path(), Path::new("/a/b"));
    assert!(path.starts_with(SanitizedPath::new(Path::new("/a"))));
    assert!(!path.starts_with(SanitizedPath::new(Path::new("/b"))));
    assert_eq!(
        path.strip_prefix(SanitizedPath::new(Path::new("/a"))),
        Ok(Path::new("b/c"))
    );
}

#[test]
fn sanitized_path_unchecked_and_conversions() {
    let path = SanitizedPath::unchecked_new(Path::new("/x/y.txt"));
    assert_eq!(path.extension(), Some(OsStr::new("txt")));
    let owned: PathBuf = path.into();
    assert_eq!(owned, PathBuf::from("/x/y.txt"));
    let arc: Arc<SanitizedPath> = path.into();
    assert_eq!(arc.as_path(), Path::new("/x/y.txt"));
    let new_arc = SanitizedPath::new_arc(Path::new("/z"));
    assert_eq!(new_arc.as_path(), Path::new("/z"));
    let cast: Arc<Path> = SanitizedPath::cast_arc(arc);
    assert_eq!(&*cast, Path::new("/x/y.txt"));
    let from_arc = SanitizedPath::from_arc(cast);
    let cast_ref: &Arc<Path> = SanitizedPath::cast_arc_ref(&from_arc);
    assert_eq!(&**cast_ref, Path::new("/x/y.txt"));
    assert_eq!(
        SanitizedPath::new(Path::new("/a/b")),
        SanitizedPath::new(Path::new("/a/b"))
    );
}

#[test]
fn remote_path_buf_roundtrip() {
    let path = RemotePathBuf::new(String::from("/a/b"), PathStyle::Unix);
    assert_eq!(path.path_style(), PathStyle::Unix);
    assert_eq!(path.to_string(), "/a/b");
    assert_eq!(path.to_proto(), "/a/b");
    let from_str = RemotePathBuf::from_str(r"C:\a", PathStyle::Windows);
    assert_eq!(from_str.path_style(), PathStyle::Windows);
    assert_eq!(from_str.clone().to_proto(), r"C:\a");
    assert_eq!(format!("{from_str}"), r"C:\a");
}

parse_case!(parse_plain, "test_file", "test_file", None, None);
parse_case!(
    parse_extension_only,
    "test_file.rs",
    "test_file.rs",
    None,
    None
);
parse_case!(parse_row, "test_file.rs:1", "test_file.rs", Some(1), None);
parse_case!(
    parse_row_col,
    "test_file.rs:1:2",
    "test_file.rs",
    Some(1),
    Some(2)
);
parse_case!(
    parse_zero_row,
    "test_file.rs:0",
    "test_file.rs",
    Some(0),
    None
);
parse_case!(
    parse_zero_row_col,
    "test_file.rs:0:0",
    "test_file.rs",
    Some(0),
    Some(0)
);
parse_case!(
    parse_large_row_col,
    "test_file.rs:22:5",
    "test_file.rs",
    Some(22),
    Some(5)
);
parse_case!(
    parse_trailing_colon,
    "test_file.rs:",
    "test_file.rs",
    None,
    None
);
parse_case!(
    parse_row_trailing_colon,
    "test_file.rs:1:",
    "test_file.rs",
    Some(1),
    None
);
parse_case!(
    parse_row_col_trailing_colon,
    "test_file:10:1:",
    "test_file",
    Some(10),
    Some(1)
);
parse_case!(
    parse_double_colon_row,
    "test_file.rs::1",
    "test_file.rs",
    Some(1),
    None
);
parse_case!(
    parse_row_double_colon,
    "test_file.rs:1::",
    "test_file.rs",
    Some(1),
    None
);
parse_case!(
    parse_double_colon_row_col,
    "test_file.rs::1:2",
    "test_file.rs",
    Some(1),
    Some(2)
);
parse_case!(
    parse_row_double_colon_col,
    "test_file.rs:1::2",
    "test_file.rs:1",
    Some(2),
    None
);
parse_case!(
    parse_three_items,
    "test_file.rs:1:2:3",
    "test_file.rs:1",
    Some(2),
    Some(3)
);
parse_case!(
    parse_alpha_suffix,
    "test_file.rs:a",
    "test_file.rs:a",
    None,
    None
);
parse_case!(
    parse_alpha_colons,
    "test_file.rs:a:b",
    "test_file.rs:a:b",
    None,
    None
);
parse_case!(parse_short_plain, "te", "te", None, None);
parse_case!(parse_short_row, "te:22", "te", Some(22), None);
parse_case!(parse_short_row_col, "te:22:5", "te", Some(22), Some(5));
parse_case!(parse_paren_row, "test.c(22)", "test.c", Some(22), None);
parse_case!(
    parse_paren_row_col_comma,
    "test.c(22,5)",
    "test.c",
    Some(22),
    Some(5)
);
parse_case!(
    parse_paren_row_col_colon,
    "test.c(22:5)",
    "test.c",
    Some(22),
    Some(5)
);
parse_case!(
    parse_paren_row_trailing_colon,
    "test.c(22):",
    "test.c",
    Some(22),
    None
);
parse_case!(parse_paren_zero, "file(0)", "file", Some(0), None);
parse_case!(parse_paren_colon_col, "a(1:2)", "a", Some(1), Some(2));
parse_case!(
    parse_dir_row,
    "dir/file.rs:123:7",
    "dir/file.rs",
    Some(123),
    Some(7)
);
parse_case!(
    parse_dir_paren_row,
    "dir/test.c(22)",
    "dir/test.c",
    Some(22),
    None
);
parse_case!(
    parse_dir_paren_row_col,
    "dir/test.c(22,5)",
    "dir/test.c",
    Some(22),
    Some(5)
);
parse_case!(
    parse_folder_space_paren,
    "/root/Test (3)",
    "/root/Test ",
    Some(3),
    None
);
parse_case!(
    parse_paren_in_middle,
    "main (1).log",
    "main (1).log",
    None,
    None
);
parse_case!(
    parse_range_paren,
    "Types.hs:(617,9)-(670,28):",
    "Types.hs",
    Some(617),
    Some(9)
);
parse_case!(parse_in_suffix, "foo/bar:34:in", "foo/bar", Some(34), None);
parse_case!(
    parse_triple_colon,
    "foo/bar.rs:1902:::15:",
    "foo/bar.rs:1902",
    Some(15),
    None
);
parse_case!(
    parse_full_path,
    "crates/file_finder/src/file_finder.rs:1902:13:",
    "crates/file_finder/src/file_finder.rs",
    Some(1902),
    Some(13)
);
parse_case!(
    parse_colon_in_stem,
    "crate/utils/src/test:today.log:34",
    "crate/utils/src/test:today.log",
    Some(34),
    None
);
parse_case!(
    parse_paren_path,
    "/testing/out/src/file_finder.odin(7:15)",
    "/testing/out/src/file_finder.odin",
    Some(7),
    Some(15)
);
parse_case!(
    parse_dir_no_ext,
    "tests/test:3",
    "tests/test",
    Some(3),
    None
);
parse_case!(
    parse_nested_same_name,
    "src/main/main:10:4",
    "src/main/main",
    Some(10),
    Some(4)
);
parse_case!(
    parse_paren_nested,
    "lib/lib(7,2)",
    "lib/lib",
    Some(7),
    Some(2)
);
parse_case!(
    parse_colon_filename_row,
    "a:bc:.zip:1",
    "a:bc:.zip",
    Some(1),
    None
);
parse_case!(
    parse_multi_dot,
    "one.second.zip:1",
    "one.second.zip",
    Some(1),
    None
);
parse_case!(
    parse_trim_whitespace,
    "  foo.rs:12  ",
    "foo.rs",
    Some(12),
    None
);
parse_case!(
    parse_more_than_three,
    "folder.with.dots/file.rs:9:8:7",
    "folder.with.dots/file.rs:9",
    Some(8),
    Some(7)
);

#[test]
fn path_with_position_from_path() {
    let p = PathWithPosition::from_path(PathBuf::from("/a/b.rs"));
    assert_eq!(p.path, PathBuf::from("/a/b.rs"));
    assert_eq!(p.row, None);
    assert_eq!(p.column, None);
}

#[test]
fn path_with_position_map_path_success() {
    let p = PathWithPosition {
        path: PathBuf::from("a.rs"),
        row: Some(3),
        column: Some(4),
    };
    let mapped = p
        .map_path(|path| Ok::<_, ()>(PathBuf::from("/root").join(path)))
        .unwrap();
    assert_eq!(mapped.path, PathBuf::from("/root/a.rs"));
    assert_eq!(mapped.row, Some(3));
    assert_eq!(mapped.column, Some(4));
}

#[test]
fn path_with_position_map_path_error() {
    let p = PathWithPosition {
        path: PathBuf::from("a.rs"),
        row: Some(3),
        column: None,
    };
    let result: Result<PathWithPosition, &str> = p.map_path(|_| Err("boom"));
    assert!(result.is_err());
}

#[test]
fn path_with_position_to_string_variants() {
    let renderer = |path: &PathBuf| path.display().to_string();
    let plain = PathWithPosition::from_path(PathBuf::from("a.rs"));
    assert_eq!(plain.to_string(&renderer), "a.rs");
    let row = PathWithPosition {
        path: PathBuf::from("a.rs"),
        row: Some(9),
        column: None,
    };
    assert_eq!(row.to_string(&renderer), "a.rs:9");
    let row_col = PathWithPosition {
        path: PathBuf::from("a.rs"),
        row: Some(9),
        column: Some(2),
    };
    assert_eq!(row_col.to_string(&renderer), "a.rs:9:2");
    let col_only = PathWithPosition {
        path: PathBuf::from("a.rs"),
        row: None,
        column: Some(2),
    };
    assert_eq!(col_only.to_string(&renderer), "a.rs");
    assert_eq!(
        row_col.to_string(&|path| format!("file://{}", path.display())),
        "file://a.rs:9:2"
    );
}

#[test]
fn path_with_position_delimiter_constant() {
    assert_eq!(FILE_ROW_COLUMN_DELIMITER, ':');
}

#[test]
fn path_matcher_basic_matches() {
    let matcher = PathMatcher::new(["**/.git"], PathStyle::Unix).unwrap();
    assert!(!matcher.is_empty());
    assert!(matcher.is_match(rel_path("nested/.git")));
    assert!(!matcher.is_match(rel_path("nested/.gitignore")));
    assert_eq!(matcher.sources().count(), 1);
}

#[test]
fn path_matcher_target_glob() {
    let matcher = PathMatcher::new(["target/**"], PathStyle::Unix).unwrap();
    assert!(matcher.is_match(rel_path("target/debug/app")));
    assert!(!matcher.is_match(rel_path("src/target.rs")));
}

#[test]
fn path_matcher_extension_glob() {
    let matcher = PathMatcher::new(["*.rs"], PathStyle::Unix).unwrap();
    assert!(matcher.is_match(rel_path("main.rs")));
    assert!(matcher.is_match(rel_path("src/main.rs")));
    assert!(!matcher.is_match(rel_path("main.md")));
}

#[test]
fn path_matcher_multiple_extensions() {
    let matcher = PathMatcher::new(["*.rs", "*.md"], PathStyle::Unix).unwrap();
    assert_eq!(matcher.sources().count(), 2);
    assert!(matcher.is_match(rel_path("a.rs")));
    assert!(matcher.is_match(rel_path("a.md")));
    assert!(!matcher.is_match(rel_path("a.txt")));
}

#[test]
fn path_matcher_sources_prefix_and_suffix() {
    let matcher = PathMatcher::new(["src"], PathStyle::Unix).unwrap();
    assert!(matcher.is_match(rel_path("src/main.rs")));
    assert!(matcher.is_match(rel_path("nested/src")));
    assert!(!matcher.is_match(rel_path("srcs/main.rs")));
}

#[test]
fn path_matcher_trailing_dir_pattern() {
    let matcher = PathMatcher::new(["ignored/"], PathStyle::Unix).unwrap();
    assert!(matcher.is_match(rel_path("ignored/file.txt")));
    assert!(!matcher.is_match(rel_path("other/ignored.txt")));
}

#[test]
fn path_matcher_std_path_matching() {
    let matcher = PathMatcher::new(["src"], PathStyle::Unix).unwrap();
    assert!(matcher.is_match_std_path(Path::new("src/main.rs")));
    assert!(matcher.is_match_std_path(Path::new("nested/src")));
    assert!(!matcher.is_match_std_path(Path::new("srcs/main.rs")));
}

#[test]
fn path_matcher_default_is_empty_and_matches_nothing() {
    let matcher = PathMatcher::default();
    assert!(matcher.is_empty());
    assert_eq!(matcher.sources().count(), 0);
    assert!(!matcher.is_match(rel_path("a.rs")));
    assert!(!matcher.is_match_std_path(Path::new("a.rs")));
}

#[test]
fn path_matcher_invalid_glob_rejected() {
    assert!(PathMatcher::new(["[", "{"], PathStyle::Unix).is_err());
    assert!(PathMatcher::new(["valid", "["], PathStyle::Windows).is_err());
}

#[test]
fn path_matcher_lenient_records_errors() {
    for style in [PathStyle::Unix, PathStyle::Windows] {
        let mut errors = Vec::new();
        let matcher = PathMatcher::new_lenient(["*.rs", "["], style, |error| {
            errors.push(error.glob().map(str::to_string));
        });
        assert_eq!(errors, vec![Some(String::from("["))]);
        assert_eq!(matcher.sources().count(), 1);
    }
}

#[test]
fn path_matcher_lenient_all_invalid_matches_nothing() {
    let mut errors = 0;
    let matcher = PathMatcher::new_lenient(["[", "{"], PathStyle::Unix, |_| errors += 1);
    assert_eq!(errors, 2);
    assert!(matcher.is_empty());
    assert!(!matcher.is_match(rel_path("a.rs")));
}

#[test]
fn path_matcher_equality_and_clone() {
    let a = PathMatcher::new(["*.rs", "*.md"], PathStyle::Unix).unwrap();
    let b = PathMatcher::new(["*.rs", "*.md"], PathStyle::Unix).unwrap();
    let c = PathMatcher::new(["*.md", "*.rs"], PathStyle::Unix).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(
        a.clone().sources().collect::<Vec<_>>(),
        a.sources().collect::<Vec<_>>()
    );
    assert!(format!("{a:?}").contains("PathMatcher"));
}

sort_test!(nsort_a_b, "a", "b", Ordering::Less);
sort_test!(nsort_b_a, "b", "a", Ordering::Greater);
sort_test!(nsort_equal, "a", "a", Ordering::Equal);
sort_test!(nsort_lower_upper, "a", "A", Ordering::Less);
sort_test!(nsort_upper_lower, "A", "a", Ordering::Greater);
sort_test!(nsort_numeric, "2", "10", Ordering::Less);
sort_test!(nsort_numeric_reverse, "10", "2", Ordering::Greater);
sort_test!(nsort_leading_zero, "02", "2", Ordering::Greater);
sort_test!(nsort_leading_zero_less, "2", "02", Ordering::Less);
sort_test!(nsort_leading_zeros_numeric, "002", "10", Ordering::Less);
sort_test!(nsort_mid_number, "a2", "a10", Ordering::Less);
sort_test!(nsort_mid_number_zero, "a01", "a1", Ordering::Greater);
sort_test!(nsort_dash_number, "file-10", "file-2", Ordering::Greater);
sort_test!(nsort_dots, "v1.2", "v1.10", Ordering::Less);
sort_test!(nsort_dots_reverse, "v1.10", "v1.2", Ordering::Greater);
sort_test!(nsort_two_numbers, "a1b2", "a1b10", Ordering::Less);
sort_test!(nsort_numeric_segments, "x9y", "x10y", Ordering::Less);
sort_test!(nsort_empty_less, "", "a", Ordering::Less);
sort_test!(nsort_empty_greater, "a", "", Ordering::Greater);
sort_test!(nsort_empty_equal, "", "", Ordering::Equal);
sort_test!(nsort_space_less, " ", "  ", Ordering::Less);
sort_test!(nsort_prefix_shorter, "a", "a0", Ordering::Less);
sort_test!(nsort_prefix_longer, "a0", "a", Ordering::Greater);
sort_test!(nsort_lower_number_preferred, "a1", "A1", Ordering::Less);
sort_test!(nsort_upper_number_later, "A1", "a1", Ordering::Greater);
sort_test!(nsort_case_fold_alpha, "Z", "a", Ordering::Greater);
sort_test!(nsort_case_fold_alpha2, "a", "B", Ordering::Less);
sort_test!(nsort_special_underscore, "a_1", "a_2", Ordering::Less);
sort_test!(nsort_special_dot, "a.1", "a.2", Ordering::Less);
sort_test!(nsort_unicode_numbers, "文2", "文10", Ordering::Less);

#[test]
fn natural_sort_is_total_order_for_samples() {
    let mut samples = vec![
        "",
        "a",
        "A",
        "01",
        "1",
        "2",
        "10",
        "file1.txt",
        "file2.txt",
        "file10.txt",
        "a/b",
    ];
    samples.sort_by(|a, b| natural_sort(a, b));
    assert_eq!(samples[0], "");
    assert!(
        samples
            .windows(2)
            .all(|pair| natural_sort(pair[0], pair[1]) != Ordering::Greater)
    );
}

#[test]
fn compare_rel_paths_default_directories_first() {
    let dir = (rel_path("a"), false);
    let file = (rel_path("a"), true);
    assert_eq!(compare_rel_paths(dir, file), Ordering::Less);
    assert_eq!(compare_rel_paths(file, dir), Ordering::Greater);
    let dir_b = (rel_path("b"), false);
    assert_eq!(compare_rel_paths(dir_b, file), Ordering::Less);
}

#[test]
fn compare_rel_paths_ordering_by_name() {
    assert_eq!(
        compare_rel_paths((rel_path("a"), false), (rel_path("b"), false)),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths((rel_path("dir2"), false), (rel_path("dir10"), false)),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths((rel_path("a/b"), true), (rel_path("a/c"), true)),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths((rel_path("a"), false), (rel_path("a/b"), true)),
        Ordering::Less
    );
}

#[test]
fn compare_rel_paths_extensions() {
    assert_eq!(
        compare_rel_paths_by(
            (rel_path("file.md"), true),
            (rel_path("file.rs"), true),
            SortMode::DirectoriesFirst,
            SortOrder::Default
        ),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths_by(
            (rel_path("file.rs"), true),
            (rel_path("file.md"), true),
            SortMode::Mixed,
            SortOrder::Default
        ),
        Ordering::Greater
    );
}

#[test]
fn compare_rel_paths_modes_reverse_dir_file() {
    let dir = (rel_path("zdir"), false);
    let file = (rel_path("afile"), true);
    assert_eq!(
        compare_rel_paths_by(dir, file, SortMode::FilesFirst, SortOrder::Default),
        Ordering::Greater
    );
    assert_eq!(
        compare_rel_paths_by(file, dir, SortMode::FilesFirst, SortOrder::Default),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths_by(file, dir, SortMode::Mixed, SortOrder::Default),
        Ordering::Less
    );
}

#[test]
fn compare_rel_paths_order_case_groups() {
    let upper_a = (rel_path("A"), false);
    let lower_a = (rel_path("a"), false);
    assert_eq!(
        compare_rel_paths_by(upper_a, lower_a, SortMode::Mixed, SortOrder::Upper),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths_by(lower_a, upper_a, SortMode::Mixed, SortOrder::Lower),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths_by(lower_a, upper_a, SortMode::Mixed, SortOrder::Default),
        Ordering::Less
    );
    assert_eq!(
        compare_rel_paths_by(upper_a, lower_a, SortMode::Mixed, SortOrder::Unicode),
        Ordering::Less
    );
}

#[test]
fn compare_rel_paths_dotfiles_first() {
    for order in [
        SortOrder::Default,
        SortOrder::Upper,
        SortOrder::Lower,
        SortOrder::Unicode,
    ] {
        assert_eq!(
            compare_rel_paths_by(
                (rel_path(".hidden"), false),
                (rel_path("Alpha"), false),
                SortMode::Mixed,
                order
            ),
            Ordering::Less
        );
    }
}

#[test]
fn compare_paths_cases() {
    let cmp = |a: &str, a_file, b: &str, b_file| {
        compare_paths((Path::new(a), a_file), (Path::new(b), b_file))
    };
    assert_eq!(cmp("a", true, "b", true), Ordering::Less);
    assert_eq!(cmp("a", true, "a", false), Ordering::Greater);
    assert_eq!(cmp("b", false, "a", true), Ordering::Less);
    assert_eq!(cmp("a.md", true, "a.rs", true), Ordering::Less);
    assert_eq!(cmp("file2", true, "file10", true), Ordering::Less);
    assert_eq!(cmp("dir02", false, "dir2", false), Ordering::Greater);
    assert_eq!(cmp(".hidden", true, "visible", true), Ordering::Less);
    assert_eq!(cmp("a", true, "A", true), Ordering::Less);
    assert_eq!(cmp("a/x", true, "a/y", true), Ordering::Less);
    assert_eq!(cmp("a", true, "a/b", true), Ordering::Greater);
    assert_eq!(cmp("/", false, "/a", true), Ordering::Less);
}

#[test]
fn path_ext_compact_replaces_home() {
    let under_home = paths::home_dir().join("projects/demo.rs");
    let compacted = under_home.compact();
    if cfg!(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "macos"
    )) {
        assert_eq!(compacted, PathBuf::from("~/projects/demo.rs"));
    } else {
        assert_eq!(compacted, under_home);
    }
    assert_eq!(
        Path::new("/definitely/not/home/demo.rs").compact(),
        PathBuf::from("/definitely/not/home/demo.rs")
    );
}

#[test]
fn path_ext_hidden_and_extension_names() {
    assert_eq!(
        Path::new("/a/.bashrc").extension_or_hidden_file_name(),
        Some("bashrc")
    );
    assert_eq!(
        Path::new("/a/.env.local").extension_or_hidden_file_name(),
        Some("env.local")
    );
    assert_eq!(
        Path::new("/a/file.rs").extension_or_hidden_file_name(),
        Some("rs")
    );
    assert_eq!(
        Path::new("/a/Makefile").extension_or_hidden_file_name(),
        Some("Makefile")
    );
    assert_eq!(
        Path::new("/a/b/").extension_or_hidden_file_name(),
        Some("b")
    );
    assert_eq!(Path::new("").extension_or_hidden_file_name(), None);
    assert_eq!(
        Path::new("/a/a.b.c").extension_or_hidden_file_name(),
        Some("c")
    );
}

#[test]
fn path_ext_multiple_extensions() {
    assert_eq!(Path::new("file").multiple_extensions(), None);
    assert_eq!(Path::new("file.rs").multiple_extensions(), None);
    assert_eq!(
        Path::new("file.tar.gz").multiple_extensions(),
        Some(String::from("tar.gz"))
    );
    assert_eq!(
        Path::new("a/b/component.stories.tsx").multiple_extensions(),
        Some(String::from("stories.tsx"))
    );
    assert_eq!(
        Path::new("a.b.c.d").multiple_extensions(),
        Some(String::from("b.c.d"))
    );
    assert_eq!(Path::new("dir/").multiple_extensions(), None);
}

#[test]
fn path_ext_try_shell_safe_quotes() {
    let quoted = Path::new("/tmp/hello world")
        .try_shell_safe(ShellKind::Posix)
        .unwrap();
    assert_eq!(
        shlex::split(&quoted),
        Some(vec![String::from("/tmp/hello world")])
    );
    assert_eq!(
        Path::new("/tmp/simple")
            .try_shell_safe(ShellKind::Posix)
            .unwrap(),
        "/tmp/simple"
    );
    let ps = Path::new("/tmp/hello world")
        .try_shell_safe(ShellKind::PowerShell)
        .unwrap();
    assert_eq!(ps, "'/tmp/hello world'");
}

#[cfg(unix)]
#[test]
fn path_ext_try_from_bytes() {
    use std::os::unix::ffi::OsStrExt;
    assert_eq!(
        <PathBuf as crate::paths::PathExt>::try_from_bytes(b"/a/b").unwrap(),
        PathBuf::from("/a/b")
    );
    assert_eq!(
        <PathBuf as crate::paths::PathExt>::try_from_bytes(b"/a/\xff").unwrap(),
        PathBuf::from(std::ffi::OsStr::from_bytes(b"/a/\xff"))
    );
}

trunc_test!(trunc_zero, "hello", 0, "");
trunc_test!(trunc_one, "hello", 1, "h");
trunc_test!(trunc_mid, "world", 3, "wor");
trunc_test!(trunc_exact, "hello", 5, "hello");
trunc_test!(trunc_beyond, "hello", 10, "hello");
trunc_test!(trunc_empty, "", 3, "");
trunc_test!(trunc_unicode, "héllo", 2, "hé");
trunc_test!(trunc_emoji, "a🦀b", 2, "a🦀");
trunc_test!(trunc_unicode_zero, "héllo", 0, "");

#[test]
fn trailoff_cases() {
    assert_eq!(truncate_and_trailoff("", 5), "");
    assert_eq!(truncate_and_trailoff("abc", 5), "abc");
    assert_eq!(truncate_and_trailoff("abcde", 5), "abcde");
    assert_eq!(truncate_and_trailoff("abcdef", 5), "abcde…");
    assert_eq!(truncate_and_trailoff("abcdefghij", 7), "abcdefg…");
    assert_eq!(truncate_and_trailoff("èèèèèè", 5), "èèèèè…");
    assert_eq!(truncate_and_trailoff("🚀🚀🚀", 6), "🚀🚀🚀");
}

#[test]
fn remove_front_cases() {
    assert_eq!(truncate_and_remove_front("", 5), "");
    assert_eq!(truncate_and_remove_front("abc", 5), "abc");
    assert_eq!(truncate_and_remove_front("abcde", 5), "abcde");
    assert_eq!(truncate_and_remove_front("abcdef", 5), "…bcdef");
    assert_eq!(truncate_and_remove_front("abcdefghij", 5), "…fghij");
    assert_eq!(truncate_and_remove_front("èèèèèè", 5), "…èèèèè");
}

#[test]
fn lines_trailoff_cases() {
    let text = "a\nb\nc";
    assert_eq!(truncate_lines_and_trailoff(text, 2), "a\n…");
    assert_eq!(truncate_lines_and_trailoff(text, 3), "a\nb\n…");
    assert_eq!(truncate_lines_and_trailoff(text, 4), "a\nb\nc");
    assert_eq!(truncate_lines_and_trailoff("", 2), "");
    assert_eq!(truncate_lines_and_trailoff("one", 2), "one");
    assert_eq!(truncate_lines_and_trailoff("one\ntwo", 2), "one\n…");
}

bytes_limit_test!(byte_limit_short, "abc", 10, "abc");
bytes_limit_test!(byte_limit_exact_excluded, "abcdef", 6, "abcde");
bytes_limit_test!(byte_limit_mid, "abcdef", 4, "abc");
bytes_limit_test!(byte_limit_one, "abc", 1, "");
bytes_limit_test!(byte_limit_zero, "abc", 0, "");
bytes_limit_test!(byte_limit_unicode_boundary, "aébc", 3, "a");
bytes_limit_test!(byte_limit_unicode_three, "aébc", 4, "aé");
bytes_limit_test!(byte_limit_empty, "", 5, "");

lines_limit_test!(lines_limit_short, "abc", 10, "abc");
lines_limit_test!(lines_limit_first_newline, "abc\ndef\nghi", 5, "abc\n");
lines_limit_test!(lines_limit_exact_newline, "abc\ndef", 4, "abc\n");
lines_limit_test!(lines_limit_before_newline, "abc\ndef", 3, "ab");
lines_limit_test!(lines_limit_multiple, "a\nb\nc\nd", 6, "a\nb\nc\n");
lines_limit_test!(lines_limit_zero, "abc", 0, "");
lines_limit_test!(lines_limit_unicode, "aé\nb", 4, "aé\n");

split_range_test!(split_ranges_no_match, "hello", |c: char| c == ' ', [0..5 => "hello"]);
split_range_test!(split_ranges_match, "a b", |c: char| c == ' ', [0..1 => "a", 2..3 => "b"]);
split_range_test!(split_ranges_leading, " a", |c: char| c == ' ', [1..2 => "a"]);
split_range_test!(split_ranges_trailing, "a ", |c: char| c == ' ', [0..1 => "a"]);
split_range_test!(split_ranges_consecutive, "a  b", |c: char| c == ' ', [0..1 => "a", 3..4 => "b"]);
split_range_test!(split_ranges_only_delims, "   ", |c: char| c == ' ', []);
split_range_test!(split_ranges_empty, "", |c: char| c == ' ', []);
split_range_test!(split_ranges_unicode, "aé b", |c: char| c == ' ', [0..3 => "aé", 4..5 => "b"]);
split_range_test!(split_ranges_newline, "ab\ncd\nef", |c: char| c == '\n', [0..2 => "ab", 3..5 => "cd", 6..8 => "ef"]);
split_range_test!(split_ranges_multi_delim, "a,b;c", |c: char| c == ',' || c == ';', [0..1 => "a", 2..3 => "b", 4..5 => "c"]);
split_range_test!(split_ranges_emoji_delim, "a🦀b", |c: char| c == '🦀', [0..1 => "a", 5..6 => "b"]);

#[test]
fn parse_os_release_cases() {
    assert_eq!(
        parse_os_release("NAME=Ubuntu\nID=ubuntu\nVERSION_ID=\"24.04\"\n"),
        Some(String::from("ubuntu 24.04"))
    );
    assert_eq!(parse_os_release("ID=arch\n"), Some(String::from("arch")));
    assert_eq!(parse_os_release("VERSION_ID=1\n"), None);
    assert_eq!(parse_os_release(""), None);
    assert_eq!(
        parse_os_release("ID=\"fedora\"\nVERSION_ID=41\n"),
        Some(String::from("fedora 41"))
    );
    assert_eq!(
        parse_os_release("ID=first\nID=second\n"),
        Some(String::from("second"))
    );
    assert_eq!(parse_os_release("ID=\n"), Some(String::from("")));
    assert_eq!(parse_os_release("ID=a=b\n"), Some(String::from("a=b")));
}

#[test]
fn extend_sorted_cases() {
    let mut vec = vec![1, 3, 5];
    extend_sorted(&mut vec, [2, 4, 6], 10, |a, b| a.cmp(b));
    assert_eq!(vec, vec![1, 2, 3, 4, 5, 6]);
    let mut vec = vec![1, 3, 5];
    extend_sorted(&mut vec, [2, 4], 3, |a, b| a.cmp(b));
    assert_eq!(vec, vec![1, 2, 3]);
    let mut vec = vec![1, 2];
    extend_sorted(&mut vec, [2, 3, 3], 4, |a, b| a.cmp(b));
    assert_eq!(vec, vec![1, 2, 3]);
    let mut vec: Vec<i32> = vec![];
    extend_sorted(&mut vec, [5, 1], 0, |a, b| a.cmp(b));
    assert!(vec.is_empty());
    let mut vec = vec![10];
    extend_sorted(&mut vec, [20, 30], 2, |a, b| a.cmp(b));
    assert_eq!(vec, vec![10, 20]);
    let mut vec = vec![10];
    extend_sorted(&mut vec, [5], 2, |a, b| a.cmp(b));
    assert_eq!(vec, vec![5, 10]);
}

#[test]
fn merge_json_scalar_and_object() {
    let mut target = json!({"a": 1});
    merge_json_value_into(json!({"a": 2}), &mut target);
    assert_eq!(target, json!({"a": 2}));
    let mut target = json!({"a": {"x": 1, "y": 2}});
    merge_json_value_into(json!({"a": {"y": 3, "z": 4}}), &mut target);
    assert_eq!(target, json!({"a": {"x": 1, "y": 3, "z": 4}}));
}

#[test]
fn merge_json_arrays_replaced_wholesale() {
    let mut target = json!({"list": [1, 2, 3]});
    merge_json_value_into(json!({"list": [4]}), &mut target);
    assert_eq!(target, json!({"list": [4]}));
}

#[test]
fn merge_json_type_changes() {
    let mut target = json!({"x": [1, 2], "y": {"a": 1}});
    merge_json_value_into(json!({"x": {"b": 2}, "y": 5}), &mut target);
    assert_eq!(target, json!({"x": {"b": 2}, "y": 5}));
    let mut target = json!(1);
    merge_json_value_into(json!({"a": 2}), &mut target);
    assert_eq!(target, json!({"a": 2}));
    let mut target = json!({"a": 2});
    merge_json_value_into(json!(1), &mut target);
    assert_eq!(target, json!(1));
}

#[test]
fn merge_json_adds_keys_and_handles_null() {
    let mut target = json!({"a": 1});
    merge_json_value_into(json!({"b": null}), &mut target);
    assert_eq!(target, json!({"a": 1, "b": null}));
    let mut target = json!({"a": null});
    merge_json_value_into(json!({"a": {"b": 1}}), &mut target);
    assert_eq!(target, json!({"a": {"b": 1}}));
    let mut target = json!({"a": {"b": 1}});
    merge_json_value_into(json!({}), &mut target);
    assert_eq!(target, json!({"a": {"b": 1}}));
}

#[test]
fn union_json_arrays_deduplicates() {
    let mut target = json!({"a": [1, 2]});
    union_json_value_into(json!({"a": [2, 3, 1, 4]}), &mut target);
    assert_eq!(target, json!({"a": [1, 2, 3, 4]}));
}

#[test]
fn union_json_objects_and_scalars() {
    let mut target = json!({"a": {"x": 1}, "b": 1});
    union_json_value_into(json!({"a": {"y": 2}, "b": 3, "c": 4}), &mut target);
    assert_eq!(target, json!({"a": {"x": 1, "y": 2}, "b": 3, "c": 4}));
    let mut target = json!({"a": {"x": [{"k": 1}]}});
    union_json_value_into(json!({"a": {"x": [{"k": 1}, {"k": 2}]}}), &mut target);
    assert_eq!(target, json!({"a": {"x": [{"k": 1}, {"k": 2}]}}));
}

#[test]
fn union_json_replaces_non_array_collisions() {
    let mut target = json!({"a": "old", "b": [1]});
    union_json_value_into(json!({"a": [1, 2], "b": 7}), &mut target);
    assert_eq!(target, json!({"a": [1, 2], "b": 7}));
}

#[test]
fn merge_non_null_skips_missing_nulls() {
    let mut target = json!({"a": 1});
    merge_non_null_json_value_into(json!({"b": null, "c": 2}), &mut target);
    assert_eq!(target, json!({"a": 1, "c": 2}));
}

#[test]
fn merge_non_null_preserves_existing_null() {
    let mut target = json!({"a": null, "nested": {"x": 1}});
    merge_non_null_json_value_into(
        json!({"a": null, "nested": {"x": null, "y": 2}}),
        &mut target,
    );
    assert_eq!(target, json!({"a": null, "nested": {"x": 1, "y": 2}}));
}

#[test]
fn merge_non_null_replaces_scalars_and_objects() {
    let mut target = json!(5);
    merge_non_null_json_value_into(json!({"a": 1}), &mut target);
    assert_eq!(target, json!({"a": 1}));
    let mut target = json!({"a": 1});
    merge_non_null_json_value_into(json!(7), &mut target);
    assert_eq!(target, json!(7));
    let mut target = json!({"a": 1});
    merge_non_null_json_value_into(json!(null), &mut target);
    assert_eq!(target, json!({"a": 1}));
    let mut target = json!({"a": 1});
    merge_non_null_json_value_into(json!({"a": 2, "b": null}), &mut target);
    assert_eq!(target, json!({"a": 2}));
}

#[test]
fn range_ext_range_helpers() {
    #[allow(clippy::reversed_empty_ranges)]
    let sorted_reversed = RangeExt::sorted(&(5..2));
    assert_eq!(sorted_reversed, 2..5);
    assert_eq!(RangeExt::sorted(&(2..5)), 2..5);
    assert_eq!(RangeExt::to_inclusive(&(2..5)), 2..=5);
    assert!((0..5).overlaps(&(3..8)));
    assert!(!(0..5).overlaps(&(5..8)));
    assert!(!(2..2).overlaps(&(2..2)));
    assert!((0..5).contains_inclusive(&(0..5)));
    assert!((0..5).contains_inclusive(&(1..4)));
    assert!(!(0..5).contains_inclusive(&(0..6)));
    assert!(!(1..5).contains_inclusive(&(0..5)));
}

#[test]
fn range_ext_inclusive_helpers() {
    #[allow(clippy::reversed_empty_ranges)]
    let sorted_reversed = RangeExt::sorted(&(5..=2));
    assert_eq!(sorted_reversed, 2..=5);
    assert_eq!(RangeExt::to_inclusive(&(2..=5)), 2..=5);
    assert!((0..=5).overlaps(&(3..8)));
    assert!(!(0..=5).overlaps(&(6..8)));
    assert!((0..=5).contains_inclusive(&(0..5)));
    assert!((0..=5).contains_inclusive(&(2..5)));
    assert!(!(0..=5).contains_inclusive(&(0..6)));
    assert!(!(1..=5).contains_inclusive(&(0..5)));
}

#[test]
fn numeric_prefix_parsing() {
    assert_eq!(
        NumericPrefixWithSuffix::from_numeric_prefixed_str("12ab"),
        NumericPrefixWithSuffix(Some(12), "ab")
    );
    assert_eq!(
        NumericPrefixWithSuffix::from_numeric_prefixed_str("abc"),
        NumericPrefixWithSuffix(None, "abc")
    );
    assert_eq!(
        NumericPrefixWithSuffix::from_numeric_prefixed_str("001"),
        NumericPrefixWithSuffix(Some(1), "")
    );
    let huge = "999999999999999999999999999999999999999";
    assert_eq!(
        NumericPrefixWithSuffix::from_numeric_prefixed_str(huge),
        NumericPrefixWithSuffix(None, "")
    );
}

#[test]
fn numeric_prefix_ordering() {
    let make = |s: &'static str| NumericPrefixWithSuffix::from_numeric_prefixed_str(s);
    assert!(make("2") < make("10"));
    assert!(make("1-abc") < make("2"));
    assert!(make("1") < make("aaa"));
    assert!(make("a") < make("A"));
    assert!(make("1a") < make("1A"));
    assert!(make("10") < make("10a"));
    assert_eq!(make("5x"), make("5x"));
    assert!(make("1a") < make("2a"));
}

#[test]
fn emoji_word_detection() {
    assert!(word_consists_of_emojis("👋"));
    assert!(word_consists_of_emojis("👋🥒"));
    assert!(word_consists_of_emojis("👨‍👩‍👧‍👧"));
    assert!(word_consists_of_emojis(""));
    assert!(!word_consists_of_emojis("!"));
    assert!(!word_consists_of_emojis("👋!"));
    assert!(!word_consists_of_emojis("!👋"));
    assert!(!word_consists_of_emojis("👋 "));
    assert!(!word_consists_of_emojis(" 👋"));
    assert!(!word_consists_of_emojis("Test"));
    assert!(!word_consists_of_emojis("a👋"));
}

#[test]
fn connection_result_errors_and_values() {
    assert_eq!(
        ConnectionResult::<u32>::Timeout
            .into_response()
            .unwrap_err()
            .to_string(),
        "Request timed out"
    );
    assert_eq!(
        ConnectionResult::<u32>::ConnectionReset
            .into_response()
            .unwrap_err()
            .to_string(),
        "Server reset the connection"
    );
    assert_eq!(
        ConnectionResult::Result(Ok(7u32)).into_response().unwrap(),
        7
    );
    let err: anyhow::Result<u32> = Err(anyhow::anyhow!("bad"));
    assert_eq!(
        ConnectionResult::from(err)
            .into_response()
            .unwrap_err()
            .to_string(),
        "bad"
    );
    let ok: anyhow::Result<u32> = Ok(9);
    let converted: ConnectionResult<u32> = ok.into();
    assert_eq!(converted.into_response().unwrap(), 9);
    assert_eq!(default::<Vec<u8>>(), Vec::<u8>::new());
}

shell_new_test!(shell_new_bash, "bash", false, ShellKind::Posix);
shell_new_test!(shell_new_bash_path, "/bin/bash", false, ShellKind::Posix);
shell_new_test!(shell_new_zsh, "zsh", false, ShellKind::Posix);
shell_new_test!(shell_new_sh, "sh", false, ShellKind::Posix);
shell_new_test!(shell_new_fish, "/usr/bin/fish", false, ShellKind::Fish);
shell_new_test!(shell_new_csh, "csh", false, ShellKind::Csh);
shell_new_test!(shell_new_tcsh, "tcsh", false, ShellKind::Tcsh);
shell_new_test!(shell_new_rc, "rc", false, ShellKind::Rc);
shell_new_test!(shell_new_nu, "nu", false, ShellKind::Nushell);
shell_new_test!(shell_new_pwsh, "pwsh", false, ShellKind::Pwsh);
shell_new_test!(
    shell_new_powershell,
    "powershell",
    false,
    ShellKind::PowerShell
);
shell_new_test!(shell_new_cmd, "cmd", false, ShellKind::Cmd);
shell_new_test!(shell_new_xonsh, "xonsh", false, ShellKind::Xonsh);
shell_new_test!(shell_new_elvish, "elvish", false, ShellKind::Elvish);
shell_new_test!(
    shell_new_unknown_unix,
    "weird-shell",
    false,
    ShellKind::Posix
);
shell_new_test!(
    shell_new_unknown_windows,
    "weird-shell",
    true,
    ShellKind::PowerShell
);
shell_new_test!(
    shell_new_bash_exe_windows,
    "bash.exe",
    true,
    ShellKind::Posix
);
shell_new_test!(shell_new_pwsh_exe, "pwsh.exe", false, ShellKind::Pwsh);

#[test]
fn shell_kind_display_matrix() {
    let cases = [
        (ShellKind::Posix, "sh"),
        (ShellKind::Csh, "csh"),
        (ShellKind::Tcsh, "tcsh"),
        (ShellKind::Fish, "fish"),
        (ShellKind::PowerShell, "powershell"),
        (ShellKind::Pwsh, "pwsh"),
        (ShellKind::Nushell, "nu"),
        (ShellKind::Cmd, "cmd"),
        (ShellKind::Rc, "rc"),
        (ShellKind::Xonsh, "xonsh"),
        (ShellKind::Elvish, "elvish"),
    ];
    for (kind, expected) in cases {
        assert_eq!(kind.to_string(), expected);
        assert!(kind.supports_posix_chaining());
    }
}

#[test]
fn shell_kind_prefixes_and_separators() {
    assert_eq!(ShellKind::PowerShell.command_prefix(), Some('&'));
    assert_eq!(ShellKind::Pwsh.command_prefix(), Some('&'));
    assert_eq!(ShellKind::Nushell.command_prefix(), Some('^'));
    assert_eq!(ShellKind::Posix.command_prefix(), None);
    assert_eq!(ShellKind::Cmd.sequential_commands_separator(), '&');
    assert_eq!(ShellKind::Posix.sequential_commands_separator(), ';');
    assert_eq!(ShellKind::Fish.sequential_commands_separator(), ';');
    assert_eq!(
        ShellKind::PowerShell.sequential_and_commands_separator(),
        ";"
    );
    assert_eq!(ShellKind::Nushell.sequential_and_commands_separator(), ";");
    assert_eq!(ShellKind::Elvish.sequential_and_commands_separator(), ";");
    assert_eq!(ShellKind::Posix.sequential_and_commands_separator(), "&&");
    assert_eq!(ShellKind::Cmd.sequential_and_commands_separator(), "&&");
    assert_eq!(ShellKind::Pwsh.sequential_and_commands_separator(), "&&");
}

#[test]
fn shell_kind_activate_and_clear() {
    assert_eq!(ShellKind::Cmd.activate_keyword(), "");
    assert_eq!(ShellKind::Nushell.activate_keyword(), "overlay use");
    assert_eq!(ShellKind::PowerShell.activate_keyword(), ".");
    assert_eq!(ShellKind::Pwsh.activate_keyword(), ".");
    assert_eq!(ShellKind::Posix.activate_keyword(), "source");
    assert_eq!(ShellKind::Fish.activate_keyword(), "source");
    assert_eq!(ShellKind::Cmd.clear_screen_command(), "cls");
    assert_eq!(ShellKind::Posix.clear_screen_command(), "clear");
    assert_eq!(ShellKind::PowerShell.clear_screen_command(), "clear");
    assert_eq!(ShellKind::Nushell.clear_screen_command(), "clear");
}

#[test]
fn shell_prepend_command_prefix_cases() {
    assert_eq!(
        ShellKind::PowerShell.prepend_command_prefix("echo"),
        "&echo"
    );
    assert_eq!(
        ShellKind::PowerShell.prepend_command_prefix("&echo"),
        "&echo"
    );
    assert_eq!(ShellKind::Nushell.prepend_command_prefix("ls"), "^ls");
    assert_eq!(ShellKind::Nushell.prepend_command_prefix("^ls"), "^ls");
    assert_eq!(ShellKind::Posix.prepend_command_prefix("ls"), "ls");
    assert!(matches!(
        ShellKind::Posix.prepend_command_prefix("ls"),
        Cow::Borrowed("ls")
    ));
}

args_test!(
    args_posix_interactive,
    ShellKind::Posix,
    true,
    "echo",
    vec!["-i", "-c", "echo"]
);
args_test!(
    args_posix_noninteractive,
    ShellKind::Posix,
    false,
    "echo",
    vec!["-c", "echo"]
);
args_test!(
    args_fish_interactive,
    ShellKind::Fish,
    true,
    "echo",
    vec!["-i", "-c", "echo"]
);
args_test!(
    args_fish_noninteractive,
    ShellKind::Fish,
    false,
    "echo",
    vec!["-c", "echo"]
);
args_test!(
    args_nu_interactive,
    ShellKind::Nushell,
    true,
    "echo",
    vec!["-i", "-c", "echo"]
);
args_test!(
    args_ps,
    ShellKind::PowerShell,
    true,
    "echo",
    vec!["-C", "echo"]
);
args_test!(
    args_ps_noninteractive,
    ShellKind::Pwsh,
    false,
    "echo",
    vec!["-C", "echo"]
);
args_test!(
    args_cmd,
    ShellKind::Cmd,
    true,
    "echo",
    vec!["/S", "/C", "\"echo\""]
);

shell_var_test!(var_ps_braces, ShellKind::PowerShell, "${FOO}", "$env:FOO");
shell_var_test!(var_pwsh_braces, ShellKind::Pwsh, "${FOO}", "$env:FOO");
shell_var_test!(var_ps_dollar, ShellKind::PowerShell, "$FOO", "$env:FOO");
shell_var_test!(
    var_ps_default,
    ShellKind::PowerShell,
    "${FOO:-bar}",
    "${FOO:-bar}"
);
shell_var_test!(var_ps_empty_braces, ShellKind::PowerShell, "${}", "${}");
shell_var_test!(var_ps_unclosed, ShellKind::PowerShell, "${FOO", "${FOO");
shell_var_test!(var_ps_plain, ShellKind::PowerShell, "plain", "plain");
shell_var_test!(
    var_ps_unicode,
    ShellKind::PowerShell,
    "${日本}",
    "$env:日本"
);
shell_var_test!(var_ps_digit, ShellKind::PowerShell, "$1", "$env:1");
shell_var_test!(var_cmd_braces, ShellKind::Cmd, "${FOO}", "%FOO%");
shell_var_test!(var_cmd_dollar, ShellKind::Cmd, "$FOO", "%FOO%");
shell_var_test!(
    var_cmd_default,
    ShellKind::Cmd,
    "${FOO:-bar}",
    "${FOO:-bar}"
);
shell_var_test!(var_cmd_colon, ShellKind::Cmd, "${A:B}", "${A:B}");
shell_var_test!(var_cmd_plain, ShellKind::Cmd, "plain", "plain");
shell_var_test!(var_cmd_unicode, ShellKind::Cmd, "${日本}", "%日本%");
shell_var_test!(var_posix_braces, ShellKind::Posix, "${FOO}", "${FOO}");
shell_var_test!(var_posix_dollar, ShellKind::Posix, "$FOO", "$FOO");
shell_var_test!(var_fish_dollar, ShellKind::Fish, "$FOO", "$FOO");
shell_var_test!(var_csh_dollar, ShellKind::Csh, "$FOO", "$FOO");
shell_var_test!(var_tcsh_dollar, ShellKind::Tcsh, "$FOO", "$FOO");
shell_var_test!(var_rc_dollar, ShellKind::Rc, "$FOO", "$FOO");
shell_var_test!(var_xonsh_dollar, ShellKind::Xonsh, "$FOO", "$FOO");
shell_var_test!(var_elvish_dollar, ShellKind::Elvish, "$FOO", "$FOO");
shell_var_test!(var_nu_braces, ShellKind::Nushell, "${hello}", "$env.hello");
shell_var_test!(var_nu_dollar, ShellKind::Nushell, "$world", "$env.world");
shell_var_test!(var_nu_plain, ShellKind::Nushell, "nothing", "nothing");
shell_var_test!(
    var_nu_mid,
    ShellKind::Nushell,
    "--$something",
    "--($env.something)"
);
shell_var_test!(var_nu_dollar_only, ShellKind::Nushell, "$", "$");
shell_var_test!(var_nu_unclosed, ShellKind::Nushell, "${test", "${test");
shell_var_test!(var_nu_empty_braces, ShellKind::Nushell, "${}", "${}");
shell_var_test!(
    var_nu_env_prefix,
    ShellKind::Nushell,
    "$env.FOO",
    "$env.FOO"
);
shell_var_test!(var_nu_embedded, ShellKind::Nushell, "a${b}c", "a($env.b)c");

#[test]
fn shell_quote_powershell_edges() {
    assert_eq!(ShellKind::quote_powershell("simple"), "simple");
    assert_eq!(ShellKind::quote_powershell(""), "'\"\"'");
    assert_eq!(ShellKind::quote_powershell("hello world"), "'hello world'");
    assert_eq!(ShellKind::quote_powershell("$var"), "'$var'");
    assert_eq!(ShellKind::quote_powershell("a`b"), "'a`b'");
    assert_eq!(ShellKind::quote_powershell("O'Brien"), "'O''Brien'");
    assert_eq!(ShellKind::quote_pwsh(""), "''");
    assert_eq!(ShellKind::quote_pwsh("simple"), "simple");
    assert_eq!(ShellKind::quote_pwsh("hello world"), "'hello world'");
    assert_eq!(ShellKind::quote_pwsh("a'b"), "'a''b'");
    assert_eq!(ShellKind::quote_pwsh("$x"), "'$x'");
}

#[test]
fn shell_quote_cmd_edges() {
    assert_eq!(ShellKind::quote_cmd("simple"), "simple");
    assert_eq!(ShellKind::quote_cmd(""), "^\"^\"");
    assert_eq!(ShellKind::quote_cmd("hello world"), "^\"hello world^\"");
    assert_eq!(ShellKind::quote_cmd("a&b"), "a^&b");
    assert_eq!(ShellKind::quote_cmd("a|b"), "a^|b");
    assert_eq!(ShellKind::quote_cmd("a(b)"), "a^(b^)");
    assert_eq!(ShellKind::quote_cmd("a%b"), "a%%cd:~,%b");
}

#[test]
fn shell_try_quote_roundtrips_for_posix_family() {
    for kind in [
        ShellKind::Posix,
        ShellKind::Fish,
        ShellKind::Csh,
        ShellKind::Tcsh,
        ShellKind::Rc,
        ShellKind::Xonsh,
        ShellKind::Elvish,
    ] {
        for input in ["hello world", "a'b", "$HOME", "line1\nline2", "", "plain"] {
            let quoted = kind.try_quote(input).unwrap();
            assert_eq!(
                shlex::split(&quoted),
                Some(vec![input.to_string()]),
                "kind {kind} input {input:?}"
            );
        }
    }
}

#[test]
fn shell_prefix_aware_quotes() {
    assert_eq!(
        ShellKind::Nushell
            .try_quote_prefix_aware("'uname'")
            .unwrap()
            .into_owned(),
        "^\"'uname'\""
    );
    assert_eq!(
        ShellKind::Nushell
            .try_quote_prefix_aware("^uname")
            .unwrap()
            .into_owned(),
        "^uname"
    );
    assert_eq!(
        ShellKind::Nushell
            .try_quote_prefix_aware("^'uname a'")
            .unwrap()
            .into_owned(),
        "^'uname a'"
    );
    assert_eq!(
        ShellKind::Nushell
            .try_quote_prefix_aware("uname")
            .unwrap()
            .into_owned(),
        "uname"
    );
    assert_eq!(
        ShellKind::PowerShell
            .try_quote_prefix_aware("echo hi")
            .unwrap()
            .into_owned(),
        "&'echo hi'"
    );
    assert_eq!(
        ShellKind::PowerShell
            .try_quote_prefix_aware("&echo")
            .unwrap()
            .into_owned(),
        "&echo"
    );
}

#[test]
fn shell_split_cases() {
    assert_eq!(
        ShellKind::Posix.split("a b c"),
        Some(vec!["a".into(), "b".into(), "c".into()])
    );
    assert_eq!(
        ShellKind::Posix.split("'a b' c"),
        Some(vec!["a b".into(), "c".into()])
    );
    assert_eq!(
        ShellKind::Posix.split("\"a b\" c"),
        Some(vec!["a b".into(), "c".into()])
    );
    assert_eq!(ShellKind::Posix.split("a\\ b"), Some(vec!["a b".into()]));
    assert_eq!(ShellKind::Posix.split("'unclosed"), None);
    assert_eq!(ShellKind::Posix.split(""), Some(vec![]));
    assert_eq!(
        ShellKind::Fish.split("a\tb\nc"),
        Some(vec!["a".into(), "b".into(), "c".into()])
    );
}

#[test]
fn shell_program_and_args_descriptors() {
    use crate::shell::Shell;
    let program = Shell::Program(String::from("fish"));
    assert_eq!(program.program(), "fish");
    let (name, args) = program.program_and_args();
    assert_eq!(name, "fish");
    assert!(args.is_empty());
    assert_eq!(program.shell_kind(false), ShellKind::Fish);
    let with_args = Shell::WithArguments {
        program: String::from("pwsh"),
        args: vec![String::from("-NoProfile")],
        title_override: Some(String::from("Terminal")),
    };
    assert_eq!(with_args.program(), "pwsh");
    let (name, args) = with_args.program_and_args();
    assert_eq!(name, "pwsh");
    assert_eq!(args, ["-NoProfile"]);
    assert_eq!(with_args.shell_kind(false), ShellKind::Pwsh);
    assert_eq!(Shell::System.program(), crate::shell::get_system_shell());
}

#[test]
fn shell_system_defaults() {
    assert!(!crate::shell::get_system_shell().is_empty());
    if cfg!(windows) {
        assert!(!crate::shell::get_windows_system_shell().is_empty());
    } else {
        assert_eq!(crate::shell::get_default_system_shell(), "/bin/sh");
        assert_eq!(
            crate::shell::get_default_system_shell_preferring_bash(),
            "/bin/sh"
        );
        assert_eq!(crate::shell::get_windows_system_shell(), "cmd.exe");
    }
}

#[test]
fn shell_builder_basic_sh() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let builder = ShellBuilder::new(&Shell::Program("sh".into()), false);
    assert_eq!(builder.kind(), ShellKind::Posix);
    let (program, args) = builder.build(Some("echo".into()), &[]);
    assert_eq!(program, "sh");
    assert_eq!(args, vec!["-i", "-c", "echo"]);
}

#[test]
fn shell_builder_non_interactive_and_args() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let builder = ShellBuilder::new(&Shell::Program("sh".into()), false).non_interactive();
    assert_eq!(builder.kind(), ShellKind::Posix);
    let (program, args) = builder.build(
        Some("echo".into()),
        &[String::from("hello"), String::from("hello world")],
    );
    assert_eq!(program, "sh");
    assert_eq!(args, vec!["-c", "echo hello 'hello world'"]);
}

#[test]
fn shell_builder_fish_and_nushell() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let (program, args) = ShellBuilder::new(&Shell::Program("fish".into()), false)
        .build(Some("echo".into()), &[String::from("hello world")]);
    assert_eq!(program, "fish");
    assert_eq!(args, vec!["-i", "-c", "echo 'hello world'"]);
    let (_, args) = ShellBuilder::new(&Shell::Program("nu".into()), false).build(
        Some("echo".into()),
        &[String::from("${hello}"), String::from("$world")],
    );
    assert_eq!(args, vec!["-i", "-c", "echo '$env.hello' '$env.world'"]);
    assert_eq!(ShellKind::Fish.to_string(), "fish");
}

#[test]
fn shell_builder_powershell_and_cmd() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let (program, args) = ShellBuilder::new(&Shell::Program("powershell".into()), true)
        .build(Some("echo".into()), &[String::from("hello world")]);
    assert_eq!(program, "powershell");
    assert_eq!(args, vec!["-C", "echo 'hello world'"]);
    let (program, args) = ShellBuilder::new(&Shell::Program("cmd".into()), true)
        .build(Some("echo".into()), &[String::from("hello world")]);
    assert_eq!(program, "cmd");
    assert_eq!(args, vec!["/S", "/C", "\"echo ^\"hello world^\"\""]);
    assert_eq!(ShellKind::Cmd.to_string(), "cmd");
}

#[test]
fn shell_builder_redirect_stdin_each_kind() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let cases: [(ShellKind, &str, &str); 5] = [
        (
            ShellKind::Posix,
            "exec </dev/null\necho",
            "exec </dev/null\necho",
        ),
        (
            ShellKind::Fish,
            "begin; echo; end </dev/null",
            "begin; echo; end </dev/null",
        ),
        (
            ShellKind::Nushell,
            "(echo\n) </dev/null",
            "(echo\n) </dev/null",
        ),
        (
            ShellKind::PowerShell,
            "$null | & {echo}",
            "$null | & {echo}",
        ),
        (ShellKind::Cmd, "echo< NUL", "echo< NUL"),
    ];
    for (kind, expected, _) in cases {
        let program = match kind {
            ShellKind::Posix => "sh",
            ShellKind::Fish => "fish",
            ShellKind::Nushell => "nu",
            ShellKind::PowerShell => "powershell",
            ShellKind::Cmd => "cmd",
            _ => panic!("unexpected kind"),
        };
        let builder = ShellBuilder::new(&Shell::Program(program.into()), kind == ShellKind::Cmd)
            .non_interactive()
            .redirect_stdin_to_dev_null();
        let (_, args) = builder.build(Some("echo".into()), &[]);
        let command = match kind {
            ShellKind::Posix | ShellKind::Fish | ShellKind::Nushell => args[1].clone(),
            ShellKind::PowerShell => args[1].clone(),
            ShellKind::Cmd => args[2].trim_matches('"').to_string(),
            _ => unreachable!(),
        };
        assert_eq!(command, expected, "kind {kind}");
    }
}

#[test]
fn shell_builder_command_label_cases() {
    use crate::shell::{Shell, ShellKind};
    use crate::shell_builder::ShellBuilder;
    let sh = ShellBuilder::new(&Shell::Program("sh".into()), false);
    assert_eq!(sh.command_label("  "), "sh");
    assert_eq!(sh.command_label("echo hi"), "sh -i -c 'echo hi'");
    let sh = ShellBuilder::new(&Shell::Program("sh".into()), false).non_interactive();
    assert_eq!(sh.command_label("echo hi"), "sh -c 'echo hi'");
    let ps = ShellBuilder::new(&Shell::Program("pwsh".into()), true);
    assert_eq!(ps.command_label("echo hi"), "pwsh -C 'echo hi'");
    let cmd = ShellBuilder::new(&Shell::Program("cmd".into()), true);
    assert_eq!(cmd.command_label("echo hi"), "cmd /C \"echo hi\"");
    let fish = ShellBuilder::new(&Shell::Program("fish".into()), false);
    assert_eq!(fish.command_label("echo"), "fish -i -c 'echo'");
    assert_eq!(ShellKind::Pwsh.to_string(), "pwsh");
}

#[test]
fn shell_builder_no_command_and_no_quote() {
    use crate::shell::Shell;
    use crate::shell_builder::ShellBuilder;
    let builder = ShellBuilder::new(
        &Shell::WithArguments {
            program: String::from("sh"),
            args: vec![String::from("--login")],
            title_override: None,
        },
        false,
    );
    let (program, args) = builder.build(None, &[String::from("ignored")]);
    assert_eq!(program, "sh");
    assert_eq!(args, vec!["--login"]);
    let builder = ShellBuilder::new(&Shell::Program("sh".into()), false).non_interactive();
    let (_, args) = builder.build_no_quote(Some("echo".into()), &[String::from("a b")]);
    assert_eq!(args, vec!["-c", "echo a b"]);
}

#[test]
fn shell_builder_std_command() {
    use crate::shell::Shell;
    use crate::shell_builder::ShellBuilder;
    let command = ShellBuilder::new(&Shell::Program("sh".into()), false)
        .non_interactive()
        .build_std_command(Some("echo".into()), &[]);
    assert_eq!(command.get_program().to_str(), Some("sh"));
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        vec![std::ffi::OsStr::new("-c"), std::ffi::OsStr::new("echo")]
    );
}

#[test]
fn path_list_new_and_ordering() {
    let list = PathList::new(&["b", "a", "c"]);
    assert_eq!(
        list.paths(),
        &[PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")]
    );
    assert_eq!(list.order(), &[1, 0, 2]);
    assert!(!list.is_lexicographically_ordered());
    assert_eq!(
        list.ordered_paths().cloned().collect::<Vec<_>>(),
        vec![PathBuf::from("b"), PathBuf::from("a"), PathBuf::from("c")]
    );
    assert!(!list.is_empty());
}

#[test]
fn path_list_empty_and_sorted() {
    let empty: PathList = PathList::new::<&str>(&[]);
    assert!(empty.is_empty());
    assert!(empty.is_lexicographically_ordered());
    assert_eq!(empty.paths(), &[] as &[PathBuf]);
    let sorted = PathList::new(&["a", "b", "c"]);
    assert!(sorted.is_lexicographically_ordered());
    assert_eq!(sorted.order(), &[0, 1, 2]);
}

#[test]
fn path_list_equality_ignores_order() {
    let a = PathList::new(&["a/d", "a/c"]);
    let b = PathList::new(&["a/c", "a/d"]);
    assert_eq!(a, b);
    assert_ne!(a.order(), b.order());
    assert_eq!(a.ordered_paths().next(), Some(&PathBuf::from("a/d")));
    assert_eq!(b.ordered_paths().next(), Some(&PathBuf::from("a/c")));
}

#[test]
fn path_list_without_path_preserves_remaining_order() {
    let list = PathList::new(&["c", "a", "b"]);
    let removed = list.without_path(Path::new("b"));
    assert_eq!(removed.paths(), &[PathBuf::from("a"), PathBuf::from("c")]);
    assert_eq!(
        removed.ordered_paths().cloned().collect::<Vec<_>>(),
        vec![PathBuf::from("c"), PathBuf::from("a")]
    );
    let unchanged = list.without_path(Path::new("missing"));
    assert_eq!(unchanged, list);
}

#[test]
fn path_list_serialize_deserialize_roundtrip() {
    let list = PathList::new(&["b", "a"]);
    let serialized = list.serialize();
    assert_eq!(serialized.paths, "a\nb");
    assert_eq!(serialized.order, "1,0");
    let restored = PathList::deserialize(&serialized);
    assert_eq!(restored, list);
    assert_eq!(restored.order(), &[1, 0]);
    assert_eq!(
        restored.ordered_paths().cloned().collect::<Vec<_>>(),
        vec![PathBuf::from("b"), PathBuf::from("a")]
    );
}

#[test]
fn path_list_deserialize_repairs_unsorted_and_bad_order() {
    let serialized = crate::path_list::SerializedPathList {
        paths: String::from("b\na"),
        order: String::from("0,1"),
    };
    let list = PathList::deserialize(&serialized);
    assert_eq!(list.paths(), &[PathBuf::from("a"), PathBuf::from("b")]);
    assert_eq!(list.order(), &[0, 1]);

    let bad_order = crate::path_list::SerializedPathList {
        paths: String::from("a\nb"),
        order: String::from("1,bad"),
    };
    let list = PathList::deserialize(&bad_order);
    assert_eq!(list.order(), &[0, 1]);

    let extra_order = crate::path_list::SerializedPathList {
        paths: String::from("a\nb"),
        order: String::from("1,0,2"),
    };
    let list = PathList::deserialize(&extra_order);
    assert_eq!(list.order(), &[0, 1]);

    let empty = crate::path_list::SerializedPathList {
        paths: String::new(),
        order: String::new(),
    };
    let list = PathList::deserialize(&empty);
    assert!(list.is_empty());
}

slug_test!(slug_basic, "Hello World", "hello-world");
slug_test!(slug_double_space, "Hello  World", "hello--world");
slug_test!(slug_hyphen, "Hello-World", "hello-world");
slug_test!(slug_formatting, "Some **bold** text", "some-bold-text");
slug_test!(slug_apostrophe, "Let's try with Ü", "lets-try-with-ü");
slug_test!(
    slug_numbers,
    "heading with 123 numbers",
    "heading-with-123-numbers"
);
slug_test!(slug_parens, "What about (parens)?", "what-about-parens");
slug_test!(slug_trim, "  leading spaces  ", "leading-spaces");
slug_test!(slug_empty, "", "");
slug_test!(slug_punctuation_only, "***", "");
slug_test!(slug_underscore, "snake_case_name", "snake_case_name");
slug_test!(slug_tab_removed, "a\tb", "ab");
slug_test!(slug_uppercase_unicode, "ÜBER", "über");
slug_test!(slug_plus, "C++ Guide", "c-guide");
slug_test!(slug_em_dash, "Hello — World", "hello--world");

fragment_test!(frag_only, "#heading", ("", Some("heading")));
fragment_test!(
    frag_local,
    "./file.md#heading",
    ("./file.md", Some("heading"))
);
fragment_test!(frag_no_hash, "./file.md", ("./file.md", None));
fragment_test!(
    frag_http,
    "https://example.com#frag",
    ("https://example.com#frag", None)
);
fragment_test!(
    frag_mailto,
    "mailto:user@example.com",
    ("mailto:user@example.com", None)
);
fragment_test!(frag_empty_hash, "#", ("", None));
fragment_test!(
    frag_parent,
    "../other.md#section",
    ("../other.md", Some("section"))
);
fragment_test!(
    frag_digits_not_scheme,
    "123:not-a-scheme#frag",
    ("123:not-a-scheme", Some("frag"))
);
fragment_test!(frag_double_hash, "file##x", ("file", Some("#x")));
fragment_test!(frag_trailing_hash, "file#", ("file", None));
fragment_test!(frag_dot_scheme, "foo.bar:baz#f", ("foo.bar:baz#f", None));
fragment_test!(frag_plus_scheme, "foo+bar:baz#f", ("foo+bar:baz#f", None));
fragment_test!(
    frag_underscore_not_scheme,
    "foo_bar:baz#f",
    ("foo_bar:baz", Some("f"))
);
fragment_test!(frag_slash_before_colon, "a/b:c#f", ("a/b:c", Some("f")));

source_pos_test!(srcpos_comma, "9,16", Some((8, 15)));
source_pos_test!(srcpos_comma_same, "33,33", Some((32, 32)));
source_pos_test!(srcpos_colon, "33:33", Some((32, 32)));
source_pos_test!(srcpos_l_line, "L42", Some((41, 0)));
source_pos_test!(srcpos_l_line_col, "L42:7", Some((41, 6)));
source_pos_test!(srcpos_l_c, "L3C5", Some((2, 4)));
source_pos_test!(srcpos_range, "L3C5-L8C10", Some((2, 4)));
source_pos_test!(srcpos_plain_num, "5", Some((4, 0)));
source_pos_test!(srcpos_one, "1", Some((0, 0)));
source_pos_test!(srcpos_zero, "0", None);
source_pos_test!(srcpos_l_zero, "L0", None);
source_pos_test!(srcpos_zero_zero, "0,0", None);
source_pos_test!(srcpos_l_range, "L10-L20", Some((9, 0)));
source_pos_test!(srcpos_range_plain, "12-14", Some((11, 0)));
source_pos_test!(srcpos_heading, "heading", None);
source_pos_test!(srcpos_empty, "", None);
source_pos_test!(srcpos_l_comma, "L12,4", Some((11, 3)));
source_pos_test!(srcpos_missing_col, "L12C", Some((11, 0)));
source_pos_test!(srcpos_missing_comma, "L12,", Some((11, 0)));
source_pos_test!(srcpos_lower_l, "l42", None);
source_pos_test!(srcpos_overflow, "999999999999999999999999", None);

markdown_escape_test!(md_escape_backslash, "\\", "\\\\");
markdown_escape_test!(md_escape_backtick, "`", "\\`");
markdown_escape_test!(md_escape_star, "*", "\\*");
markdown_escape_test!(md_escape_underscore, "_", "\\_");
markdown_escape_test!(md_escape_bracket, "[", "\\[");
markdown_escape_test!(md_escape_caret, "^", "\\^");
markdown_escape_test!(md_escape_dollar, "$", "\\$");
markdown_escape_test!(md_escape_tilde, "~", "\\~");
markdown_escape_test!(md_escape_amp, "&", "\\&");
markdown_escape_test!(md_escape_hash, "#", "\\#");
markdown_escape_test!(md_escape_plus, "+", "\\+");
markdown_escape_test!(md_escape_equals, "=", "\\=");
markdown_escape_test!(md_escape_minus, "-", "\\-");
markdown_escape_test!(md_escape_lt, "<", "&lt;");
markdown_escape_test!(md_escape_gt, ">", "&gt;");
markdown_escape_test!(md_escape_plain, "hello world!", "hello world!");
markdown_escape_test!(md_escape_mixed, "a*b_c", "a\\*b\\_c");
markdown_escape_test!(md_escape_brackets, "![x](y)", "!\\[x](y)");

inline_code_test!(inline_plain, "text", "`text`");
inline_code_test!(inline_space, " ", "` `");
inline_code_test!(inline_spaces, "   ", "`   `");
inline_code_test!(inline_inner_space, "a b", "`a b`");
inline_code_test!(inline_tab, "a\tb", "`a b`");
inline_code_test!(inline_leading_trailing, " text ", "`  text  `");
inline_code_test!(inline_trailing_space, "text ", "`text `");
inline_code_test!(inline_backtick, "`", "`` ` ``");
inline_code_test!(inline_two_backticks, "``", "``` `` ```");
inline_code_test!(inline_wrapped_backticks, "`text`", "`` `text` ``");
inline_code_test!(inline_inner_backtick, "a`b", "``a`b``");
inline_code_test!(inline_leading_backtick, "`a", "`` `a ``");
inline_code_test!(inline_trailing_backtick, "a`", "`` a` ``");
inline_code_test!(inline_double_inner, "a``b", "```a``b```");
inline_code_test!(inline_empty, "", "``");
inline_code_test!(inline_newline, "\n", "` `");

#[test]
fn markdown_code_block_formats() {
    let block = MarkdownCodeBlock {
        tag: "rust",
        text: "fn main() {}",
    };
    assert_eq!(block.to_string(), "```rust\nfn main() {}\n```\n");
    let empty = MarkdownCodeBlock { tag: "", text: "" };
    assert_eq!(empty.to_string(), "```\n\n```\n");
    let with_ticks = MarkdownCodeBlock {
        tag: "text",
        text: "```",
    };
    assert_eq!(with_ticks.to_string(), "````text\n```\n````\n");
    let with_two = MarkdownCodeBlock {
        tag: "text",
        text: "``",
    };
    assert_eq!(with_two.to_string(), "```text\n``\n```\n");
    let with_many = MarkdownCodeBlock {
        tag: "md",
        text: "`````",
    };
    assert_eq!(with_many.to_string(), "``````md\n`````\n``````\n");
}

#[test]
fn markdown_string_display_and_clone() {
    let s = MarkdownString(String::from("hello **world**"));
    assert_eq!(s.to_string(), "hello **world**");
    assert_eq!(s.clone().0, s.0);
    assert!(format!("{s:?}").contains("MarkdownString"));
}

redact_suffix_test!(redact_key, "API_KEY", true);
redact_suffix_test!(redact_token, "MY_TOKEN", true);
redact_suffix_test!(redact_password, "DB_PASSWORD", true);
redact_suffix_test!(redact_secret, "CLIENT_SECRET", true);
redact_suffix_test!(redact_pass, "PASS", true);
redact_suffix_test!(redact_credentials, "CREDENTIALS", true);
redact_suffix_test!(redact_license, "LICENSE", true);
redact_suffix_test!(redact_exact_key, "KEY", true);
redact_suffix_test!(redact_lowercase, "api_key", false);
redact_suffix_test!(redact_password_file, "PASSWORD_FILE", false);
redact_suffix_test!(redact_secrets, "SECRETS", false);
redact_suffix_test!(redact_passwd, "PASSWD", false);
redact_suffix_test!(redact_keyboard, "KEYBOARD", false);
redact_suffix_test!(redact_empty, "", false);
redact_suffix_test!(redact_home, "HOME", false);

#[test]
fn environment_name_validation_cases() {
    assert!(is_valid_environment_name("FOO"));
    assert!(is_valid_environment_name("A_B_2"));
    assert!(is_valid_environment_name("with space"));
    assert!(is_valid_environment_name("日本"));
    assert!(!is_valid_environment_name(""));
    assert!(!is_valid_environment_name("A=B"));
    assert!(!is_valid_environment_name("A\nB"));
    assert!(!is_valid_environment_name("A\0B"));
    assert!(!is_valid_environment_name("A\tB"));
}

#[test]
fn redact_command_cases() {
    assert_eq!(redact_command("cargo build"), "cargo build");
    assert_eq!(redact_command("API_KEY=secret"), r#"API_KEY="[REDACTED]""#);
    assert_eq!(redact_command("API_KEY='a b'"), r#"API_KEY="[REDACTED]""#);
    assert_eq!(
        redact_command("DB_PASSWORD= hunter2"),
        "DB_PASSWORD= hunter2"
    );
    assert_eq!(redact_command("FOO=bar"), "FOO=bar");
    assert_eq!(
        redact_command("FOO=bar API_KEY=secret BAZ=qux"),
        r#"FOO=bar API_KEY="[REDACTED]" BAZ=qux"#
    );
    assert_eq!(
        redact_command("MY_SECRET_KEY=val"),
        r#"MY_SECRET_KEY="[REDACTED]""#
    );
    assert_eq!(redact_command("PASSWORD_HASH=val"), "PASSWORD_HASH=val");
    assert_eq!(redact_command("API_KEY="), "API_KEY=");
    assert_eq!(redact_command("API_KEY"), "API_KEY");
    assert_eq!(
        redact_command("A_TOKEN=1\nB=2"),
        "A_TOKEN=\"[REDACTED]\"\nB=2"
    );
    assert_eq!(redact_command("PATH=\"/a b\""), r#"PATH="/a b""#);
}

#[test]
fn disambiguation_unique_and_empty() {
    assert_eq!(
        crate::disambiguate::compute_disambiguation_details(&[] as &[i32], |_, _| 0),
        Vec::<usize>::new()
    );
    assert_eq!(
        crate::disambiguate::compute_disambiguation_details(&[("a", 1)], |item, _| item.0),
        vec![0]
    );
    assert_eq!(
        crate::disambiguate::compute_disambiguation_details(&["a", "b", "c"], |item, _| *item),
        vec![0, 0, 0]
    );
}

#[test]
fn disambiguation_simple_collisions() {
    let items = [
        (0usize, ["same", "a", "a"]),
        (1usize, ["same", "b", "b"]),
        (2usize, ["unique", "c", "c"]),
    ];
    let details = crate::disambiguate::compute_disambiguation_details(&items, |item, detail| {
        item.1[detail.min(2)]
    });
    assert_eq!(details, vec![1, 1, 0]);
}

#[test]
fn disambiguation_three_way_collision() {
    let items = [
        ("x", ["same", "a", "a"]),
        ("y", ["same", "b", "b"]),
        ("z", ["same", "c", "c"]),
    ];
    let details = crate::disambiguate::compute_disambiguation_details(&items, |item, detail| {
        item.1[detail.min(2)]
    });
    assert_eq!(details, vec![1, 1, 1]);
}

#[test]
fn disambiguation_chain_resolution() {
    let items = [
        (0, ["a", "x", "p", "p"]),
        (1, ["a", "x", "q", "q"]),
        (2, ["a", "y", "r", "r"]),
    ];
    let details = crate::disambiguate::compute_disambiguation_details(&items, |item, detail| {
        item.1[detail.min(3)]
    });
    assert_eq!(details, vec![2, 2, 1]);
}

#[test]
fn disambiguation_fixed_point_terminates() {
    let items = [(0, ["a", "x", "x"]), (1, ["a", "x", "x"])];
    let details = crate::disambiguate::compute_disambiguation_details(&items, |item, detail| {
        item.1[detail.min(2)]
    });
    assert_eq!(details, vec![2, 2]);
}

marked_offset_test!(marked_offsets_none, "abc", "abc", []);
marked_offset_test!(marked_offsets_start, "ˇabc", "abc", [0]);
marked_offset_test!(marked_offsets_mid, "aˇbc", "abc", [1]);
marked_offset_test!(marked_offsets_end, "abcˇ", "abc", [3]);
marked_offset_test!(marked_offsets_multiple, "aˇbˇc", "abc", [1, 2]);
marked_offset_test!(marked_offsets_unicode, "éˇb", "éb", [2]);
marked_offset_test!(marked_offsets_bullet, "a•bˇ", "a b", [3]);

#[test]
fn marked_text_ranges_cases() {
    let (text, ranges) = marked_text_ranges("foo «selected» bar", false);
    assert_eq!(text, "foo selected bar");
    assert_eq!(ranges, vec![4..12]);
    let (text, ranges) = marked_text_ranges("one «ˇreversed» two", false);
    assert_eq!(text, "one reversed two");
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert_eq!(ranges, vec![12..4]);
    }
    let (text, ranges) = marked_text_ranges("a «ˇbc» d ˇ", true);
    assert_eq!(text, "a bc d ");
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert_eq!(ranges, vec![4..2, 7..7]);
    }
}

#[test]
fn marked_text_ranges_forward_directed() {
    let (text, ranges) = marked_text_ranges("«ˇtwo» «threeˇ»", true);
    assert_eq!(text, "two three");
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert_eq!(ranges, vec![3..0, 4..9]);
    }
}

#[test]
fn marked_text_offsets_generated_roundtrip() {
    let text = "hello";
    let marked = generate_marked_text(text, &[0..0, 2..2, 5..5], true);
    assert_eq!(marked, "ˇheˇlloˇ");
    let (unmarked, offsets) = marked_text_offsets(&marked);
    assert_eq!(unmarked, text);
    assert_eq!(offsets, vec![0, 2, 5]);
}

#[test]
fn marked_text_ranges_generated_roundtrip() {
    let text = "abcdef";
    let ranges = vec![1..3, 4..6];
    let (_, parsed) = marked_text_ranges(&generate_marked_text(text, &ranges, false), false);
    assert_eq!(parsed, ranges);
    #[allow(clippy::reversed_empty_ranges)]
    let directed = vec![4..2];
    let marked = generate_marked_text(text, &directed, true);
    let (unmarked, parsed) = marked_text_ranges(&marked, true);
    assert_eq!(unmarked, text);
    assert_eq!(parsed, directed);
}

#[test]
fn marked_text_custom_markers() {
    let marker = TextRangeMarker::Range('[', ']');
    let (text, mut map) = marked_text_ranges_by("[ab] c", vec![marker.clone()]);
    assert_eq!(text, "ab c");
    assert_eq!(map.remove(&marker), Some(vec![0..2]));
    let (text, map) = marked_text_ranges_by("a*b", vec![TextRangeMarker::Empty('*')]);
    assert_eq!(text, "ab");
    assert_eq!(map.get(&TextRangeMarker::Empty('*')), Some(&vec![1..1]));
}

#[test]
fn marked_text_reverse_ranges_by() {
    let marker = TextRangeMarker::ReverseRange('>', '<');
    let (text, map) = marked_text_ranges_by("x >ab< y", vec![marker.clone()]);
    assert_eq!(text, "x ab y");
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert_eq!(map.get(&marker), Some(&vec![4..2]));
    }
}

#[test]
fn marked_text_custom_offsets() {
    let (text, offsets) = marked_text_offsets_by("a^b^c", vec!['^']);
    assert_eq!(text, "abc");
    assert_eq!(offsets.get(&'^'), Some(&vec![1, 2]));
    let (text, offsets) = marked_text_offsets_by("a^b|", vec!['^', '|']);
    assert_eq!(text, "ab");
    assert_eq!(offsets.get(&'^'), Some(&vec![1]));
    assert_eq!(offsets.get(&'|'), Some(&vec![2]));
}
