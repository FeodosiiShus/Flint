use std::path::{Path, PathBuf};

use crate::{
    PathExt as _, PathStyle,
    abs_path::{AbsPath, AbsPathBuf, abs_path},
    normalize_path,
    rel_path::{RelPath, RelPathBuf, rel_path, rel_path_buf},
};

const UNIX: PathStyle = PathStyle::Unix;
const WINDOWS: PathStyle = PathStyle::Windows;

#[test]
fn dots_and_repeated_separators_are_normalized_away() {
    let cases = [
        (UNIX, "./", ""),
        (UNIX, "a////b/", "a/b"),
        (UNIX, "a/b/../c", "a/c"),
        (UNIX, "a/../../b", "../b"),
        (UNIX, "/a/../../b", "/b"),
        (UNIX, "///", "/"),
        (UNIX, "a/.../b", "a/.../b"),
        (UNIX, r"a\b", r"a\b"),
        (WINDOWS, "C:", "C:"),
        (WINDOWS, "C:/", r"C:\"),
        (WINDOWS, r"C:a\..\b", "C:b"),
        (WINDOWS, r"\..\..\a", r"\a"),
        (WINDOWS, r"a\..\..\b", r"..\b"),
        (WINDOWS, r"\\server\share\", r"\\server\share\"),
    ];
    for (style, input, expected) in cases {
        assert_eq!(style.normalize(input), expected, "{style:?} {input:?}");
    }

    let cases = [("a/b/../..", ""), ("/a/../../b", "/b"), ("/./a//b", "/a/b")];
    for (input, expected) in cases {
        assert_eq!(
            normalize_path(Path::new(input)),
            PathBuf::from(expected),
            "{input:?}"
        );
    }
}

#[test]
fn what_is_absolute_depends_on_the_path_style() {
    let cases = [
        (UNIX, "/a", true),
        (UNIX, "./a", false),
        (UNIX, "C:/a", false),
        (UNIX, r"\a", false),
        (WINDOWS, r"\a", true),
        (WINDOWS, "c:/a", true),
        (WINDOWS, r"\\server\share", true),
        (WINDOWS, "C:", false),
        (WINDOWS, "C:a", false),
        (WINDOWS, "1:/a", false),
    ];
    for (style, path, absolute) in cases {
        assert_eq!(style.is_absolute(path), absolute, "{style:?} {path:?}");
    }
}

#[test]
fn a_typed_name_must_not_be_absolute_or_leave_its_folder() {
    let absolute = "File or directory name must not be an absolute path.";
    let escapes = "File or directory name must not leave its folder with “..”.";
    let cases = [
        (UNIX, "/tmp/flint-path-qa/sentinel.ts", Some(absolute)),
        (UNIX, "/", Some(absolute)),
        (UNIX, "//server/share", Some(absolute)),
        (UNIX, "src/../sentinel.ts", None),
        (UNIX, "../sentinel.ts", Some(escapes)),
        (UNIX, "src/../../sentinel.ts", Some(escapes)),
        (UNIX, "..", Some(escapes)),
        (UNIX, "sentinel.ts", None),
        (UNIX, "nested/deep/new.rs", None),
        (UNIX, r"..\sentinel.ts", None),
        (UNIX, "C:/sentinel.ts", None),
        (WINDOWS, r"C:\sentinel.ts", Some(absolute)),
        (WINDOWS, "c:/sentinel.ts", Some(absolute)),
        (WINDOWS, r"\\server\share", Some(absolute)),
        (WINDOWS, r"\sentinel.ts", Some(absolute)),
        (WINDOWS, r"..\sentinel.ts", Some(escapes)),
        (WINDOWS, "src/../sentinel.ts", None),
        (WINDOWS, "C:sentinel.ts", None),
    ];
    for (style, name, expected) in cases {
        assert_eq!(style.entry_name_error(name), expected, "{style:?} {name:?}");
    }
}

#[test]
fn only_a_relative_path_can_be_joined_to_another() {
    let cases = [
        (UNIX, "a/", "b", Some("a/b")),
        (UNIX, "", "b", Some("b")),
        (UNIX, "a", "", Some("a/")),
        (UNIX, "/", "a", Some("/a")),
        (UNIX, "a", "/b", None),
        (WINDOWS, r"C:\a\", "b", Some(r"C:\a\b")),
        (WINDOWS, r"C:\a", r"\b", None),
        (WINDOWS, r"C:\a", "D:/b", None),
    ];
    for (style, left, right, expected) in cases {
        assert_eq!(
            style.join(Path::new(left), Path::new(right)).as_deref(),
            expected,
            "{style:?} {left:?} {right:?}"
        );
    }

    let joined = UNIX.join_path(Path::new("/a/b/.."), Path::new("c/../d"));
    assert_eq!(joined.ok(), Some(PathBuf::from("/a/d")));
    assert!(UNIX.join_path(Path::new("/a"), Path::new("/b")).is_err());
    assert!(
        UNIX.join_path_preserving_components(Path::new("/a"), Path::new("/b"))
            .is_err()
    );
}

#[test]
fn a_typed_path_is_split_into_its_directory_and_the_rest() {
    let cases = [
        (UNIX, "a/b/c", Some("a/b/"), "c"),
        (UNIX, "a", None, "a"),
        (UNIX, "a/", Some("a/"), ""),
        (UNIX, "/", Some("/"), ""),
        (WINDOWS, r"C:\a\b", Some(r"C:\a\"), "b"),
        (WINDOWS, r"C:\a/b", Some(r"C:\"), "a/b"),
    ];
    for (style, path, directory, rest) in cases {
        assert_eq!(style.split(path), (directory, rest), "{style:?} {path:?}");
    }
}

#[test]
fn a_windows_prefix_ignores_the_case_of_the_drive_only() {
    let cases = [
        (r"c:\a\b", r"C:\a", Some("b")),
        (r"C:\A\b", r"C:\a", None),
        (r"D:\a\b", r"C:\a", None),
    ];
    for (child, parent, expected) in cases {
        let stripped = WINDOWS.strip_prefix(Path::new(child), Path::new(parent));
        assert_eq!(
            stripped.as_deref().map(RelPath::as_unix_str),
            expected,
            "{child:?} {parent:?}"
        );
    }
}

#[test]
fn a_relative_path_cannot_leave_its_root() {
    for (style, path) in [
        (UNIX, ".."),
        (UNIX, "../a"),
        (UNIX, "a/../../b"),
        (WINDOWS, r"..\a"),
        (WINDOWS, r"a\..\..\b"),
    ] {
        assert!(RelPath::new(Path::new(path), style).is_err(), "{path:?}");
    }
    for path in ["a/./b", "a/../b", "/a"] {
        assert!(RelPath::from_unix_str(path).is_err(), "{path:?}");
    }

    let mut path = RelPathBuf::new();
    assert!(path.push_component("b c").is_ok());
    for component in ["", ".", "..", "a/b"] {
        assert!(path.push_component(component).is_err(), "{component:?}");
    }
    assert_eq!(path.as_unix_str(), "b c");
}

#[test]
fn relative_paths_are_compared_component_by_component() {
    assert!(rel_path("a") < rel_path("a/b"));
    assert!(rel_path("a/b") < rel_path("a-b"));

    let path = rel_path("a/b/c");
    assert!(path.starts_with(rel_path("a/b")));
    assert!(!path.starts_with(rel_path("a/bc")));
    assert!(path.is_descendant_of(rel_path("a")));
    assert!(!path.is_descendant_of(path));
    assert!(!path.is_descendant_of(RelPath::empty()));
    assert_eq!(path.strip_prefix(rel_path("a")).ok(), Some(rel_path("b/c")));
    assert!(path.strip_prefix(rel_path("ab")).is_err());
    assert_eq!(path.last_n_components(2), Some(rel_path("b/c")));
    assert_eq!(path.last_n_components(4), None);
}

#[test]
fn a_relative_path_is_taken_apart_and_put_together() {
    let cases = [
        ("src/archive.tar.gz", Some("archive.tar"), Some("gz")),
        ("src/Makefile", Some("Makefile"), None),
        (".gitignore", Some(".gitignore"), None),
        ("", None, None),
    ];
    for (path, stem, extension) in cases {
        assert_eq!(rel_path(path).file_stem(), stem, "{path:?}");
        assert_eq!(rel_path(path).extension(), extension, "{path:?}");
    }

    assert_eq!(rel_path("a").join(RelPath::empty()).as_unix_str(), "a");
    assert_eq!(RelPath::empty().join(rel_path("b")).as_unix_str(), "b");
    assert_eq!(rel_path("a/b").display(WINDOWS), r"a\b");

    assert_eq!(format!("{:?}", rel_path("a/b")), "\"a/b\"");
    let converted = Path::new("a/b").to_rel_path_buf();
    assert_eq!(converted.ok(), Some(rel_path_buf("a/b")));

    let mut path = rel_path_buf("a");
    path.push(rel_path("b/c"));
    assert_eq!(path.as_unix_str(), "a/b/c");
}

#[test]
fn an_absolute_path_knows_its_parents_and_descendants() {
    for path in ["a/b", ""] {
        assert!(AbsPath::new(Path::new(path)).is_err(), "{path:?}");
    }
    assert!(AbsPathBuf::new("a/b").is_err());

    let root = abs_path("/repo");
    let nested = root.join_rel_path(rel_path("src/main.rs"));
    assert_eq!(nested.as_str(), "/repo/src/main.rs");
    assert_eq!(nested.file_name(), Some("main.rs"));
    assert_eq!(nested.parent().map(AbsPath::as_str), Some("/repo/src"));
    assert_eq!(nested.ancestors().count(), 4);
    assert!(nested.is_descendant_of(&root));
    assert!(!root.is_descendant_of(&root));
    assert_eq!(
        nested.strip_prefix(&root).as_deref(),
        Some(rel_path("src/main.rs"))
    );
    assert!(root.strip_prefix(&nested).is_none());
}
