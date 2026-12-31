use crate::{
    PathStyle,
    new_name::{NewNameError, resolve_new_name},
};

const UNIX: PathStyle = PathStyle::Unix;
const WINDOWS: PathStyle = PathStyle::Windows;

#[test]
fn an_absolute_name_is_rejected_not_stripped_to_a_nested_path() {
    for (style, name) in [
        (UNIX, "/tmp/flint-path-qa/sentinel.ts"),
        (UNIX, "/sentinel.ts"),
        (UNIX, "//sentinel.ts"),
        (WINDOWS, r"C:\flint-path-qa\sentinel.ts"),
        (WINDOWS, r"\sentinel.ts"),
    ] {
        assert_eq!(
            resolve_new_name(name, style).err(),
            Some(NewNameError::Absolute),
            "{style:?} {name:?}"
        );
    }
}

#[test]
fn a_name_that_goes_outside_its_directory_is_rejected() {
    for (style, name) in [
        (UNIX, ".."),
        (UNIX, "../sentinel.ts"),
        (UNIX, "a/../../sentinel.ts"),
        (UNIX, "nested/../../sentinel.ts"),
        (WINDOWS, r"..\sentinel.ts"),
    ] {
        assert_eq!(
            resolve_new_name(name, style).err(),
            Some(NewNameError::Escapes),
            "{style:?} {name:?}"
        );
    }
}

#[test]
fn relative_names_resolve_as_before() {
    for (style, name, expected, is_dir, padded) in [
        (UNIX, "sentinel.ts", "sentinel.ts", false, false),
        (
            UNIX,
            "nested/deep/file.rs",
            "nested/deep/file.rs",
            false,
            false,
        ),
        (UNIX, "folder/", "folder", true, false),
        (UNIX, "./file.rs", "file.rs", false, false),
        (UNIX, "a/../b", "b", false, false),
        (UNIX, "a//b", "a/b", false, false),
        (
            UNIX,
            "Кириллица 🎉/файл.txt",
            "Кириллица 🎉/файл.txt",
            false,
            false,
        ),
        (
            WINDOWS,
            r"nested\deep\file.rs",
            "nested/deep/file.rs",
            false,
            false,
        ),
        (WINDOWS, "folder\\", "folder", true, false),
        (UNIX, " file.rs", " file.rs", false, true),
        (UNIX, "file.rs ", "file.rs ", false, true),
    ] {
        let resolved = resolve_new_name(name, style).expect("a relative name resolves");
        assert_eq!(resolved.path.as_unix_str(), expected, "{style:?} {name:?}");
        assert_eq!(resolved.ends_with_separator, is_dir, "{style:?} {name:?}");
        assert_eq!(
            resolved.has_surrounding_whitespace, padded,
            "{style:?} {name:?}"
        );
    }
}

#[test]
fn empty_names_keep_their_message() {
    assert_eq!(resolve_new_name("", UNIX).err(), Some(NewNameError::Empty));
    assert_eq!(
        resolve_new_name("   ", UNIX).err(),
        Some(NewNameError::Empty)
    );
    assert_eq!(resolve_new_name(".", UNIX).err(), Some(NewNameError::Empty));
    // An absolute or escaping name is an error even when padded with spaces.
    assert_eq!(
        resolve_new_name(" /file.rs", UNIX).err(),
        Some(NewNameError::Absolute)
    );
    assert_eq!(
        resolve_new_name(" ../file.rs", UNIX).err(),
        Some(NewNameError::Escapes)
    );
}
