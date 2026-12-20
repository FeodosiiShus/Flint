use std::path::PathBuf;

use project::DirectoryItem;
use settings::ProjectPanelSortMode;
use util::paths::PathStyle;

use crate::{get_dir_and_suffix, path_candidates};

macro_rules! unix_split_case {
    ($name:ident, $query:expr, $dir:expr, $suffix:expr) => {
        #[test]
        fn $name() {
            let (dir, suffix) = get_dir_and_suffix($query.to_string(), PathStyle::Unix);
            assert_eq!(dir, $dir);
            assert_eq!(suffix, $suffix);
        }
    };
}

unix_split_case!(unix_split_empty, "", "/", "");
unix_split_case!(unix_split_root, "/", "/", "");
unix_split_case!(unix_split_root_child, "/Use", "/", "Use");
unix_split_case!(unix_split_single_level, "/Users", "/", "Users");
unix_split_case!(
    unix_split_nested_partial,
    "/Users/Junkui/Docum",
    "/Users/Junkui/",
    "Docum"
);
unix_split_case!(
    unix_split_nested_full,
    "/Users/Junkui/Documents",
    "/Users/Junkui/",
    "Documents"
);
unix_split_case!(
    unix_split_trailing_slash,
    "/Users/Junkui/Documents/",
    "/Users/Junkui/Documents/",
    ""
);
unix_split_case!(unix_split_dot_suffix, "/root/.", "/root/", ".");
unix_split_case!(unix_split_dotdot_suffix, "/root/..", "/root/", "..");
unix_split_case!(
    unix_split_hidden_suffix,
    "/root/.hidden",
    "/root/",
    ".hidden"
);
unix_split_case!(unix_split_relative_dot_slash, "./", "./", "");
unix_split_case!(unix_split_relative_dot, ".", "./", "");
unix_split_case!(unix_split_relative_dot_prefix, "./main.rs", "./", "main.rs");
unix_split_case!(unix_split_relative_dotdot, "..", "../", "");
unix_split_case!(unix_split_relative_dotdot_slash, "../", "../", "");
unix_split_case!(unix_split_relative_dotdot_path, "../src", "../", "src");
unix_split_case!(unix_split_double_slash, "//", "/", "");
unix_split_case!(unix_split_double_slash_child, "//root", "/", "root");
unix_split_case!(unix_split_adjacent_slashes, "/root//file", "/root/", "file");
unix_split_case!(unix_split_triple_slash, "/a///b", "/a//", "b");
unix_split_case!(unix_split_colon_name, "/root/a:b", "/root/", "a:b");
unix_split_case!(unix_split_backslash_kept, "/root/a\\b", "/root/", "a\\b");
unix_split_case!(
    unix_split_space_in_name,
    "/root/my file",
    "/root/",
    "my file"
);
unix_split_case!(
    unix_split_space_in_dir,
    "/my root/file",
    "/my root/",
    "file"
);
unix_split_case!(
    unix_split_trailing_spaces,
    "/root/file  ",
    "/root/",
    "file  "
);
unix_split_case!(unix_split_leading_spaces, "   /root", "   /", "root");
unix_split_case!(
    unix_split_unicode_dir,
    "/données/fichier",
    "/données/",
    "fichier"
);
unix_split_case!(unix_split_emoji_name, "/root/🚀", "/root/", "🚀");
unix_split_case!(unix_split_digits, "/123/456", "/123/", "456");
unix_split_case!(unix_split_dash_name, "/root/a-b", "/root/", "a-b");
unix_split_case!(unix_split_underscore_name, "/root/a_b", "/root/", "a_b");
unix_split_case!(
    unix_split_dotfile_in_dir,
    "/.config/zed",
    "/.config/",
    "zed"
);
unix_split_case!(
    unix_split_dot_dir_then_file,
    "/.config/zed/settings.json",
    "/.config/zed/",
    "settings.json"
);
unix_split_case!(unix_split_trailing_dot_dir, "/root/./", "/root/./", "");
unix_split_case!(unix_split_trailing_dotdot_dir, "/root/../", "/root/../", "");
unix_split_case!(unix_split_deep_path, "/a/b/c/d/e/f/g", "/a/b/c/d/e/f/", "g");
unix_split_case!(
    unix_split_tilde_path,
    "~/projects/zed",
    "~/projects/",
    "zed"
);
unix_split_case!(unix_split_tilde_only, "~", "~/", "");
unix_split_case!(unix_split_tilde_slash, "~/", "~/", "");
unix_split_case!(unix_split_multiple_dots_name, "/root/...", "/root/", "...");
unix_split_case!(
    unix_split_file_with_extension,
    "/root/main.rs",
    "/root/",
    "main.rs"
);
unix_split_case!(
    unix_split_file_with_dots,
    "/root/archive.tar.gz",
    "/root/",
    "archive.tar.gz"
);
unix_split_case!(unix_split_only_backslash, "\\", "\\/", "");
unix_split_case!(unix_split_only_colon, ":", ":/", "");
unix_split_case!(unix_split_only_space, " ", " /", "");
unix_split_case!(unix_split_trailing_slashes, "/root//", "/root/", "");
unix_split_case!(
    unix_split_slash_suffix_after_space,
    "/root /x",
    "/root /",
    "x"
);

macro_rules! windows_split_case {
    ($name:ident, $query:expr, $dir:expr, $suffix:expr) => {
        #[test]
        fn $name() {
            let (dir, suffix) = get_dir_and_suffix($query.to_string(), PathStyle::Windows);
            assert_eq!(dir, $dir);
            assert_eq!(suffix, $suffix);
        }
    };
}

windows_split_case!(windows_split_empty, "", "C:\\", "");
windows_split_case!(windows_split_drive_only, "C:", "C:\\", "");
windows_split_case!(windows_split_root_backslash, "C:\\", "C:\\", "");
windows_split_case!(windows_split_root_slash, "C:/", "C:/", "");
windows_split_case!(windows_split_root_child, "C:\\Use", "C:\\", "Use");
windows_split_case!(
    windows_split_nested_partial,
    "C:\\Users\\Junkui\\Docum",
    "C:\\Users\\Junkui\\",
    "Docum"
);
windows_split_case!(
    windows_split_nested_full,
    "C:\\Users\\Junkui\\Documents",
    "C:\\Users\\Junkui\\",
    "Documents"
);
windows_split_case!(
    windows_split_trailing_separator,
    "C:\\Users\\Junkui\\Documents\\",
    "C:\\Users\\Junkui\\Documents\\",
    ""
);
windows_split_case!(windows_split_dot_suffix, "C:\\root\\.", "C:\\root\\", ".");
windows_split_case!(
    windows_split_dotdot_suffix,
    "C:\\root\\..",
    "C:\\root\\",
    ".."
);
windows_split_case!(
    windows_split_hidden_suffix,
    "C:\\root\\.hidden",
    "C:\\root\\",
    ".hidden"
);
windows_split_case!(windows_split_forward_slash_only, "C:/root/", "C:/root/", "");
windows_split_case!(
    windows_split_forward_slash_child,
    "C:/root/Use",
    "C:/root/",
    "Use"
);
windows_split_case!(
    windows_split_mixed_separators,
    "C:\\root/Use",
    "C:\\root/",
    "Use"
);
windows_split_case!(
    windows_split_mixed_reversed,
    "C:/root\\.hidden",
    "C:/root\\",
    ".hidden"
);
windows_split_case!(windows_split_drive_d_only, "D:", "C:\\", "");
windows_split_case!(windows_split_drive_d_root, "D:\\", "D:\\", "");
windows_split_case!(windows_split_drive_d_child, "D:\\work", "D:\\", "work");
windows_split_case!(windows_split_lowercase_drive, "c:\\work", "c:\\", "work");
windows_split_case!(windows_split_relative_three_chars_as_dir, "foo", "foo", "");
windows_split_case!(windows_split_relative_two_chars, "ab", "C:\\", "");
windows_split_case!(windows_split_relative_three_chars, "abc", "abc", "");
windows_split_case!(windows_split_relative_dot, ".", "C:\\", "");
windows_split_case!(windows_split_relative_dotdot, "..", "C:\\", "");
windows_split_case!(
    windows_split_relative_dir_path,
    "root\\file",
    "root\\",
    "file"
);
windows_split_case!(
    windows_split_relative_long_path,
    "Users\\Alice\\file",
    "Users\\Alice\\",
    "file"
);
windows_split_case!(windows_split_leading_backslash, "\\root", "C:\\", "root");
windows_split_case!(windows_split_single_leading_backslash, "\\", "C:\\", "");
windows_split_case!(windows_split_double_backslash, "\\\\", "C:\\", "");
windows_split_case!(windows_split_unc_start, "\\\\server", "C:\\", "server");
windows_split_case!(windows_split_double_slash, "//", "C:\\", "");
windows_split_case!(windows_split_slash_child_short, "/foo", "C:\\", "foo");
windows_split_case!(windows_split_colon_path, "C:foo", "C:foo", "");
windows_split_case!(
    windows_split_trailing_dotdot_sep,
    "C:\\root\\..\\",
    "C:\\root\\..\\",
    ""
);
windows_split_case!(
    windows_split_space_in_dir,
    "C:\\my root\\file",
    "C:\\my root\\",
    "file"
);
windows_split_case!(
    windows_split_space_name,
    "C:\\root\\my file",
    "C:\\root\\",
    "my file"
);
windows_split_case!(
    windows_split_unicode_dir,
    "C:\\données\\fichier",
    "C:\\données\\",
    "fichier"
);
windows_split_case!(windows_split_emoji_name, "C:\\root\\🚀", "C:\\root\\", "🚀");
windows_split_case!(windows_split_digits, "C:\\123\\456", "C:\\123\\", "456");
windows_split_case!(
    windows_split_dash_name,
    "C:\\root\\a-b",
    "C:\\root\\",
    "a-b"
);
windows_split_case!(
    windows_split_underscore_name,
    "C:\\root\\a_b",
    "C:\\root\\",
    "a_b"
);
windows_split_case!(
    windows_split_dotfile_dir,
    "C:\\.config\\zed",
    "C:\\.config\\",
    "zed"
);
windows_split_case!(
    windows_split_deep_path,
    "C:\\a\\b\\c\\d\\e",
    "C:\\a\\b\\c\\d\\",
    "e"
);
windows_split_case!(
    windows_split_file_extension,
    "C:\\root\\main.rs",
    "C:\\root\\",
    "main.rs"
);
windows_split_case!(
    windows_split_double_extension,
    "C:\\root\\archive.tar.gz",
    "C:\\root\\",
    "archive.tar.gz"
);
windows_split_case!(
    windows_split_triple_dots,
    "C:\\root\\...",
    "C:\\root\\",
    "..."
);
windows_split_case!(
    windows_split_trailing_slashes,
    "C:\\root\\\\",
    "C:\\root\\\\",
    ""
);
windows_split_case!(windows_split_adjacent_mixed, "C:\\a//b", "C:\\a//", "b");
windows_split_case!(
    windows_split_drive_child_no_sep,
    "C:\\file.txt",
    "C:\\",
    "file.txt"
);
windows_split_case!(
    windows_split_drive_child_slash,
    "C:/file.txt",
    "C:/",
    "file.txt"
);

fn item(path: &str, is_dir: bool) -> DirectoryItem {
    DirectoryItem {
        path: PathBuf::from(path),
        is_dir,
    }
}

fn candidate_paths(candidates: &[crate::CandidateInfo]) -> Vec<&str> {
    candidates
        .iter()
        .map(|candidate| candidate.path.string.as_str())
        .collect()
}

#[test]
fn path_candidates_empty_without_root_is_empty() {
    let candidates = path_candidates(false, Vec::new(), ProjectPanelSortMode::DirectoriesFirst);
    assert!(candidates.is_empty());
}

#[test]
fn path_candidates_empty_with_root_adds_root_entry() {
    let candidates = path_candidates(true, Vec::new(), ProjectPanelSortMode::DirectoriesFirst);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].path.string, "");
    assert!(candidates[0].is_dir);
    assert_eq!(candidates[0].path.id, 0);
}

#[test]
fn path_candidates_directories_first_orders_dirs_before_files() {
    let children = vec![
        item("c", false),
        item("b", true),
        item("a", false),
        item("d", true),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::DirectoriesFirst);
    assert_eq!(candidate_paths(&candidates), vec!["b", "d", "a", "c"]);
}

#[test]
fn path_candidates_files_first_orders_files_before_dirs() {
    let children = vec![
        item("d", true),
        item("c", false),
        item("b", true),
        item("a", false),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::FilesFirst);
    assert_eq!(candidate_paths(&candidates), vec!["a", "c", "b", "d"]);
}

#[test]
fn path_candidates_mixed_orders_only_by_path() {
    let children = vec![item("c", true), item("a", false), item("b", true)];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::Mixed);
    assert_eq!(candidate_paths(&candidates), vec!["a", "b", "c"]);
}

#[test]
fn path_candidates_root_with_directories_first_places_root_entry_first() {
    let children = vec![item("dir", true), item("file", false)];
    let candidates = path_candidates(true, children, ProjectPanelSortMode::DirectoriesFirst);
    assert_eq!(candidate_paths(&candidates), vec!["", "dir", "file"]);
    assert!(candidates[0].is_dir);
}

#[test]
fn path_candidates_root_with_files_first_still_has_root_entry_first() {
    let children = vec![item("dir", true), item("file", false)];
    let candidates = path_candidates(true, children, ProjectPanelSortMode::FilesFirst);
    assert_eq!(candidate_paths(&candidates), vec!["", "file", "dir"]);
}

#[test]
fn path_candidates_root_with_mixed_keeps_root_entry_first() {
    let children = vec![item("z", true), item("a", false)];
    let candidates = path_candidates(true, children, ProjectPanelSortMode::Mixed);
    assert_eq!(candidate_paths(&candidates), vec!["", "a", "z"]);
}

#[test]
fn path_candidates_ids_are_assigned_sequentially_after_sorting() {
    let children = vec![
        item("c", false),
        item("b", true),
        item("a", false),
        item("d", true),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::DirectoriesFirst);
    let ids: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.path.id)
        .collect();
    assert_eq!(ids, vec![0, 1, 2, 3]);
}

#[test]
fn path_candidates_root_entry_id_is_zero() {
    let children = vec![item("a", true), item("b", false)];
    let candidates = path_candidates(true, children, ProjectPanelSortMode::DirectoriesFirst);
    assert_eq!(candidates[0].path.id, 0);
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.path.id)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
}

#[test]
fn path_candidates_preserve_is_dir_flags() {
    let children = vec![item("a", true), item("b", false)];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::DirectoriesFirst);
    let flags: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.is_dir)
        .collect();
    assert_eq!(flags, vec![true, false]);
}

#[test]
fn path_candidates_assign_ids_matching_their_sorted_positions() {
    let children = vec![item("alpha", false), item("beta", true)];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::Mixed);
    for (index, candidate) in candidates.iter().enumerate() {
        assert_eq!(candidate.path.id, index);
    }
}

#[test]
fn path_candidates_single_directory_stays_single() {
    let candidates = path_candidates(
        false,
        vec![item("only", true)],
        ProjectPanelSortMode::DirectoriesFirst,
    );
    assert_eq!(candidate_paths(&candidates), vec!["only"]);
    assert!(candidates[0].is_dir);
}

#[test]
fn path_candidates_single_file_stays_single() {
    let candidates = path_candidates(
        false,
        vec![item("only.rs", false)],
        ProjectPanelSortMode::FilesFirst,
    );
    assert_eq!(candidate_paths(&candidates), vec!["only.rs"]);
    assert!(!candidates[0].is_dir);
}

#[test]
fn path_candidates_sorting_is_deterministic_regardless_of_input_order() {
    let first = path_candidates(
        false,
        vec![item("b", true), item("a", false), item("c", true)],
        ProjectPanelSortMode::DirectoriesFirst,
    );
    let second = path_candidates(
        false,
        vec![item("c", true), item("b", true), item("a", false)],
        ProjectPanelSortMode::DirectoriesFirst,
    );
    assert_eq!(candidate_paths(&first), candidate_paths(&second));
}

#[test]
fn path_candidates_groups_directories_together_in_directories_first_mode() {
    let children = vec![
        item("a.txt", false),
        item("b", true),
        item("c.txt", false),
        item("d", true),
        item("e.txt", false),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::DirectoriesFirst);
    let flags: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.is_dir)
        .collect();
    assert_eq!(flags, vec![true, true, false, false, false]);
}

#[test]
fn path_candidates_groups_files_together_in_files_first_mode() {
    let children = vec![
        item("a.txt", false),
        item("b", true),
        item("c.txt", false),
        item("d", true),
        item("e.txt", false),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::FilesFirst);
    let flags: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.is_dir)
        .collect();
    assert_eq!(flags, vec![false, false, false, true, true]);
}

#[test]
fn path_candidates_mixed_does_not_group_by_kind() {
    let children = vec![
        item("a", false),
        item("b", true),
        item("c", false),
        item("d", true),
    ];
    let candidates = path_candidates(false, children, ProjectPanelSortMode::Mixed);
    let flags: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.is_dir)
        .collect();
    assert_eq!(flags, vec![false, true, false, true]);
}
