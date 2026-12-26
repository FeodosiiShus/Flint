#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1407 lines")
)]
use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    PathStyle,
    abs_path::{AbsPath, AbsPathBuf, abs_path},
    normalize_path,
    rel_path::{RelPath, RelPathBuf, rel_path, rel_path_buf},
};

macro_rules! normalize_test {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($style.normalize($input), $expected);
        }
    };
}

macro_rules! absolute_test {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($style.is_absolute($input), $expected);
        }
    };
}

macro_rules! join_test {
    ($name:ident, $style:expr, $left:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Option<&str> = $expected;
            assert_eq!(
                $style.join(Path::new($left), Path::new($right)),
                expected.map(str::to_string)
            );
        }
    };
}

macro_rules! split_test {
    ($name:ident, $style:expr, $input:expr, $left:expr, $right:expr) => {
        #[test]
        fn $name() {
            assert_eq!($style.split($input), ($left, $right));
        }
    };
}

macro_rules! file_name_test {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Option<&str> = $expected;
            assert_eq!($style.file_name(Path::new($input)), expected);
        }
    };
}

macro_rules! parent_test {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Option<&str> = $expected;
            assert_eq!($style.parent(Path::new($input)), expected.map(Path::new));
        }
    };
}

macro_rules! strip_prefix_test {
    ($name:ident, $style:expr, $child:expr, $parent:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let stripped = $style.strip_prefix(Path::new($child), Path::new($parent));
            let expected: Option<&str> = $expected;
            assert_eq!(stripped.as_deref().map(RelPath::as_unix_str), expected);
        }
    };
}

macro_rules! rel_new_test {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let path = RelPath::new(Path::new($input), $style).unwrap();
            assert_eq!(path.as_unix_str(), $expected);
        }
    };
}

macro_rules! rel_new_err_test {
    ($name:ident, $style:expr, $input:expr) => {
        #[test]
        fn $name() {
            assert!(RelPath::new(Path::new($input), $style).is_err());
        }
    };
}

macro_rules! rel_method_test {
    ($name:ident, $input:expr, $file_name:expr, $parent:expr, $len:expr) => {
        #[test]
        fn $name() {
            let path = rel_path($input);
            assert_eq!(path.file_name(), $file_name);
            assert_eq!(path.parent(), $parent.map(rel_path));
            assert_eq!(path.len(), $len);
            assert_eq!(path.is_empty(), $input.is_empty());
        }
    };
}

macro_rules! rel_order_test {
    ($name:ident, $left:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(rel_path($left).cmp(rel_path($right)), $expected);
        }
    };
}

macro_rules! normalize_path_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(normalize_path(Path::new($input)), PathBuf::from($expected));
        }
    };
}

macro_rules! abs_test {
    ($name:ident, $input:expr, $file_name:expr, $parent:expr, $ancestors:expr) => {
        #[test]
        fn $name() {
            let path = abs_path($input);
            assert_eq!(path.file_name(), $file_name);
            assert_eq!(path.parent().map(AbsPath::as_str), $parent);
            assert_eq!(path.ancestors().count(), $ancestors);
            assert_eq!(path.as_str(), $input);
            assert_eq!(path.to_string(), $input);
        }
    };
}

normalize_test!(unix_norm_empty, PathStyle::Unix, "", "");
normalize_test!(unix_norm_dot, PathStyle::Unix, ".", "");
normalize_test!(unix_norm_dot_slash, PathStyle::Unix, "./", "");
normalize_test!(unix_norm_single, PathStyle::Unix, "a", "a");
normalize_test!(unix_norm_trailing_slash, PathStyle::Unix, "a/", "a");
normalize_test!(unix_norm_double_slash, PathStyle::Unix, "a//b", "a/b");
normalize_test!(unix_norm_triple_slash, PathStyle::Unix, "a///b", "a/b");
normalize_test!(unix_norm_cur_dir_component, PathStyle::Unix, "a/./b", "a/b");
normalize_test!(unix_norm_parent_pop, PathStyle::Unix, "a/b/../c", "a/c");
normalize_test!(unix_norm_parent_to_empty, PathStyle::Unix, "a/..", "");
normalize_test!(unix_norm_parent_from_empty, PathStyle::Unix, "..", "..");
normalize_test!(
    unix_norm_leading_parents,
    PathStyle::Unix,
    "../../a",
    "../../a"
);
normalize_test!(
    unix_norm_parent_after_name,
    PathStyle::Unix,
    "a/../../b",
    "../b"
);
normalize_test!(
    unix_norm_absolute_collapse,
    PathStyle::Unix,
    "/a/b/../c",
    "/a/c"
);
normalize_test!(
    unix_norm_absolute_clamp,
    PathStyle::Unix,
    "/a/../../b",
    "/b"
);
normalize_test!(unix_norm_absolute_root, PathStyle::Unix, "/a/..", "/");
normalize_test!(unix_norm_roots, PathStyle::Unix, "///", "/");
normalize_test!(unix_norm_root_dots, PathStyle::Unix, "/./.", "/");
normalize_test!(unix_norm_mixed, PathStyle::Unix, "/a//b/./c/../", "/a/b");
normalize_test!(unix_norm_triple_dot, PathStyle::Unix, "a/.../b", "a/.../b");
normalize_test!(unix_norm_dot_name, PathStyle::Unix, ".hidden", ".hidden");
normalize_test!(unix_norm_backslash_literal, PathStyle::Unix, "a\\b", "a\\b");
normalize_test!(unix_norm_leading_cur, PathStyle::Unix, "./a/./b", "a/b");
normalize_test!(
    unix_norm_deep_parent,
    PathStyle::Unix,
    "a/b/c/../../d",
    "a/d"
);
normalize_test!(
    unix_norm_many_empty,
    PathStyle::Unix,
    "a////b////c",
    "a/b/c"
);
normalize_test!(unix_norm_only_dots, PathStyle::Unix, "./././", "");
normalize_test!(unix_norm_spaces, PathStyle::Unix, "a b/ c ", "a b/ c ");
normalize_test!(
    unix_norm_unicode,
    PathStyle::Unix,
    "über/./café/../x",
    "über/x"
);
normalize_test!(windows_norm_empty, PathStyle::Windows, "", "");
normalize_test!(windows_norm_dot, PathStyle::Windows, ".", "");
normalize_test!(windows_norm_single, PathStyle::Windows, "a", "a");
normalize_test!(windows_norm_drive, PathStyle::Windows, r"C:\a\b", r"C:\a\b");
normalize_test!(
    windows_norm_drive_parent,
    PathStyle::Windows,
    r"C:\a\b\..\c",
    r"C:\a\c"
);
normalize_test!(
    windows_norm_drive_dot,
    PathStyle::Windows,
    r"C:\a\.\b",
    r"C:\a\b"
);
normalize_test!(
    windows_norm_drive_slash,
    PathStyle::Windows,
    "C:/a/b/../c",
    r"C:\a\c"
);
normalize_test!(windows_norm_drive_only, PathStyle::Windows, "C:", "C:");
normalize_test!(windows_norm_drive_root, PathStyle::Windows, r"C:\", r"C:\");
normalize_test!(
    windows_norm_drive_root_forward,
    PathStyle::Windows,
    "C:/",
    r"C:\"
);
normalize_test!(
    windows_norm_drive_root_parent,
    PathStyle::Windows,
    r"C:\..\a",
    r"C:\a"
);
normalize_test!(
    windows_norm_drive_relative,
    PathStyle::Windows,
    r"C:a\b",
    r"C:a\b"
);
normalize_test!(
    windows_norm_drive_relative_parent,
    PathStyle::Windows,
    r"C:a\..\b",
    r"C:b"
);
normalize_test!(windows_norm_rooted, PathStyle::Windows, r"\a\b", r"\a\b");
normalize_test!(
    windows_norm_rooted_parent,
    PathStyle::Windows,
    r"\a\..\b",
    r"\b"
);
normalize_test!(
    windows_norm_rooted_slash,
    PathStyle::Windows,
    "/a/b",
    r"\a\b"
);
normalize_test!(
    windows_norm_rooted_clamp,
    PathStyle::Windows,
    r"\..\..\a",
    r"\a"
);
normalize_test!(
    windows_norm_unc_backslash,
    PathStyle::Windows,
    r"\\server\share\a\..\b",
    r"\\server\share\b"
);
normalize_test!(
    windows_norm_unc_forward,
    PathStyle::Windows,
    "//server/share/a/./b",
    r"\\server\share\a\b"
);
normalize_test!(
    windows_norm_unc_server_only,
    PathStyle::Windows,
    r"\\server",
    r"\\server"
);
normalize_test!(
    windows_norm_unc_share_only,
    PathStyle::Windows,
    r"\\server\share",
    r"\\server\share"
);
normalize_test!(
    windows_norm_unc_trailing,
    PathStyle::Windows,
    r"\\server\share\",
    r"\\server\share\"
);
normalize_test!(
    windows_norm_relative_parents,
    PathStyle::Windows,
    r"..\..\a",
    r"..\..\a"
);
normalize_test!(
    windows_norm_relative_pop_past,
    PathStyle::Windows,
    r"a\..\..\b",
    r"..\b"
);
normalize_test!(
    windows_norm_mixed_seps,
    PathStyle::Windows,
    r"a/b\c/../d",
    r"a\b\d"
);
normalize_test!(
    windows_norm_double_seps,
    PathStyle::Windows,
    r"a\\\b//c",
    r"a\b\c"
);
normalize_test!(windows_norm_only_slashes, PathStyle::Windows, r"\", r"\");
normalize_test!(
    windows_norm_unicode,
    PathStyle::Windows,
    "café/./über",
    r"café\über"
);
normalize_test!(
    windows_norm_keep_spaces,
    PathStyle::Windows,
    "a b/ c",
    r"a b\ c"
);

absolute_test!(unix_abs_slash, PathStyle::Unix, "/", true);
absolute_test!(unix_abs_path, PathStyle::Unix, "/a/b", true);
absolute_test!(unix_abs_relative, PathStyle::Unix, "a/b", false);
absolute_test!(unix_abs_empty, PathStyle::Unix, "", false);
absolute_test!(unix_abs_dot, PathStyle::Unix, ".", false);
absolute_test!(unix_abs_leading_dot_slash, PathStyle::Unix, "./a", false);
absolute_test!(unix_abs_backslash, PathStyle::Unix, r"\a", false);
absolute_test!(unix_abs_drive, PathStyle::Unix, "C:/a", false);
absolute_test!(unix_abs_dotdot, PathStyle::Unix, "../a", false);
absolute_test!(windows_abs_slash, PathStyle::Windows, "/a", true);
absolute_test!(windows_abs_backslash, PathStyle::Windows, r"\a", true);
absolute_test!(
    windows_abs_drive_backslash,
    PathStyle::Windows,
    r"C:\a",
    true
);
absolute_test!(windows_abs_drive_slash, PathStyle::Windows, "C:/a", true);
absolute_test!(windows_abs_lower_drive, PathStyle::Windows, "c:/a", true);
absolute_test!(windows_abs_drive_only, PathStyle::Windows, "C:", false);
absolute_test!(windows_abs_drive_relative, PathStyle::Windows, "C:a", false);
absolute_test!(windows_abs_digit_drive, PathStyle::Windows, "1:/a", false);
absolute_test!(windows_abs_multi_drive, PathStyle::Windows, "CD:/a", false);
absolute_test!(windows_abs_unicode_drive, PathStyle::Windows, "é:/a", false);
absolute_test!(windows_abs_relative, PathStyle::Windows, "a/b", false);
absolute_test!(windows_abs_empty, PathStyle::Windows, "", false);
absolute_test!(windows_abs_dot, PathStyle::Windows, ".", false);
absolute_test!(windows_abs_unc, PathStyle::Windows, r"\\server\share", true);

join_test!(unix_join_simple, PathStyle::Unix, "a", "b", Some("a/b"));
join_test!(
    unix_join_left_trailing,
    PathStyle::Unix,
    "a/",
    "b",
    Some("a/b")
);
join_test!(unix_join_empty_left, PathStyle::Unix, "", "b", Some("b"));
join_test!(unix_join_empty_right, PathStyle::Unix, "a", "", Some("a/"));
join_test!(unix_join_both_empty, PathStyle::Unix, "", "", Some(""));
join_test!(unix_join_absolute_right, PathStyle::Unix, "a", "/b", None);
join_test!(
    unix_join_dotdot_right,
    PathStyle::Unix,
    "a",
    "../b",
    Some("a/../b")
);
join_test!(
    unix_join_nested_right,
    PathStyle::Unix,
    "/a",
    "b/c",
    Some("/a/b/c")
);
join_test!(
    unix_join_absolute_left_relative_right,
    PathStyle::Unix,
    "/",
    "a",
    Some("/a")
);
join_test!(
    windows_join_simple,
    PathStyle::Windows,
    r"C:\a",
    "b",
    Some(r"C:\a\b")
);
join_test!(
    windows_join_left_trailing,
    PathStyle::Windows,
    r"C:\a\",
    "b",
    Some(r"C:\a\b")
);
join_test!(
    windows_join_empty_left,
    PathStyle::Windows,
    "",
    "b",
    Some("b")
);
join_test!(
    windows_join_empty_right,
    PathStyle::Windows,
    r"C:\a",
    "",
    Some(r"C:\a\")
);
join_test!(
    windows_join_absolute_right,
    PathStyle::Windows,
    r"C:\a",
    r"\b",
    None
);
join_test!(
    windows_join_drive_right,
    PathStyle::Windows,
    r"C:\a",
    "D:/b",
    None
);
join_test!(
    windows_join_forward_right,
    PathStyle::Windows,
    r"C:\a",
    "b/c",
    Some(r"C:\a\b/c")
);
join_test!(
    windows_join_relative_left,
    PathStyle::Windows,
    "a/b",
    "c",
    Some(r"a/b\c")
);

#[test]
fn path_style_separator_helpers() {
    assert_eq!(PathStyle::Unix.primary_separator(), "/");
    assert_eq!(PathStyle::Windows.primary_separator(), "\\");
    assert_eq!(PathStyle::Unix.separators(), &["/"]);
    assert_eq!(PathStyle::Windows.separators(), &["\\", "/"]);
    assert_eq!(PathStyle::Unix.separators_ch(), &['/']);
    assert_eq!(PathStyle::Windows.separators_ch(), &['\\', '/']);
}

#[test]
fn path_style_predicates() {
    assert!(PathStyle::Unix.is_posix());
    assert!(!PathStyle::Unix.is_windows());
    assert!(PathStyle::Windows.is_windows());
    assert!(!PathStyle::Windows.is_posix());
}

#[test]
fn path_style_local_matches_host() {
    if cfg!(windows) {
        assert_eq!(PathStyle::local(), PathStyle::Windows);
    } else {
        assert_eq!(PathStyle::local(), PathStyle::Unix);
    }
}

#[test]
fn unix_join_path_normalizes() {
    assert_eq!(
        PathStyle::Unix
            .join_path(Path::new("/a/b/.."), Path::new("c/../d"))
            .unwrap(),
        PathBuf::from("/a/d")
    );
    assert!(
        PathStyle::Unix
            .join_path(Path::new("/a"), Path::new("/b"))
            .is_err()
    );
}

#[test]
fn windows_join_path_normalizes() {
    assert_eq!(
        PathStyle::Windows
            .join_path(Path::new(r"C:\a"), Path::new(r"b\..\c"))
            .unwrap()
            .to_string_lossy(),
        r"C:\a\c"
    );
    assert!(
        PathStyle::Windows
            .join_path(Path::new(r"C:\a"), Path::new(r"D:\b"))
            .is_err()
    );
}

#[test]
fn join_path_preserving_components_keeps_dotdot() {
    assert_eq!(
        PathStyle::Unix
            .join_path_preserving_components(Path::new("/a/b"), Path::new("../c"))
            .unwrap(),
        PathBuf::from("/a/b/../c")
    );
    assert_eq!(
        PathStyle::Windows
            .join_path_preserving_components(Path::new(r"C:\a\b"), Path::new(r"..\c"))
            .unwrap()
            .to_string_lossy(),
        r"C:\a\b\..\c"
    );
}

#[test]
fn join_path_preserving_components_rejects_absolute() {
    assert!(
        PathStyle::Unix
            .join_path_preserving_components(Path::new("/a"), Path::new("/b"))
            .is_err()
    );
    assert!(
        PathStyle::Windows
            .join_path_preserving_components(Path::new(r"C:\a"), Path::new(r"\b"))
            .is_err()
    );
}

split_test!(
    unix_split_nested,
    PathStyle::Unix,
    "a/b/c",
    Some("a/b/"),
    "c"
);
split_test!(unix_split_single, PathStyle::Unix, "a", None, "a");
split_test!(unix_split_root, PathStyle::Unix, "/", Some("/"), "");
split_test!(unix_split_trailing, PathStyle::Unix, "a/", Some("a/"), "");
split_test!(unix_split_empty, PathStyle::Unix, "", None, "");
split_test!(
    unix_split_double_leading,
    PathStyle::Unix,
    "//a",
    Some("//"),
    "a"
);
split_test!(
    unix_split_backslash_ignored,
    PathStyle::Unix,
    r"a\b/c",
    Some("a\\b/"),
    "c"
);
split_test!(
    windows_split_nested,
    PathStyle::Windows,
    r"C:\a\b",
    Some(r"C:\a\"),
    "b"
);
split_test!(windows_split_single, PathStyle::Windows, "a", None, "a");
split_test!(
    windows_split_forward_ignored,
    PathStyle::Windows,
    "a/b",
    None,
    "a/b"
);
split_test!(
    windows_split_trailing,
    PathStyle::Windows,
    r"C:\a\",
    Some(r"C:\a\"),
    ""
);
split_test!(windows_split_root, PathStyle::Windows, r"\", Some(r"\"), "");
split_test!(
    windows_split_mixed,
    PathStyle::Windows,
    r"C:\a/b",
    Some(r"C:\"),
    "a/b"
);
split_test!(
    windows_split_double,
    PathStyle::Windows,
    r"a\\b",
    Some(r"a\\"),
    "b"
);

file_name_test!(
    unix_file_name_simple,
    PathStyle::Unix,
    "a/b/c.txt",
    Some("c.txt")
);
file_name_test!(
    unix_file_name_no_dir,
    PathStyle::Unix,
    "file.rs",
    Some("file.rs")
);
file_name_test!(unix_file_name_trailing, PathStyle::Unix, "a/b/", Some("b"));
file_name_test!(unix_file_name_root, PathStyle::Unix, "/", None);
file_name_test!(unix_file_name_empty, PathStyle::Unix, "", None);
file_name_test!(unix_file_name_dot, PathStyle::Unix, ".", None);
file_name_test!(unix_file_name_dotdot, PathStyle::Unix, "..", None);
file_name_test!(
    unix_file_name_nested_dot,
    PathStyle::Unix,
    "a/./b",
    Some("b")
);
file_name_test!(
    windows_file_name_drive,
    PathStyle::Windows,
    r"C:\a\b.txt",
    Some("b.txt")
);
file_name_test!(
    windows_file_name_forward,
    PathStyle::Windows,
    "C:/a/b.txt",
    Some("b.txt")
);
file_name_test!(
    windows_file_name_drive_root,
    PathStyle::Windows,
    r"C:\",
    None
);
file_name_test!(
    windows_file_name_unc,
    PathStyle::Windows,
    r"\\server\share\file",
    Some("file")
);
file_name_test!(
    windows_file_name_unc_root,
    PathStyle::Windows,
    r"\\server\share",
    None
);
file_name_test!(
    windows_file_name_device,
    PathStyle::Windows,
    r"\\.\device\file",
    Some("file")
);
file_name_test!(
    windows_file_name_verbatim,
    PathStyle::Windows,
    r"\\?\C:\a\b",
    Some("b")
);
file_name_test!(
    windows_file_name_trailing_dot,
    PathStyle::Windows,
    r"a\b\.",
    Some("b")
);
file_name_test!(
    windows_file_name_dotdot,
    PathStyle::Windows,
    r"a\b\..",
    None
);
file_name_test!(windows_file_name_empty, PathStyle::Windows, "", None);
file_name_test!(windows_file_name_root, PathStyle::Windows, r"\", None);

parent_test!(unix_parent_simple, PathStyle::Unix, "/a/b", Some("/a"));
parent_test!(unix_parent_nested, PathStyle::Unix, "a/b/c", Some("a/b"));
parent_test!(unix_parent_single, PathStyle::Unix, "a", Some(""));
parent_test!(unix_parent_root_file, PathStyle::Unix, "/a", Some("/"));
parent_test!(unix_parent_root, PathStyle::Unix, "/", None);
parent_test!(unix_parent_empty, PathStyle::Unix, "", None);
parent_test!(unix_parent_trailing, PathStyle::Unix, "a/b/", Some("a"));
parent_test!(unix_parent_dot, PathStyle::Unix, "a/.", Some(""));
parent_test!(unix_parent_dot_segment, PathStyle::Unix, "a/./b", Some("a"));
parent_test!(
    windows_parent_nested,
    PathStyle::Windows,
    r"C:\a\b\c",
    Some(r"C:\a\b")
);
parent_test!(
    windows_parent_drive_dir,
    PathStyle::Windows,
    r"C:\a\b",
    Some(r"C:\a")
);
parent_test!(
    windows_parent_drive_child,
    PathStyle::Windows,
    r"C:\a",
    Some(r"C:\")
);
parent_test!(windows_parent_drive_root, PathStyle::Windows, r"C:\", None);
parent_test!(
    windows_parent_forward_drive,
    PathStyle::Windows,
    "C:/a/b",
    Some("C:/a")
);
parent_test!(
    windows_parent_relative,
    PathStyle::Windows,
    r"a\b\c",
    Some(r"a\b")
);
parent_test!(
    windows_parent_relative_single,
    PathStyle::Windows,
    r"a\b",
    Some("a")
);
parent_test!(windows_parent_no_dir, PathStyle::Windows, "a", Some(""));
parent_test!(
    windows_parent_rooted,
    PathStyle::Windows,
    r"\a\b",
    Some(r"\a")
);
parent_test!(
    windows_parent_rooted_child,
    PathStyle::Windows,
    r"\a",
    Some(r"\")
);
parent_test!(
    windows_parent_unc_share,
    PathStyle::Windows,
    r"\\server\share\a",
    Some(r"\\server\share\")
);
parent_test!(
    windows_parent_unc_deep,
    PathStyle::Windows,
    r"\\server\share\a\b",
    Some(r"\\server\share\a")
);
parent_test!(
    windows_parent_drive_relative,
    PathStyle::Windows,
    r"C:foo",
    Some("C:")
);
parent_test!(
    windows_parent_dot_suffix,
    PathStyle::Windows,
    r"a\b\.",
    Some("a")
);
parent_test!(
    windows_parent_verbatim_drive,
    PathStyle::Windows,
    r"\\?\C:\a\b",
    Some(r"\\?\C:\a")
);
parent_test!(windows_parent_empty, PathStyle::Windows, "", None);

strip_prefix_test!(
    unix_strip_deep,
    PathStyle::Unix,
    "/a/b/c/d",
    "/a/b",
    Some("c/d")
);
strip_prefix_test!(
    unix_strip_root_child,
    PathStyle::Unix,
    "/a/b/c",
    "/a",
    Some("b/c")
);
strip_prefix_test!(unix_strip_root, PathStyle::Unix, "/a/b", "/", Some("a/b"));
strip_prefix_test!(unix_strip_equal, PathStyle::Unix, "/a/b", "/a/b", Some(""));
strip_prefix_test!(
    unix_strip_trailing_parent,
    PathStyle::Unix,
    "/a/b/c",
    "/a/b/",
    Some("c")
);
strip_prefix_test!(unix_strip_too_long, PathStyle::Unix, "/a/b", "/a/b/c", None);
strip_prefix_test!(
    unix_strip_partial_component,
    PathStyle::Unix,
    "/a/bc",
    "/a/b",
    None
);
strip_prefix_test!(
    unix_strip_relative,
    PathStyle::Unix,
    "a/b/c",
    "a/b",
    Some("c")
);
strip_prefix_test!(
    unix_strip_relative_root,
    PathStyle::Unix,
    "a/b",
    "a",
    Some("b")
);
strip_prefix_test!(
    unix_strip_relative_equal,
    PathStyle::Unix,
    "a/b",
    "a/b",
    Some("")
);
strip_prefix_test!(
    unix_strip_empty_parent_relative,
    PathStyle::Unix,
    "a/b",
    "",
    Some("a/b")
);
strip_prefix_test!(
    unix_strip_slash_mismatch,
    PathStyle::Unix,
    "/a/b",
    r"\a",
    None
);
strip_prefix_test!(
    windows_strip_simple,
    PathStyle::Windows,
    r"C:\a\b\c",
    r"C:\a",
    Some("b/c")
);
strip_prefix_test!(
    windows_strip_equal,
    PathStyle::Windows,
    r"C:\a\b",
    r"C:\a\b",
    Some("")
);
strip_prefix_test!(
    windows_strip_drive_root,
    PathStyle::Windows,
    r"C:\a\b",
    r"C:\",
    Some("a/b")
);
strip_prefix_test!(
    windows_strip_case_drive,
    PathStyle::Windows,
    r"c:\a\b",
    r"C:\a",
    Some("b")
);
strip_prefix_test!(
    windows_strip_slash_trail,
    PathStyle::Windows,
    r"C:\a\b",
    r"C:\a\\",
    None
);
strip_prefix_test!(
    windows_strip_single_trail,
    PathStyle::Windows,
    r"C:\a\b",
    r"C:\a\",
    Some("b")
);
strip_prefix_test!(
    windows_strip_forward_trail,
    PathStyle::Windows,
    r"C:\a\b",
    "C:\\a/",
    Some("b")
);
strip_prefix_test!(
    windows_strip_case_component,
    PathStyle::Windows,
    r"C:\A\b",
    r"C:\a",
    None
);
strip_prefix_test!(
    windows_strip_different_drive,
    PathStyle::Windows,
    r"D:\a\b",
    r"C:\a",
    None
);
strip_prefix_test!(
    windows_strip_partial,
    PathStyle::Windows,
    r"C:\ab\c",
    r"C:\a",
    None
);
strip_prefix_test!(
    windows_strip_relative,
    PathStyle::Windows,
    r"a\b\c",
    r"a\b",
    Some("c")
);
strip_prefix_test!(
    windows_strip_empty_parent_relative,
    PathStyle::Windows,
    r"a\b",
    "",
    Some("a/b")
);

rel_new_test!(rel_new_plain, PathStyle::Unix, "a/b/c", "a/b/c");
rel_new_test!(rel_new_empty, PathStyle::Unix, "", "");
rel_new_test!(rel_new_dot_prefix, PathStyle::Unix, "./a/b", "a/b");
rel_new_test!(rel_new_cur_dir, PathStyle::Unix, "a/./b", "a/b");
rel_new_test!(rel_new_parent_dir, PathStyle::Unix, "a/b/../c", "a/c");
rel_new_test!(rel_new_parent_to_empty, PathStyle::Unix, "a/..", "");
rel_new_test!(rel_new_double_slash, PathStyle::Unix, "a//b", "a/b");
rel_new_test!(rel_new_trailing_slash, PathStyle::Unix, "a/b/", "a/b");
rel_new_test!(rel_new_many_trailing, PathStyle::Unix, "a/b///", "a/b");
rel_new_test!(
    rel_new_backslash_literal_unix,
    PathStyle::Unix,
    r"a\b",
    r"a\b"
);
rel_new_test!(
    rel_new_windows_backslash,
    PathStyle::Windows,
    r"a\b\c",
    "a/b/c"
);
rel_new_test!(
    rel_new_windows_dot_prefix,
    PathStyle::Windows,
    r".\a\b",
    "a/b"
);
rel_new_test!(
    rel_new_windows_mixed_dot_prefix,
    PathStyle::Windows,
    "./.\\a\\b",
    "a/b"
);
rel_new_test!(
    rel_new_windows_parent,
    PathStyle::Windows,
    r"a\b\..\c",
    "a/c"
);
rel_new_test!(
    rel_new_windows_trailing,
    PathStyle::Windows,
    r"a\b\\",
    "a/b"
);
rel_new_test!(
    rel_new_windows_drive_no_slash,
    PathStyle::Windows,
    "C:a",
    "C:a"
);
rel_new_test!(rel_new_unix_drive_like, PathStyle::Unix, "C:/a", "C:/a");
rel_new_test!(
    rel_new_hidden_file,
    PathStyle::Unix,
    ".gitignore",
    ".gitignore"
);
rel_new_test!(
    rel_new_double_dot_name,
    PathStyle::Unix,
    "..foo/bar",
    "..foo/bar"
);
rel_new_test!(
    rel_new_unicode,
    PathStyle::Unix,
    "über/café.rs",
    "über/café.rs"
);
rel_new_test!(rel_new_spaces, PathStyle::Unix, "a b/c d", "a b/c d");

rel_new_err_test!(rel_new_err_unix_absolute, PathStyle::Unix, "/a/b");
rel_new_err_test!(rel_new_err_unix_root, PathStyle::Unix, "/");
rel_new_err_test!(rel_new_err_unix_double_root, PathStyle::Unix, "//a");
rel_new_err_test!(rel_new_err_unix_leading_parent, PathStyle::Unix, "../a");
rel_new_err_test!(rel_new_err_unix_escape, PathStyle::Unix, "a/../../b");
rel_new_err_test!(rel_new_err_unix_dotdot_only, PathStyle::Unix, "..");
rel_new_err_test!(rel_new_err_windows_absolute_slash, PathStyle::Windows, "/a");
rel_new_err_test!(
    rel_new_err_windows_absolute_backslash,
    PathStyle::Windows,
    r"\a"
);
rel_new_err_test!(rel_new_err_windows_drive, PathStyle::Windows, r"C:\a");
rel_new_err_test!(rel_new_err_windows_drive_slash, PathStyle::Windows, "C:/a");
rel_new_err_test!(rel_new_err_windows_escape, PathStyle::Windows, r"a\..\..\b");
rel_new_err_test!(
    rel_new_err_windows_leading_parent,
    PathStyle::Windows,
    r"..\a"
);

rel_method_test!(rel_method_single, "a", Some("a"), Some(""), 1);
rel_method_test!(rel_method_nested, "a/b/c", Some("c"), Some("a/b"), 3);
rel_method_test!(rel_method_empty, "", None, None, 0);
rel_method_test!(
    rel_method_unicode,
    "über/café",
    Some("café"),
    Some("über"),
    2
);
rel_method_test!(
    rel_method_file_extension_name,
    "src/lib.rs",
    Some("lib.rs"),
    Some("src"),
    2
);

rel_order_test!(rel_order_folders, "a", "a/b", Ordering::Less);
rel_order_test!(rel_order_siblings, "a/b", "a/c", Ordering::Less);
rel_order_test!(rel_order_component_prefix, "a", "a-b", Ordering::Less);
rel_order_test!(rel_order_deep, "a/b/c", "a/b/c/d", Ordering::Less);
rel_order_test!(rel_order_equal, "a/b", "a/b", Ordering::Equal);
rel_order_test!(rel_order_greater, "z", "a", Ordering::Greater);

#[test]
fn rel_path_from_unix_str_rejects_non_normalized() {
    assert_eq!(RelPath::from_unix_str("./a").unwrap().as_unix_str(), "a");
    assert_eq!(RelPath::from_unix_str("a/").unwrap().as_unix_str(), "a");
    assert!(RelPath::from_unix_str("a/./b").is_err());
    assert!(RelPath::from_unix_str("a/../b").is_err());
    assert!(RelPath::from_unix_str("/a").is_err());
    assert_eq!(RelPath::from_unix_str("a/b").unwrap().as_unix_str(), "a/b");
}

#[test]
fn rel_path_try_from_and_into() {
    let borrowed: &RelPath = "a/b".try_into().unwrap();
    assert_eq!(borrowed.as_unix_str(), "a/b");
    let accepted: Result<&RelPath, _> = "./a".try_into();
    assert_eq!(accepted.unwrap().as_unix_str(), "a");
    let owned: RelPathBuf = "a/./b".try_into().unwrap();
    assert_eq!(owned.as_unix_str(), "a/b");
}

#[test]
fn rel_path_display_and_debug() {
    let path = rel_path("a/b");
    assert_eq!(format!("{path}"), "a/b");
    assert_eq!(format!("{path:?}"), "\"a/b\"");
    let owned = rel_path_buf("x/y");
    assert_eq!(format!("{owned}"), "x/y");
    assert_eq!(format!("{owned:?}"), "\"x/y\"");
}

#[test]
fn rel_path_display_styles() {
    let path = rel_path("a/b");
    assert_eq!(path.display(PathStyle::Unix), "a/b");
    assert_eq!(path.display(PathStyle::Windows), "a\\b");
    let single = rel_path("single");
    assert_eq!(single.display(PathStyle::Windows), "single");
    assert_eq!(single.display(PathStyle::Unix), "single");
}

#[test]
fn rel_path_file_stem_and_extension() {
    assert_eq!(rel_path("src/lib.rs").file_stem(), Some("lib"));
    assert_eq!(rel_path("src/lib.rs").extension(), Some("rs"));
    assert_eq!(
        rel_path("src/archive.tar.gz").file_stem(),
        Some("archive.tar")
    );
    assert_eq!(rel_path("src/archive.tar.gz").extension(), Some("gz"));
    assert_eq!(rel_path("src/Makefile").file_stem(), Some("Makefile"));
    assert_eq!(rel_path("src/Makefile").extension(), None);
    assert_eq!(rel_path(".gitignore").file_stem(), Some(".gitignore"));
    assert_eq!(rel_path(".gitignore").extension(), None);
    assert_eq!(RelPath::empty().file_stem(), None);
    assert_eq!(RelPath::empty().extension(), None);
}

#[test]
fn rel_path_ancestors_full_and_reverse() {
    let path = rel_path("a/b/c/d");
    assert_eq!(
        path.ancestors()
            .map(RelPath::as_unix_str)
            .collect::<Vec<_>>(),
        vec!["a/b/c/d", "a/b/c", "a/b", "a", ""]
    );
    assert_eq!(
        path.ancestors()
            .rev()
            .map(RelPath::as_unix_str)
            .collect::<Vec<_>>(),
        vec!["", "a", "a/b", "a/b/c", "a/b/c/d"]
    );
}

#[test]
fn rel_path_components_and_rest() {
    let path = rel_path("a/b/c");
    let mut components = path.components();
    assert_eq!(components.next(), Some("a"));
    assert_eq!(components.rest().as_unix_str(), "b/c");
    assert_eq!(components.next_back(), Some("c"));
    assert_eq!(components.collect::<Vec<_>>(), vec!["b"]);
}

#[test]
fn rel_path_starts_ends_and_descendant() {
    let path = rel_path("a/b/c");
    assert!(path.starts_with(rel_path("a")));
    assert!(path.starts_with(rel_path("a/b")));
    assert!(path.starts_with(RelPath::empty()));
    assert!(!path.starts_with(rel_path("a/bc")));
    assert!(path.ends_with(rel_path("c")));
    assert!(path.ends_with(rel_path("b/c")));
    assert!(path.ends_with(RelPath::empty()));
    assert!(!path.ends_with(rel_path("bc")));
    assert!(path.is_descendant_of(rel_path("a")));
    assert!(path.is_descendant_of(rel_path("a/b")));
    assert!(!path.is_descendant_of(rel_path("a/b/c")));
    assert!(!path.is_descendant_of(RelPath::empty()));
}

#[test]
fn rel_path_strip_prefix_variants() {
    let path = rel_path("a/b/c");
    assert_eq!(path.strip_prefix(rel_path("a")).unwrap(), rel_path("b/c"));
    assert_eq!(
        path.strip_prefix(rel_path("a/b/c")).unwrap(),
        RelPath::empty()
    );
    assert_eq!(path.strip_prefix(RelPath::empty()).unwrap(), path);
    assert!(path.strip_prefix(rel_path("a/b/c/d")).is_err());
    assert!(path.strip_prefix(rel_path("ab")).is_err());
    assert!(path.strip_prefix(rel_path("a/c")).is_err());
}

#[test]
fn rel_path_last_n_components() {
    let path = rel_path("a/b/c/d");
    assert_eq!(path.last_n_components(1).unwrap(), rel_path("d"));
    assert_eq!(path.last_n_components(2).unwrap(), rel_path("c/d"));
    assert_eq!(path.last_n_components(4).unwrap(), path);
    assert_eq!(path.last_n_components(0).unwrap(), RelPath::empty());
    assert_eq!(path.last_n_components(5), None);
    assert_eq!(RelPath::empty().last_n_components(1), None);
}

#[test]
fn rel_path_join_variants() {
    assert_eq!(rel_path("a").join(rel_path("b")).as_unix_str(), "a/b");
    assert_eq!(RelPath::empty().join(rel_path("b")).as_unix_str(), "b");
    assert_eq!(rel_path("a").join(RelPath::empty()).as_unix_str(), "a");
    assert_eq!(RelPath::empty().join(RelPath::empty()).as_unix_str(), "");
    assert_eq!(
        rel_path("a/b").join(rel_path("c/d")).as_unix_str(),
        "a/b/c/d"
    );
}

#[test]
fn rel_path_buf_push_pop_and_clear() {
    let mut path = RelPathBuf::new();
    assert!(path.is_empty());
    path.push(RelPath::empty());
    assert!(path.is_empty());
    path.push(rel_path("a"));
    path.push(rel_path("b/c"));
    assert_eq!(path.as_unix_str(), "a/b/c");
    assert!(path.pop());
    assert_eq!(path.as_unix_str(), "a/b");
    assert!(path.pop());
    assert_eq!(path.as_unix_str(), "a");
    assert!(path.pop());
    assert_eq!(path.as_unix_str(), "");
    assert!(!path.pop());
}

#[test]
fn rel_path_buf_push_component_rules() {
    let mut path = RelPathBuf::new();
    path.push_component("a").unwrap();
    path.push_component("b c").unwrap();
    path.push_component("über").unwrap();
    assert_eq!(path.as_unix_str(), "a/b c/über");
    assert!(path.push_component("").is_err());
    assert!(path.push_component(".").is_err());
    assert!(path.push_component("..").is_err());
    assert!(path.push_component("a/b").is_err());
    assert!(path.push_component("a\\b").is_ok());
    assert_eq!(path.as_unix_str(), "a/b c/über/a\\b");
}

#[test]
fn rel_path_buf_set_extension_variants() {
    let mut path = rel_path_buf("a/b/c.txt");
    assert!(path.set_extension("rs"));
    assert_eq!(path.as_unix_str(), "a/b/c.rs");
    let mut archive = rel_path_buf("dir/file.tar.gz");
    assert!(archive.set_extension("zip"));
    assert_eq!(archive.as_unix_str(), "dir/file.tar.zip");
    let mut extensionless = rel_path_buf("dir/file");
    assert!(extensionless.set_extension("md"));
    assert_eq!(extensionless.as_unix_str(), "dir/file.md");
    let mut empty = RelPathBuf::new();
    assert!(!empty.set_extension("rs"));
}

#[test]
fn rel_path_conversions_and_borrowing() {
    let owned = rel_path_buf("a/b");
    let borrowed: &RelPath = &owned;
    assert_eq!(borrowed.as_unix_str(), "a/b");
    let std_path: &Path = borrowed.as_ref();
    assert_eq!(std_path, Path::new("a/b"));
    let owned_path: &Path = owned.as_ref();
    assert_eq!(owned_path, Path::new("a/b"));
    let arc = owned.as_rel_path().into_arc();
    assert_eq!(&*arc, borrowed);
    let arc_from_buf: Arc<RelPath> = owned.clone().into();
    assert_eq!(&*arc_from_buf, borrowed);
    assert_eq!(owned.as_rel_path(), borrowed);
    assert_eq!(*borrowed, owned);
    assert_eq!(borrowed.as_unix_str(), "a/b");
    assert_eq!(rel_path("a/b").to_owned(), owned);
}

#[test]
fn rel_path_empty_arc_is_stable() {
    let a = RelPath::empty_arc();
    let b = RelPath::empty_arc();
    assert!(Arc::ptr_eq(&a, &b));
    assert!(a.is_empty());
}

#[test]
fn rel_path_absolutize() {
    let base = abs_path("/repo");
    assert_eq!(
        rel_path("src/main.rs").absolutize(&base).as_str(),
        "/repo/src/main.rs"
    );
    assert_eq!(base.join_rel_path(rel_path("a/b")).as_str(), "/repo/a/b");
}

#[test]
fn rel_path_to_rel_path_buf() {
    let borrowed = rel_path("a/b");
    let owned = borrowed.to_rel_path_buf();
    assert_eq!(owned.as_unix_str(), "a/b");
}

normalize_path_test!(norm_path_identity, "a/b", "a/b");
normalize_path_test!(norm_path_cur, "a/./b", "a/b");
normalize_path_test!(norm_path_parent, "a/b/../c", "a/c");
normalize_path_test!(norm_path_parent_to_root, "a/b/../..", "");
normalize_path_test!(norm_path_empty, "", "");
normalize_path_test!(norm_path_root_identity, "/a/b", "/a/b");
normalize_path_test!(norm_path_root_parent, "/a/../../b", "/b");
normalize_path_test!(norm_path_repeated_sep, "/a//b", "/a/b");
normalize_path_test!(norm_path_dot_after_root, "/./a", "/a");
normalize_path_test!(norm_path_deep, "a/b/c/../../d/e", "a/d/e");

abs_test!(abs_simple, "/a/b", Some("b"), Some("/a"), 3);
abs_test!(abs_root_child, "/a", Some("a"), Some("/"), 2);
abs_test!(abs_nested, "/a/b/c/d", Some("d"), Some("/a/b/c"), 5);
abs_test!(abs_unicode, "/über/café", Some("café"), Some("/über"), 3);
abs_test!(abs_spaces, "/a b/c d", Some("c d"), Some("/a b"), 3);

#[test]
fn abs_path_rejects_relative() {
    assert!(AbsPath::new(Path::new("a/b")).is_err());
    assert!(AbsPath::new(Path::new("")).is_err());
    assert!(AbsPathBuf::new("a/b").is_err());
}

#[test]
fn abs_path_join_and_prefix() {
    let base = abs_path("/repo");
    let root = abs_path("/repo");
    let other = abs_path("/other");
    assert_eq!(base.join("src").as_str(), "/repo/src");
    assert_eq!(
        base.join_rel_path(rel_path("src/lib.rs")).as_str(),
        "/repo/src/lib.rs"
    );
    assert!(base.starts_with(&root));
    assert!(!base.starts_with(&other));
    assert!(base.ends_with(rel_path("repo")));
}

#[test]
fn abs_path_descendant_and_strip_prefix() {
    let root = abs_path("/repo");
    let nested = abs_path("/repo/src/main.rs");
    assert!(nested.is_descendant_of(&root));
    assert!(!root.is_descendant_of(&root));
    assert!(!root.is_descendant_of(&nested));
    assert_eq!(
        nested.strip_prefix(&root).unwrap().as_ref(),
        rel_path("src/main.rs")
    );
    assert_eq!(
        nested.strip_prefix(&nested).unwrap().as_ref(),
        RelPath::empty()
    );
    assert!(root.strip_prefix(&nested).is_none());
}

#[test]
fn abs_path_buf_push_and_std_conversion() {
    let mut path = abs_path("/repo");
    path.push("src");
    path.push("main.rs");
    assert_eq!(path.as_str(), "/repo/src/main.rs");
    let converted: PathBuf = path.clone().into();
    assert_eq!(converted, PathBuf::from("/repo/src/main.rs"));
    let owned = path.to_abs_path_buf();
    assert_eq!(owned, path);
    let original: &AbsPath = path.as_ref();
    let back: &AbsPath = owned.as_ref();
    assert_eq!(original, back);
    assert_eq!(path.as_std_path(), Path::new("/repo/src/main.rs"));
}

#[test]
fn abs_path_arc_and_rc_conversion() {
    let path = abs_path("/repo/file.rs");
    let arc: Arc<AbsPath> = Arc::from(&*path);
    assert_eq!(arc.as_str(), "/repo/file.rs");
    let rc: std::rc::Rc<AbsPath> = std::rc::Rc::from(&*path);
    assert_eq!(rc.as_str(), "/repo/file.rs");
}

#[test]
fn abs_path_display() {
    let path = abs_path("/tmp/test");
    assert_eq!(path.display().to_string(), "/tmp/test");
    assert_eq!(format!("{path}"), "/tmp/test");
}

#[test]
fn path_ext_to_rel_path_buf() {
    use crate::PathExt;
    let relative = Path::new("a/b").to_rel_path_buf().unwrap();
    assert_eq!(relative.as_unix_str(), "a/b");
    assert!(Path::new("/a/b").to_rel_path_buf().is_err());
}

#[test]
fn rel_path_buf_default_and_ord() {
    assert_eq!(RelPathBuf::default(), RelPathBuf::new());
    assert!(rel_path_buf("a") < rel_path_buf("a/b"));
    assert!(rel_path_buf("a/b") < rel_path_buf("a/c"));
}

#[test]
fn path_style_strip_prefix_borrowed_vs_owned() {
    let stripped = PathStyle::Unix
        .strip_prefix(Path::new("/a/b/c"), Path::new("/a"))
        .unwrap();
    assert_eq!(stripped.as_ref().as_unix_str(), "b/c");
    let empty = PathStyle::Unix
        .strip_prefix(Path::new("/a"), Path::new("/a"))
        .unwrap();
    assert!(empty.is_empty());
}
