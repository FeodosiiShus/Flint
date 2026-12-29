use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use client::proto;
use settings::WorktreeId;
use util::{path_list::PathList, rel_path::rel_path};

use crate::{ProjectGroupKey, ProjectPath, path_suffix};

#[test]
fn a_path_suffix_takes_as_many_parents_as_asked_for() {
    for (path, detail, expected) in [
        ("/", 5, ""),
        ("", 3, ""),
        ("../..", 5, ""),
        ("project", 9, "project"),
        ("/home/user/project", 0, "project"),
        ("/home/user/project", 1, "user/project"),
        ("/home/user/project", 10, "home/user/project"),
        ("/a//b/", 0, "b"),
        ("./a/./b", 5, "a/b"),
        ("a/../b", 5, "a/b"),
        ("/tmp/café/naïve", 1, "café/naïve"),
    ] {
        assert_eq!(
            path_suffix(Path::new(path), detail),
            expected,
            "{path:?} {detail}"
        );
    }
}

#[test]
fn a_project_is_named_after_its_folders_in_the_order_they_were_added() {
    let cases: &[(&[&str], &[(&str, usize)], &str)] = &[
        (&[], &[], "Empty Workspace"),
        (&["/"], &[], "Empty Workspace"),
        (&["/work/project"], &[], "project"),
        (&["/work/foo.git"], &[("/work/foo.git", 1)], "work/foo"),
        (&["/work/foo.bare"], &[], "foo.bare"),
        (&["/work/repo/.git"], &[("/work/repo/.git", 1)], "repo/.git"),
        (
            &["/work/zeta", "/work/alpha"],
            &[("/work/alpha", 1)],
            "zeta, work/alpha",
        ),
    ];
    for (paths, details, expected) in cases {
        let key = ProjectGroupKey::new(PathList::new(paths));
        let details: HashMap<PathBuf, usize> = details
            .iter()
            .map(|(path, detail)| (PathBuf::from(path), *detail))
            .collect();
        assert_eq!(
            key.display_name(&details).to_string(),
            *expected,
            "{paths:?}"
        );
    }
}

#[test]
fn a_path_starts_with_its_ancestors_in_the_same_worktree() {
    let path = |worktree_id, path: &str| ProjectPath {
        worktree_id: WorktreeId::from_usize(worktree_id),
        path: rel_path(path).into(),
    };
    for (child, worktree_id, ancestor, expected) in [
        ("src/main.rs", 1, "src/main.rs", true),
        ("a/b/c.txt", 1, "a/b", true),
        ("a/b/c.txt", 1, "", true),
        ("a/b", 1, "a/b/c.txt", false),
        ("srcfoo/main.rs", 1, "src", false),
        ("src/main.rs", 2, "src", false),
    ] {
        assert_eq!(
            path(1, child).starts_with(&path(worktree_id, ancestor)),
            expected,
            "{child} in {ancestor} of worktree {worktree_id}"
        );
    }
}

#[test]
fn a_remote_path_that_leaves_its_worktree_is_rejected() {
    for (path, accepted) in [
        (".zed/settings.json", true),
        ("/absolute/file.rs", false),
        ("../escape.rs", false),
        ("src//main.rs", false),
    ] {
        let restored = ProjectPath::from_proto(proto::ProjectPath {
            worktree_id: 4,
            path: path.to_string(),
        });
        assert_eq!(restored.is_some(), accepted, "{path}");
    }
}
