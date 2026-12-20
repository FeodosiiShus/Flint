use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use client::proto;
use settings::WorktreeId;
use util::{
    path_list::PathList,
    rel_path::{RelPath, rel_path},
};

use crate::{InlayId, ProjectGroupKey, ProjectPath, ResolvedPath, path_suffix};

macro_rules! path_suffix_case {
    ($name:ident, $path:expr, $detail:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(path_suffix(Path::new($path), $detail), $expected);
        }
    };
}

path_suffix_case!(suffix_root_only, "/", 0, "");
path_suffix_case!(suffix_root_detail_high, "/", 5, "");
path_suffix_case!(suffix_empty_path, "", 0, "");
path_suffix_case!(suffix_empty_path_detail_high, "", 3, "");
path_suffix_case!(suffix_current_dir, ".", 0, "");
path_suffix_case!(suffix_parent_dir, "..", 0, "");
path_suffix_case!(suffix_single_component, "project", 0, "project");
path_suffix_case!(suffix_single_component_high_detail, "project", 9, "project");
path_suffix_case!(
    suffix_absolute_detail_zero,
    "/home/user/project",
    0,
    "project"
);
path_suffix_case!(
    suffix_absolute_detail_one,
    "/home/user/project",
    1,
    "user/project"
);
path_suffix_case!(
    suffix_absolute_detail_two,
    "/home/user/project",
    2,
    "home/user/project"
);
path_suffix_case!(
    suffix_absolute_detail_beyond_components,
    "/home/user/project",
    10,
    "home/user/project"
);
path_suffix_case!(suffix_relative_nested_zero, "a/b/c", 0, "c");
path_suffix_case!(suffix_relative_nested_one, "a/b/c", 1, "b/c");
path_suffix_case!(suffix_relative_nested_two, "a/b/c", 2, "a/b/c");
path_suffix_case!(suffix_trailing_separator, "/a/b/", 0, "b");
path_suffix_case!(suffix_double_separator, "/a//b", 0, "b");
path_suffix_case!(suffix_leading_dot_component, "./a/b", 0, "b");
path_suffix_case!(suffix_leading_dot_component_high, "./a/b", 5, "a/b");
path_suffix_case!(suffix_inner_dot_component, "a/./b", 5, "a/b");
path_suffix_case!(suffix_parent_component_inside, "a/../b", 5, "a/b");
path_suffix_case!(suffix_parent_component_prefix, "../a", 5, "a");
path_suffix_case!(suffix_parent_component_suffix, "a/..", 5, "a");
path_suffix_case!(suffix_only_parent_components, "../..", 5, "");
path_suffix_case!(suffix_unicode_leaf, "/tmp/проект/файл", 0, "файл");
path_suffix_case!(suffix_unicode_parent, "/tmp/проект/файл", 1, "проект/файл");
path_suffix_case!(
    suffix_multiple_extensions,
    "archive.tar.gz",
    0,
    "archive.tar.gz"
);
path_suffix_case!(suffix_hidden_file, ".hidden", 0, ".hidden");
path_suffix_case!(suffix_spaces, "a b/c d", 0, "c d");
path_suffix_case!(suffix_spaces_parent, "a b/c d", 1, "a b/c d");
path_suffix_case!(suffix_dot_extension, "/root/foo.git", 0, "foo.git");
path_suffix_case!(suffix_trailing_after_nested, "/root/foo/", 1, "root/foo");
path_suffix_case!(suffix_numeric_deep, "/1/2/3/4/5", 0, "5");
path_suffix_case!(suffix_numeric_deep_four, "/1/2/3/4/5", 3, "2/3/4/5");
path_suffix_case!(suffix_dot_slash, "./", 0, "");
path_suffix_case!(suffix_double_slash_only, "//", 0, "");
path_suffix_case!(suffix_slash_dot, "/.", 0, "");
path_suffix_case!(suffix_slash_dotdot, "/..", 0, "");
path_suffix_case!(suffix_double_separators_nested, "a//b//c", 0, "c");
path_suffix_case!(suffix_double_separators_nested_high, "a//b//c", 2, "a/b/c");
path_suffix_case!(
    suffix_relative_file,
    "relative/path.txt",
    1,
    "relative/path.txt"
);

macro_rules! group_display_case {
    ($name:ident, $paths:expr, $details:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let key = ProjectGroupKey::new(PathList::new(&$paths));
            let details = HashMap::from_iter(
                $details
                    .into_iter()
                    .map(|(path, detail): (&str, usize)| (PathBuf::from(path), detail)),
            );
            assert_eq!(key.display_name(&details).to_string(), $expected);
        }
    };
}

group_display_case!(
    group_display_single_default_detail,
    ["/work/project"],
    [("/work/project", 0usize)],
    "project"
);
group_display_case!(
    group_display_single_detail_one,
    ["/work/project"],
    [("/work/project", 1usize)],
    "work/project"
);
group_display_case!(
    group_display_single_detail_large,
    ["/work/project"],
    [("/work/project", 10usize)],
    "work/project"
);
group_display_case!(
    group_display_missing_detail_entry_defaults_zero,
    ["/work/project"],
    [],
    "project"
);
group_display_case!(
    group_display_bare_git_strips_extension,
    ["/work/foo.git"],
    [("/work/foo.git", 0usize)],
    "foo"
);
group_display_case!(
    group_display_bare_git_detail_one,
    ["/work/foo.git"],
    [("/work/foo.git", 1usize)],
    "work/foo"
);
group_display_case!(
    group_display_non_git_extension_kept,
    ["/work/foo.bare"],
    [("/work/foo.bare", 0usize)],
    "foo.bare"
);
group_display_case!(
    group_display_dot_git_directory,
    ["/work/repo/.git"],
    [("/work/repo/.git", 0usize)],
    ".git"
);
group_display_case!(
    group_display_dot_git_detail_one,
    ["/work/repo/.git"],
    [("/work/repo/.git", 1usize)],
    "repo/.git"
);
group_display_case!(
    group_display_empty,
    [""; 0],
    [("", 0usize); 0],
    "Empty Workspace"
);
group_display_case!(group_display_single_root_path, ["/"], [], "Empty Workspace");
group_display_case!(
    group_display_two_paths_original_order,
    ["/work/zeta", "/work/alpha"],
    [("/work/zeta", 0usize), ("/work/alpha", 0usize)],
    "zeta, alpha"
);
group_display_case!(
    group_display_two_paths_mixed_details,
    ["/work/zeta", "/work/alpha"],
    [("/work/zeta", 0usize), ("/work/alpha", 1usize)],
    "zeta, work/alpha"
);
group_display_case!(
    group_display_three_paths_mixed_details,
    ["/c/one", "/a/two", "/b/three"],
    [("/c/one", 1usize), ("/a/two", 0usize), ("/b/three", 2usize)],
    "c/one, two, b/three"
);
group_display_case!(
    group_display_nested_same_leaf_with_detail,
    ["/x/app", "/y/app"],
    [("/x/app", 1usize), ("/y/app", 1usize)],
    "x/app, y/app"
);
group_display_case!(
    group_display_git_file_with_nested_detail,
    ["/x/repo.git", "/y/repo.git"],
    [("/x/repo.git", 1usize), ("/y/repo.git", 1usize)],
    "x/repo, y/repo"
);
group_display_case!(
    group_display_unicode_path,
    ["/tmp/проект"],
    [("/tmp/проект", 0usize)],
    "проект"
);

#[test]
fn group_matches_ignores_input_order() {
    let first = ProjectGroupKey::new(PathList::new(&["/a/one", "/b/two"]));
    let second = ProjectGroupKey::new(PathList::new(&["/b/two", "/a/one"]));
    assert!(first.matches(&second));
    assert_eq!(first, second);
}

#[test]
fn group_matches_reports_different_path_sets() {
    let first = ProjectGroupKey::new(PathList::new(&["/a/one", "/b/two"]));
    let second = ProjectGroupKey::new(PathList::new(&["/a/one", "/b/three"]));
    assert!(!first.matches(&second));
    assert_ne!(first, second);
}

#[test]
fn group_default_matches_empty_path_list() {
    let key = ProjectGroupKey::default();
    let empty = ProjectGroupKey::new(PathList::new::<&str>(&[]));
    assert!(key.matches(&empty));
    assert!(key.path_list().is_empty());
}

#[test]
fn group_path_list_is_lexicographically_sorted() {
    let key = ProjectGroupKey::new(PathList::new(&["/z/last", "/a/first", "/m/mid"]));
    let sorted: Vec<_> = key
        .path_list()
        .paths()
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(sorted, vec!["/a/first", "/m/mid", "/z/last"]);
}

#[test]
fn group_path_list_preserves_original_order() {
    let key = ProjectGroupKey::new(PathList::new(&["/z/last", "/a/first", "/m/mid"]));
    let ordered: Vec<_> = key
        .path_list()
        .ordered_paths()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(ordered, vec!["/z/last", "/a/first", "/m/mid"]);
}

#[test]
fn group_hashes_equal_for_reordered_path_lists() {
    let first = ProjectGroupKey::new(PathList::new(&["/a/one", "/b/two"]));
    let second = ProjectGroupKey::new(PathList::new(&["/b/two", "/a/one"]));
    let set = HashSet::from([first]);
    assert!(set.contains(&second));
}

macro_rules! path_starts_with_case {
    ($name:ident, $left_id:expr, $left:expr, $right_id:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let left = ProjectPath {
                worktree_id: WorktreeId::from_usize($left_id),
                path: rel_path($left).into(),
            };
            let right = ProjectPath {
                worktree_id: WorktreeId::from_usize($right_id),
                path: rel_path($right).into(),
            };
            assert_eq!(left.starts_with(&right), $expected);
        }
    };
}

path_starts_with_case!(
    starts_with_same_path,
    1,
    "src/main.rs",
    1,
    "src/main.rs",
    true
);
path_starts_with_case!(starts_with_root_and_root, 1, "", 1, "", true);
path_starts_with_case!(starts_with_child_and_root, 1, "src/main.rs", 1, "", true);
path_starts_with_case!(starts_with_root_and_child, 1, "", 1, "src/main.rs", false);
path_starts_with_case!(
    starts_with_child_and_parent,
    1,
    "src/main.rs",
    1,
    "src",
    true
);
path_starts_with_case!(starts_with_sibling, 1, "src/main.rs", 1, "tests", false);
path_starts_with_case!(
    starts_with_component_prefix_not_boundary,
    1,
    "srcfoo/main.rs",
    1,
    "src",
    false
);
path_starts_with_case!(starts_with_deep_ancestor, 1, "a/b/c/d.txt", 1, "a/b", true);
path_starts_with_case!(starts_with_reverse_deep, 1, "a/b", 1, "a/b/c/d.txt", false);
path_starts_with_case!(
    starts_with_different_worktree_same_path,
    1,
    "src/main.rs",
    2,
    "src/main.rs",
    false
);
path_starts_with_case!(
    starts_with_different_worktree_root,
    1,
    "src/main.rs",
    2,
    "",
    false
);
path_starts_with_case!(starts_with_similar_names, 1, "foo/bar", 1, "foobar", false);
path_starts_with_case!(
    starts_with_dot_component,
    1,
    ".zed/settings.json",
    1,
    ".zed",
    true
);
path_starts_with_case!(starts_with_unicode_parent, 1, "src/файл.rs", 1, "src", true);

#[test]
fn project_path_root_path_has_empty_path() {
    let root = ProjectPath::root_path(WorktreeId::from_usize(42));
    assert_eq!(root.worktree_id, WorktreeId::from_usize(42));
    assert!(root.path.is_empty());
}

#[test]
fn project_path_ordering_prefers_worktree_id() {
    let low = ProjectPath::root_path(WorktreeId::from_usize(1));
    let high = ProjectPath::root_path(WorktreeId::from_usize(2));
    assert!(low < high);
    assert!(high > low);
}

#[test]
fn project_path_ordering_compares_paths_within_same_worktree() {
    let id = WorktreeId::from_usize(1);
    let a = ProjectPath {
        worktree_id: id,
        path: rel_path("a").into(),
    };
    let b = ProjectPath {
        worktree_id: id,
        path: rel_path("b").into(),
    };
    let ab = ProjectPath {
        worktree_id: id,
        path: rel_path("a/b").into(),
    };
    assert!(a < b);
    assert!(a < ab);
    assert_eq!(a, a.clone());
}

#[test]
fn project_path_from_tuple_with_relative_path() {
    let id = WorktreeId::from_usize(9);
    let path: ProjectPath = (id, rel_path("src/lib.rs")).into();
    assert_eq!(path.worktree_id, id);
    assert_eq!(path.path.as_unix_str(), "src/lib.rs");
}

#[test]
fn project_path_from_tuple_with_arc() {
    let id = WorktreeId::from_usize(3);
    let arc = Arc::<RelPath>::from(rel_path("nested/file.txt"));
    let path: ProjectPath = (id, arc).into();
    assert_eq!(path.path.as_unix_str(), "nested/file.txt");
}

#[test]
fn project_path_to_proto_serializes_fields() {
    let path = ProjectPath {
        worktree_id: WorktreeId::from_usize(17),
        path: rel_path("src/main.rs").into(),
    };
    let proto = path.to_proto();
    assert_eq!(proto.worktree_id, 17);
    assert_eq!(proto.path, "src/main.rs");
}

#[test]
fn project_path_proto_roundtrip_nested() {
    let original = ProjectPath {
        worktree_id: WorktreeId::from_usize(5),
        path: rel_path("a/b/c.txt").into(),
    };
    let restored = ProjectPath::from_proto(original.to_proto()).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn project_path_proto_roundtrip_root() {
    let original = ProjectPath::root_path(WorktreeId::from_usize(11));
    let restored = ProjectPath::from_proto(original.to_proto()).unwrap();
    assert_eq!(restored, original);
    assert!(restored.path.is_empty());
}

#[test]
fn project_path_proto_roundtrip_unicode() {
    let original = ProjectPath {
        worktree_id: WorktreeId::from_usize(2),
        path: rel_path("src/файл.rs").into(),
    };
    let restored = ProjectPath::from_proto(original.to_proto()).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn project_path_from_proto_rejects_absolute_path() {
    let proto = proto::ProjectPath {
        worktree_id: 1,
        path: "/absolute/file.rs".to_string(),
    };
    assert!(ProjectPath::from_proto(proto).is_none());
}

#[test]
fn project_path_from_proto_rejects_parent_traversal() {
    let proto = proto::ProjectPath {
        worktree_id: 1,
        path: "../escape.rs".to_string(),
    };
    assert!(ProjectPath::from_proto(proto).is_none());
}

#[test]
fn project_path_from_proto_rejects_redundant_separator() {
    let proto = proto::ProjectPath {
        worktree_id: 1,
        path: "src//main.rs".to_string(),
    };
    assert!(ProjectPath::from_proto(proto).is_none());
}

#[test]
fn project_path_from_proto_accepts_dot_prefixed_file() {
    let proto = proto::ProjectPath {
        worktree_id: 4,
        path: ".zed/settings.json".to_string(),
    };
    let path = ProjectPath::from_proto(proto).unwrap();
    assert_eq!(path.path.as_unix_str(), ".zed/settings.json");
}

#[test]
fn project_path_hash_deduplicates_equal_values() {
    let id = WorktreeId::from_usize(1);
    let first = ProjectPath {
        worktree_id: id,
        path: rel_path("src/main.rs").into(),
    };
    let second = ProjectPath {
        worktree_id: id,
        path: rel_path("src/main.rs").into(),
    };
    let set = HashSet::from([first]);
    assert_eq!(set.len(), 1);
    assert!(set.contains(&second));
}

#[test]
fn project_path_hash_keeps_different_worktrees() {
    let first = ProjectPath {
        worktree_id: WorktreeId::from_usize(1),
        path: rel_path("src/main.rs").into(),
    };
    let second = ProjectPath {
        worktree_id: WorktreeId::from_usize(2),
        path: rel_path("src/main.rs").into(),
    };
    let set = HashSet::from([first, second]);
    assert_eq!(set.len(), 2);
}

#[test]
fn project_path_works_in_ordered_map() {
    let id = WorktreeId::from_usize(1);
    let first = ProjectPath {
        worktree_id: id,
        path: rel_path("a.rs").into(),
    };
    let second = ProjectPath {
        worktree_id: id,
        path: rel_path("b.rs").into(),
    };
    let map = std::collections::BTreeMap::from([(second.clone(), 2), (first.clone(), 1)]);
    assert_eq!(map.get(&first), Some(&1));
    assert_eq!(map.get(&second), Some(&2));
}

macro_rules! resolved_path_case {
    ($name:ident, $value:expr, $is_dir:expr, $is_file:expr, $abs:expr, $project:expr) => {
        #[test]
        fn $name() {
            let path = $value;
            assert_eq!(path.is_dir(), $is_dir);
            assert_eq!(path.is_file(), $is_file);
            assert_eq!(path.abs_path(), $abs);
            assert_eq!(path.project_path().is_some(), $project);
        }
    };
}

fn sample_project_path() -> ProjectPath {
    ProjectPath {
        worktree_id: WorktreeId::from_usize(1),
        path: rel_path("src/main.rs").into(),
    }
}

resolved_path_case!(
    resolved_project_file,
    ResolvedPath::ProjectPath {
        project_path: sample_project_path(),
        is_dir: false,
    },
    false,
    true,
    None,
    true
);
resolved_path_case!(
    resolved_project_dir,
    ResolvedPath::ProjectPath {
        project_path: sample_project_path(),
        is_dir: true,
    },
    true,
    false,
    None,
    true
);
resolved_path_case!(
    resolved_abs_file,
    ResolvedPath::AbsPath {
        path: "/tmp/main.rs".to_string(),
        is_dir: false,
    },
    false,
    true,
    Some("/tmp/main.rs"),
    false
);
resolved_path_case!(
    resolved_abs_dir,
    ResolvedPath::AbsPath {
        path: "/tmp".to_string(),
        is_dir: true,
    },
    true,
    false,
    Some("/tmp"),
    false
);

#[test]
fn resolved_project_path_exposes_project_path() {
    let expected = sample_project_path();
    let resolved = ResolvedPath::ProjectPath {
        project_path: expected.clone(),
        is_dir: false,
    };
    assert_eq!(resolved.project_path(), Some(&expected));
    assert!(resolved.clone().into_abs_path().is_none());
}

#[test]
fn resolved_abs_path_into_abs_path_returns_owned_string() {
    let resolved = ResolvedPath::AbsPath {
        path: "/tmp/file.txt".to_string(),
        is_dir: false,
    };
    assert_eq!(resolved.into_abs_path(), Some("/tmp/file.txt".to_string()));
}

#[test]
fn resolved_abs_dir_into_abs_path_returns_owned_string() {
    let resolved = ResolvedPath::AbsPath {
        path: "/tmp/dir".to_string(),
        is_dir: true,
    };
    assert_eq!(resolved.into_abs_path(), Some("/tmp/dir".to_string()));
}

#[test]
fn resolved_project_path_has_no_abs_path() {
    let resolved = ResolvedPath::ProjectPath {
        project_path: sample_project_path(),
        is_dir: true,
    };
    assert_eq!(resolved.abs_path(), None);
}

#[test]
fn inlay_id_extracts_debugger_value_ids() {
    assert_eq!(InlayId::DebuggerValue(0).id(), 0);
    assert_eq!(InlayId::DebuggerValue(37).id(), 37);
}

#[test]
fn inlay_id_extracts_hint_ids() {
    assert_eq!(InlayId::Hint(1).id(), 1);
    assert_eq!(InlayId::Hint(99).id(), 99);
}

#[test]
fn inlay_id_extracts_color_ids() {
    assert_eq!(InlayId::Color(5).id(), 5);
    assert_eq!(InlayId::Color(usize::MAX).id(), usize::MAX);
}

#[test]
fn inlay_id_variants_are_distinct() {
    assert_ne!(InlayId::DebuggerValue(0), InlayId::Hint(0));
    assert_ne!(InlayId::Hint(0), InlayId::Color(0));
    assert_ne!(InlayId::DebuggerValue(0), InlayId::Color(0));
}

#[test]
fn inlay_id_ordering_groups_variants() {
    assert!(InlayId::DebuggerValue(10) < InlayId::Hint(0));
    assert!(InlayId::Hint(10) < InlayId::Color(0));
    assert!(InlayId::Hint(1) < InlayId::Hint(2));
}
