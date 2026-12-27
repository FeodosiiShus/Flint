#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1959 lines")
)]
use std::{
    ops::{ControlFlow, RangeInclusive},
    path::{Path, PathBuf},
};

use git::repository::repo_path;
use gpui::SharedString;
use image::ExtendedColorType;
use sum_tree::ContextLessSummary;
use util::{paths::PathStyle, rel_path::RelPath};

use crate::{
    debugger::memory::{MemoryCell, MemoryIterator, PageAddress, PageContents},
    git_store::{
        is_submodule_git_dir,
        job_debug_queue::{CompletedJobStatus, GitJobDebugQueue},
        linked_worktree_short_name,
        pending_op::{GitStatus, JobStatus, PendingOp, PendingOpId, PendingOps, PendingOpsSummary},
        repo_identity_path, repo_identity_path_if_local, worktrees_directory_for_repo,
    },
    image_store::{ImageColorInfo, ImageItem},
    manifest_tree::path_trie::{LabelPresence, RootPathTrie, TriePath},
    yarn::resolve_virtual,
};

macro_rules! worktree_dir_case {
    ($name:ident, $repo:expr, $setting:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let result =
                worktrees_directory_for_repo(Path::new($repo), $setting, PathStyle::Unix).unwrap();
            assert_eq!(result, PathBuf::from($expected));
        }
    };
}

worktree_dir_case!(
    worktree_dir_sibling_default,
    "/home/user/proj",
    "../worktrees",
    "/home/user/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_sibling_trailing_slash,
    "/home/user/proj",
    "../worktrees/",
    "/home/user/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_sibling_many_trailing_slashes,
    "/home/user/proj",
    "../worktrees///",
    "/home/user/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_inside_worktrees,
    "/home/user/proj",
    "worktrees",
    "/home/user/proj/worktrees"
);
worktree_dir_case!(
    worktree_dir_inside_nested,
    "/home/user/proj",
    "worktrees/nested",
    "/home/user/proj/worktrees/nested"
);
worktree_dir_case!(
    worktree_dir_dot_slash_inside,
    "/home/user/proj",
    "./worktrees",
    "/home/user/proj/worktrees"
);
worktree_dir_case!(
    worktree_dir_under_dot_git,
    "/home/user/proj",
    ".git/zed-worktrees",
    "/home/user/proj/.git/zed-worktrees"
);
worktree_dir_case!(
    worktree_dir_normalized_through_dot_git_parent,
    "/home/user/proj",
    ".git/../wt",
    "/home/user/proj/wt"
);
worktree_dir_case!(
    worktree_dir_normalized_through_subdir_parent,
    "/home/user/proj",
    "sub/../wt",
    "/home/user/proj/wt"
);
worktree_dir_case!(
    worktree_dir_reenters_project_without_appending_name,
    "/home/user/proj",
    "../proj/worktrees",
    "/home/user/proj/worktrees"
);
worktree_dir_case!(
    worktree_dir_normalizes_multiple_parent_steps_into_project,
    "/home/user/proj",
    "../other/../proj/worktrees",
    "/home/user/proj/worktrees"
);
worktree_dir_case!(
    worktree_dir_dot_resolves_to_project_root,
    "/home/user/proj",
    ".",
    "/home/user/proj"
);
worktree_dir_case!(
    worktree_dir_dot_slash_resolves_to_project_root,
    "/home/user/proj",
    "./",
    "/home/user/proj"
);
worktree_dir_case!(
    worktree_dir_double_slash_nested,
    "/home/user/proj",
    "a//b",
    "/home/user/proj/a/b"
);
worktree_dir_case!(
    worktree_dir_nested_parent_back_to_root,
    "/home/user/proj",
    "nested/..",
    "/home/user/proj"
);
worktree_dir_case!(
    worktree_dir_open_parent_with_removed_subdir,
    "/home/user/proj",
    "a/..",
    "/home/user/proj"
);
worktree_dir_case!(
    worktree_dir_open_through_dot_subdir,
    "/home/user/proj",
    "a/./b",
    "/home/user/proj/a/b"
);
worktree_dir_case!(
    worktree_dir_sibling_named_other_gets_project_suffix,
    "/home/user/proj",
    "a/../../b",
    "/home/user/b/proj"
);
worktree_dir_case!(
    worktree_dir_sibling_after_redundant_segments,
    "/home/user/proj",
    "../proj2/../proj3/worktrees",
    "/home/user/proj3/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_root_project_inside,
    "/proj",
    "worktrees",
    "/proj/worktrees"
);
worktree_dir_case!(
    worktree_dir_root_project_sibling,
    "/proj",
    "../worktrees",
    "/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_deep_sibling,
    "/a/b/c/deep",
    "../sibling",
    "/a/b/c/sibling/deep"
);
worktree_dir_case!(
    worktree_dir_repo_trailing_slash,
    "/home/user/proj/",
    "../worktrees",
    "/home/user/worktrees/proj"
);
worktree_dir_case!(
    worktree_dir_tilde_is_regular_component,
    "/home/user/proj",
    "~/worktrees",
    "/home/user/proj/~/worktrees"
);
worktree_dir_case!(
    worktree_dir_spaces_allowed,
    "/home/user/my project",
    "../my worktrees",
    "/home/user/my worktrees/my project"
);
worktree_dir_case!(
    worktree_dir_unicode,
    "/home/user/проект",
    "../worktrees",
    "/home/user/worktrees/проект"
);

macro_rules! worktree_dir_error_case {
    ($name:ident, $setting:expr, $needle:expr) => {
        #[test]
        fn $name() {
            let error = worktrees_directory_for_repo(
                Path::new("/home/user/proj"),
                $setting,
                PathStyle::Unix,
            )
            .unwrap_err();
            assert!(
                error.to_string().contains($needle),
                "unexpected error message: {error}"
            );
        }
    };
}

worktree_dir_error_case!(worktree_dir_error_dotdot, "..", "must not be \"..\"");
worktree_dir_error_case!(worktree_dir_error_dotdot_slash, "../", "must not be \"..\"");
worktree_dir_error_case!(worktree_dir_error_empty, "", "must not be empty");
worktree_dir_error_case!(worktree_dir_error_absolute_root, "/", "relative path");
worktree_dir_error_case!(worktree_dir_error_absolute_slashes, "///", "relative path");
worktree_dir_error_case!(
    worktree_dir_error_absolute_path,
    "/abs/worktrees",
    "relative path"
);
worktree_dir_error_case!(
    worktree_dir_error_leading_backslash,
    "\\abs",
    "relative path"
);
worktree_dir_error_case!(worktree_dir_error_escapes_parent_dotdot, "../..", "outside");
worktree_dir_error_case!(
    worktree_dir_error_escapes_parent_etc,
    "../../etc",
    "outside"
);

macro_rules! repo_identity_case {
    ($name:ident, $style:expr, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                repo_identity_path(Path::new($input), $style),
                Path::new($expected)
            );
        }
    };
}

repo_identity_case!(
    identity_dot_git,
    PathStyle::Unix,
    "/work/repo/.git",
    "/work/repo"
);
repo_identity_case!(
    identity_dot_bare,
    PathStyle::Unix,
    "/work/repo/.bare",
    "/work/repo"
);
repo_identity_case!(
    identity_dot_jj,
    PathStyle::Unix,
    "/work/repo/.jj",
    "/work/repo"
);
repo_identity_case!(
    identity_dot_hidden,
    PathStyle::Unix,
    "/work/.hidden",
    "/work"
);
repo_identity_case!(
    identity_dot_double_extension,
    PathStyle::Unix,
    "/work/.a.b",
    "/work"
);
repo_identity_case!(
    identity_named_git_suffix,
    PathStyle::Unix,
    "/work/repo/zed.git",
    "/work/repo/zed.git"
);
repo_identity_case!(
    identity_plain_repo,
    PathStyle::Unix,
    "/work/repo",
    "/work/repo"
);
repo_identity_case!(identity_root_dot_git, PathStyle::Unix, "/.git", "/");
repo_identity_case!(
    identity_relative_dot_git,
    PathStyle::Unix,
    "relative/.git",
    "relative"
);
repo_identity_case!(
    identity_linked_common_dir_path,
    PathStyle::Unix,
    "/work/.git/worktrees/feature",
    "/work/.git/worktrees/feature"
);
repo_identity_case!(
    identity_dot_git_with_trailing_slash,
    PathStyle::Unix,
    "/work/repo/.git/",
    "/work/repo"
);
repo_identity_case!(
    identity_unicode,
    PathStyle::Unix,
    "/work/проект/.git",
    "/work/проект"
);
repo_identity_case!(
    identity_windows_dot_git,
    PathStyle::Windows,
    "C:\\work\\repo\\.git",
    "C:\\work\\repo"
);
repo_identity_case!(
    identity_windows_dot_bare,
    PathStyle::Windows,
    "C:\\work\\repo\\.bare",
    "C:\\work\\repo"
);
repo_identity_case!(
    identity_windows_named_git,
    PathStyle::Windows,
    "C:\\work\\repo.git",
    "C:\\work\\repo.git"
);
repo_identity_case!(
    identity_windows_unc_dot_git,
    PathStyle::Windows,
    "\\\\server\\share\\repo\\.git",
    "\\\\server\\share\\repo"
);
repo_identity_case!(
    identity_windows_drive_root_dot_git,
    PathStyle::Windows,
    "C:\\.git",
    "C:\\"
);

#[test]
fn identity_if_local_matches_unix_style_on_local_host() {
    let expected = (PathStyle::Unix == PathStyle::local()).then_some(Path::new("/w/repo"));
    assert_eq!(
        repo_identity_path_if_local(Path::new("/w/repo/.git"), PathStyle::Unix),
        expected
    );
}

#[test]
fn identity_if_local_matches_windows_style_on_local_host() {
    let expected = (PathStyle::Windows == PathStyle::local()).then_some(Path::new("C:\\w\\repo"));
    assert_eq!(
        repo_identity_path_if_local(Path::new("C:\\w\\repo\\.git"), PathStyle::Windows),
        expected
    );
}

#[test]
fn identity_if_local_named_git_directory_unchanged() {
    let expected = (PathStyle::Unix == PathStyle::local()).then_some(Path::new("/w/repo.git"));
    assert_eq!(
        repo_identity_path_if_local(Path::new("/w/repo.git"), PathStyle::Unix),
        expected
    );
}

macro_rules! submodule_case {
    ($name:ident, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(is_submodule_git_dir(Path::new($path)), $expected);
        }
    };
}

submodule_case!(submodule_dot_git_modules, "/Foo/.git/modules/Bar", true);
submodule_case!(
    submodule_named_git_modules,
    "/Foo/foo.git/modules/Bar",
    true
);
submodule_case!(submodule_relative, "rel/.git/modules/x", true);
submodule_case!(
    submodule_nested,
    "/Foo/.git/modules/nested/modules/Baz",
    true
);
submodule_case!(submodule_modules_segment_end, "/x/.git/modules", true);
submodule_case!(submodule_root_dot_git, "/.git/modules/x", true);
submodule_case!(submodule_normal_repo, "/Foo/Bar/.git", false);
submodule_case!(
    submodule_linked_worktree,
    "/repo/.git/worktrees/feature",
    false
);
submodule_case!(submodule_bare_dot, "/foo/.bare", false);
submodule_case!(submodule_plain_modules, "/Foo/modules/Bar", false);
submodule_case!(submodule_modules_prefix, "/Foo/.git/moduleslike/Bar", false);
submodule_case!(
    submodule_modules_after_worktrees,
    "/Foo/.git/worktrees/modules/x",
    false
);
submodule_case!(submodule_git2_suffix, "/Foo/foo.git2/modules/Bar", false);
submodule_case!(submodule_dot_git2, "/Foo/.git2/modules/Bar", false);
submodule_case!(submodule_modules2, "/Foo/.git/modules2/Bar", false);
submodule_case!(
    submodule_git_after_worktrees,
    "/foo/bar.git/worktrees/modules",
    false
);
submodule_case!(submodule_empty, "", false);
submodule_case!(submodule_root, "/", false);
submodule_case!(submodule_plain_name, "modules", false);
submodule_case!(submodule_named_git_only, "/Foo/foo.git", false);

macro_rules! linked_name_case {
    ($name:ident, $main:expr, $linked:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let actual = linked_worktree_short_name(Path::new($main), Path::new($linked));
            let expected: Option<String> = $expected.map(str::to_string);
            assert_eq!(actual.map(|name| name.to_string()), expected);
        }
    };
}

linked_name_case!(
    linked_name_same_path_none,
    "/code/proj",
    "/code/proj",
    None::<&str>
);
linked_name_case!(
    linked_name_feature_leaf,
    "/code/proj",
    "/code/worktrees/feature",
    Some("feature")
);
linked_name_case!(
    linked_name_same_leaf_uses_parent,
    "/code/old/proj",
    "/code/new/proj",
    Some("new")
);
linked_name_case!(
    linked_name_same_leaf_nested_parent,
    "/code/old/proj",
    "/code/feature/sub/proj",
    Some("sub")
);
linked_name_case!(
    linked_name_root_main_none,
    "/",
    "/code/feature",
    None::<&str>
);
linked_name_case!(
    linked_name_root_linked_none,
    "/code/proj",
    "/",
    None::<&str>
);
linked_name_case!(
    linked_name_relative_main,
    "proj",
    "feature",
    Some("feature")
);
linked_name_case!(linked_name_relative_same, "proj", "proj", None::<&str>);
linked_name_case!(linked_name_relative_parent, "a/proj", "b/proj", Some("b"));
linked_name_case!(
    linked_name_trailing_slash,
    "/code/proj",
    "/code/worktrees/feature/",
    Some("feature")
);
linked_name_case!(
    linked_name_unicode,
    "/code/проект",
    "/code/worktrees/фича",
    Some("фича")
);
linked_name_case!(
    linked_name_forward_slash_windows_like,
    "C:/code/proj",
    "C:/code/other/proj",
    Some("other")
);
linked_name_case!(
    linked_name_grandparent_same_leaf,
    "a/b/proj",
    "a/c/b/proj",
    Some("b")
);
linked_name_case!(linked_name_short_parent, "proj", "dir/proj", Some("dir"));
linked_name_case!(
    linked_name_file_leaf,
    "a/b/file.txt",
    "a/b/feature",
    Some("feature")
);
linked_name_case!(
    linked_name_different_deep_leaf,
    "a/b/c",
    "a/d/c/e",
    Some("e")
);
linked_name_case!(
    linked_name_same_leaf_trailing,
    "/a/proj",
    "/b/proj/",
    Some("b")
);

fn pending_ops_with(git_status: GitStatus, job_status: JobStatus) -> PendingOps {
    let mut ops = PendingOps::new(&repo_path("src/file.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(1),
        git_status,
        job_status,
    });
    ops
}

#[test]
fn pending_ops_new_has_no_operations() {
    let ops = PendingOps::new(&repo_path("src/file.rs"));
    assert!(ops.ops.is_empty());
    assert_eq!(ops.repo_path, repo_path("src/file.rs"));
}

#[test]
fn pending_ops_new_has_default_max_id() {
    let ops = PendingOps::new(&repo_path("src/file.rs"));
    assert_eq!(ops.max_id(), PendingOpId(0));
}

#[test]
fn pending_ops_new_is_not_staged_or_staging() {
    let ops = PendingOps::new(&repo_path("src/file.rs"));
    assert!(!ops.staged());
    assert!(!ops.staging());
}

#[test]
fn pending_ops_new_has_no_error() {
    let ops = PendingOps::new(&repo_path("src/file.rs"));
    assert!(!ops.last_op_errored());
}

macro_rules! pending_status_case {
    ($name:ident, $git:expr, $job:expr, $staged:expr, $staging:expr) => {
        #[test]
        fn $name() {
            let ops = pending_ops_with($git, $job);
            assert_eq!(ops.staged(), $staged);
            assert_eq!(ops.staging(), $staging);
        }
    };
}

pending_status_case!(
    pending_staged_finished,
    GitStatus::Staged,
    JobStatus::Finished,
    true,
    false
);
pending_status_case!(
    pending_staged_running,
    GitStatus::Staged,
    JobStatus::Running,
    false,
    true
);
pending_status_case!(
    pending_staged_skipped,
    GitStatus::Staged,
    JobStatus::Skipped,
    false,
    true
);
pending_status_case!(
    pending_staged_error,
    GitStatus::Staged,
    JobStatus::Error,
    false,
    true
);
pending_status_case!(
    pending_unstaged_finished,
    GitStatus::Unstaged,
    JobStatus::Finished,
    false,
    false
);
pending_status_case!(
    pending_unstaged_running,
    GitStatus::Unstaged,
    JobStatus::Running,
    false,
    false
);
pending_status_case!(
    pending_unstaged_skipped,
    GitStatus::Unstaged,
    JobStatus::Skipped,
    false,
    false
);
pending_status_case!(
    pending_unstaged_error,
    GitStatus::Unstaged,
    JobStatus::Error,
    false,
    false
);
pending_status_case!(
    pending_reverted_finished,
    GitStatus::Reverted,
    JobStatus::Finished,
    false,
    false
);
pending_status_case!(
    pending_reverted_running,
    GitStatus::Reverted,
    JobStatus::Running,
    false,
    false
);
pending_status_case!(
    pending_reverted_skipped,
    GitStatus::Reverted,
    JobStatus::Skipped,
    false,
    false
);
pending_status_case!(
    pending_reverted_error,
    GitStatus::Reverted,
    JobStatus::Error,
    false,
    false
);
pending_status_case!(
    pending_unchanged_finished,
    GitStatus::Unchanged,
    JobStatus::Finished,
    false,
    false
);
pending_status_case!(
    pending_unchanged_running,
    GitStatus::Unchanged,
    JobStatus::Running,
    false,
    false
);
pending_status_case!(
    pending_unchanged_skipped,
    GitStatus::Unchanged,
    JobStatus::Skipped,
    false,
    false
);
pending_status_case!(
    pending_unchanged_error,
    GitStatus::Unchanged,
    JobStatus::Error,
    false,
    false
);

#[test]
fn pending_status_uses_only_last_operation() {
    let mut ops = PendingOps::new(&repo_path("src/file.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(1),
        git_status: GitStatus::Staged,
        job_status: JobStatus::Finished,
    });
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Finished,
    });
    assert!(!ops.staged());
    assert!(!ops.staging());
}

#[test]
fn pending_status_returns_true_again_for_later_staged_op() {
    let mut ops = PendingOps::new(&repo_path("src/file.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(1),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Finished,
    });
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Staged,
        job_status: JobStatus::Finished,
    });
    assert!(ops.staged());
    assert!(!ops.staging());
}

macro_rules! pending_op_predicate_case {
    ($name:ident, $job:expr, $running:expr, $finished:expr, $error:expr) => {
        #[test]
        fn $name() {
            let op = PendingOp {
                id: PendingOpId(1),
                git_status: GitStatus::Unstaged,
                job_status: $job,
            };
            assert_eq!(op.running(), $running);
            assert_eq!(op.finished(), $finished);
            assert_eq!(op.error(), $error);
        }
    };
}

pending_op_predicate_case!(pending_op_running, JobStatus::Running, true, false, false);
pending_op_predicate_case!(pending_op_finished, JobStatus::Finished, false, true, false);
pending_op_predicate_case!(pending_op_skipped, JobStatus::Skipped, false, true, false);
pending_op_predicate_case!(pending_op_error, JobStatus::Error, false, false, true);

#[test]
fn pending_last_op_errored_only_for_error() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(1),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Error,
    });
    assert!(ops.last_op_errored());
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Finished,
    });
    assert!(!ops.last_op_errored());
}

#[test]
fn pending_last_op_errored_after_success() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(1),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Finished,
    });
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Error,
    });
    assert!(ops.last_op_errored());
}

#[test]
fn pending_max_id_returns_last_entry() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Running,
    });
    ops.ops.push(PendingOp {
        id: PendingOpId(9),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Running,
    });
    assert_eq!(ops.max_id(), PendingOpId(9));
}

#[test]
fn pending_max_id_uses_vec_order_not_numeric_maximum() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(9),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Running,
    });
    ops.ops.push(PendingOp {
        id: PendingOpId(2),
        git_status: GitStatus::Unstaged,
        job_status: JobStatus::Running,
    });
    assert_eq!(ops.max_id(), PendingOpId(2));
}

#[test]
fn pending_op_by_id_finds_matching_operation() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(3),
        git_status: GitStatus::Staged,
        job_status: JobStatus::Finished,
    });
    let found = ops.op_by_id(PendingOpId(3)).unwrap();
    assert_eq!(found.git_status, GitStatus::Staged);
    assert_eq!(found.job_status, JobStatus::Finished);
}

#[test]
fn pending_op_by_id_returns_none_for_missing_id() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(3),
        git_status: GitStatus::Staged,
        job_status: JobStatus::Finished,
    });
    assert!(ops.op_by_id(PendingOpId(4)).is_none());
}

#[test]
fn pending_op_by_id_mut_updates_operation() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    ops.ops.push(PendingOp {
        id: PendingOpId(3),
        git_status: GitStatus::Staged,
        job_status: JobStatus::Running,
    });
    opts_update(&mut ops, PendingOpId(3));
    let op = ops.op_by_id(PendingOpId(3)).unwrap();
    assert_eq!(op.job_status, JobStatus::Finished);
    assert_eq!(op.git_status, GitStatus::Staged);
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn opts_update(ops: &mut PendingOps, id: PendingOpId) {
    let op = ops.op_by_id_mut(id).unwrap();
    op.job_status = JobStatus::Finished;
}

#[test]
fn pending_op_by_id_mut_returns_none_for_missing_id() {
    let mut ops = PendingOps::new(&repo_path("a.rs"));
    assert!(ops.op_by_id_mut(PendingOpId(1)).is_none());
}

#[test]
fn pending_op_id_default_is_zero() {
    assert_eq!(PendingOpId::default(), PendingOpId(0));
}

#[test]
fn pending_op_id_from_u16() {
    assert_eq!(PendingOpId::from(42u16), PendingOpId(42));
}

#[test]
fn pending_op_id_adds_offset() {
    assert_eq!(PendingOpId(10) + 5u16, PendingOpId(15));
}

#[test]
fn pending_op_id_ordering_is_numeric() {
    assert!(PendingOpId(1) < PendingOpId(2));
    assert!(PendingOpId(2) > PendingOpId(1));
    assert_eq!(PendingOpId(3), PendingOpId(3));
}

#[test]
fn pending_ops_summary_empty() {
    let ops = PendingOps::new(&repo_path("src/empty.rs"));
    let summary = <PendingOps as sum_tree::Item>::summary(&ops, ());
    assert_eq!(summary.max_path.as_ref(), ops.repo_path.as_ref().as_ref());
    assert_eq!(summary.item_summary.staged_count, 0);
    assert_eq!(summary.item_summary.staging_count, 0);
}

#[test]
fn pending_ops_summary_counts_staged() {
    let ops = pending_ops_with(GitStatus::Staged, JobStatus::Finished);
    let summary = <PendingOps as sum_tree::Item>::summary(&ops, ());
    assert_eq!(summary.item_summary.staged_count, 1);
    assert_eq!(summary.item_summary.staging_count, 0);
}

#[test]
fn pending_ops_summary_counts_staging() {
    let ops = pending_ops_with(GitStatus::Staged, JobStatus::Running);
    let summary = <PendingOps as sum_tree::Item>::summary(&ops, ());
    assert_eq!(summary.item_summary.staged_count, 0);
    assert_eq!(summary.item_summary.staging_count, 1);
}

#[test]
fn pending_ops_summary_counts_unstaged_as_zero() {
    let ops = pending_ops_with(GitStatus::Unstaged, JobStatus::Finished);
    let summary = <PendingOps as sum_tree::Item>::summary(&ops, ());
    assert_eq!(summary.item_summary.staged_count, 0);
    assert_eq!(summary.item_summary.staging_count, 0);
}

#[test]
fn pending_summary_zero_is_empty_counts() {
    let summary = <PendingOpsSummary as ContextLessSummary>::zero();
    assert_eq!(summary.staged_count, 0);
    assert_eq!(summary.staging_count, 0);
}

#[test]
fn pending_summary_add_summary_accumulates() {
    let mut summary = PendingOpsSummary {
        staged_count: 2,
        staging_count: 3,
    };
    summary.add_summary(&PendingOpsSummary {
        staged_count: 1,
        staging_count: 4,
    });
    assert_eq!(summary.staged_count, 3);
    assert_eq!(summary.staging_count, 7);
}

#[test]
fn pending_ops_keyed_item_key_matches_repo_path() {
    let ops = PendingOps::new(&repo_path("src/key.rs"));
    let key = <PendingOps as sum_tree::KeyedItem>::key(&ops);
    assert_eq!(key.0.as_ref(), ops.repo_path.as_ref().as_ref());
}

#[test]
fn pending_ops_clone_is_equal() {
    let ops = pending_ops_with(GitStatus::Staged, JobStatus::Finished);
    assert_eq!(ops.clone(), ops);
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn queue_entries(queue: &GitJobDebugQueue) -> Vec<serde_json::Value> {
    queue.to_debug_value()["entries"]
        .as_array()
        .unwrap()
        .clone()
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn queue_count(queue: &GitJobDebugQueue, key: &str) -> u64 {
    queue.to_debug_value()["summary"][key].as_u64().unwrap()
}
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn queue_entry(queue: &GitJobDebugQueue) -> serde_json::Value {
    queue_entries(queue).into_iter().next().unwrap()
}

#[test]
fn job_queue_new_has_empty_summary() {
    let queue = GitJobDebugQueue::new();
    let value = queue.to_debug_value();
    assert_eq!(
        value["summary"],
        serde_json::json!({
            "pending": 0,
            "running": 0,
            "finished": 0,
            "skipped": 0,
        })
    );
    assert_eq!(value["entries"], serde_json::json!([]));
}

#[test]
fn job_queue_default_matches_new() {
    let queue = GitJobDebugQueue::default();
    assert_eq!(
        queue.to_debug_value(),
        GitJobDebugQueue::new().to_debug_value()
    );
}

#[test]
fn job_queue_debug_string_matches_value() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    let rendered: serde_json::Value = serde_json::from_str(&queue.to_debug_string()).unwrap();
    assert_eq!(
        rendered["summary"],
        serde_json::json!({
            "pending": 1,
            "running": 0,
            "finished": 0,
            "skipped": 0,
        })
    );
    let entries = rendered["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"].as_u64(), Some(1));
    assert_eq!(entries[0]["description"].as_str(), Some("fetch"));
    assert_eq!(entries[0]["status"].as_str(), Some("Pending"));
    let enqueued = entries[0]["enqueued"].as_str().unwrap();
    assert!(!enqueued.is_empty());
    assert!(enqueued.ends_with(" ago"));
}

#[test]
fn job_queue_add_records_pending_job() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(7, "fetch", None);
    assert_eq!(queue_count(&queue, "pending"), 1);
    assert_eq!(queue_count(&queue, "running"), 0);
    let entry = queue_entry(&queue);
    assert_eq!(entry["id"].as_u64(), Some(7));
    assert_eq!(entry["description"].as_str(), Some("fetch"));
    assert_eq!(entry["key"], serde_json::Value::Null);
    assert_eq!(entry["status"].as_str(), Some("Pending"));
    assert!(entry["enqueued"].as_str().unwrap().ends_with(" ago"));
}

#[test]
fn job_queue_add_with_key_records_key() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "status", Some(SharedString::new_static("repo-key")));
    let entry = queue_entry(&queue);
    assert_eq!(entry["key"].as_str(), Some("repo-key"));
}

#[test]
fn job_queue_entries_preserve_enqueue_order() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(3, "third", None);
    queue.add(1, "first", None);
    queue.add(2, "second", None);
    let ids: Vec<_> = queue_entries(&queue)
        .iter()
        .map(|entry| entry["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![3, 1, 2]);
}

#[test]
fn job_queue_mark_running_moves_pending_to_running() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "checkout", Some(SharedString::new_static("k")));
    queue.mark_running(1);
    assert_eq!(queue_count(&queue, "pending"), 0);
    assert_eq!(queue_count(&queue, "running"), 1);
    let entry = queue_entry(&queue);
    assert_eq!(entry["status"].as_str(), Some("Running"));
    assert_eq!(entry["key"].as_str(), Some("k"));
    assert!(entry["wait_time"].as_str().is_some());
    assert!(
        entry["run_time"]
            .as_str()
            .unwrap()
            .ends_with("(still running)")
    );
}

#[test]
fn job_queue_mark_running_unknown_id_is_noop() {
    let mut queue = GitJobDebugQueue::new();
    queue.mark_running(99);
    assert_eq!(queue_count(&queue, "pending"), 0);
    assert_eq!(queue_count(&queue, "running"), 0);
    assert!(queue_entries(&queue).is_empty());
}

#[test]
fn job_queue_mark_running_twice_is_noop_second_time() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    queue.mark_running(1);
    queue.mark_running(1);
    assert_eq!(queue_count(&queue, "running"), 1);
    assert_eq!(queue_entries(&queue).len(), 1);
}

#[test]
fn job_queue_mark_complete_running_job() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    queue.mark_running(1);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    assert_eq!(queue_count(&queue, "running"), 0);
    assert_eq!(queue_count(&queue, "finished"), 1);
    let entry = queue_entry(&queue);
    assert_eq!(entry["status"].as_str(), Some("Finished"));
    assert!(entry["run_time"].as_str().is_some());
    assert!(!entry["wait_time"].as_str().unwrap().contains("(skipped)"));
}

#[test]
fn job_queue_mark_complete_running_job_skipped() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    queue.mark_running(1);
    queue.mark_complete(1, CompletedJobStatus::Skipped);
    assert_eq!(queue_count(&queue, "skipped"), 1);
    assert_eq!(queue_count(&queue, "finished"), 0);
    let entry = queue_entry(&queue);
    assert_eq!(entry["status"].as_str(), Some("Skipped"));
}

#[test]
fn job_queue_mark_complete_pending_job_never_started() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    assert_eq!(queue_count(&queue, "pending"), 0);
    assert_eq!(queue_count(&queue, "finished"), 1);
    let entry = queue_entry(&queue);
    assert_eq!(entry["status"].as_str(), Some("Finished"));
    assert!(entry["wait_time"].as_str().unwrap().contains("(skipped)"));
    assert_eq!(entry["run_time"], serde_json::Value::Null);
}

#[test]
fn job_queue_mark_complete_unknown_id_is_noop() {
    let mut queue = GitJobDebugQueue::new();
    queue.mark_complete(42, CompletedJobStatus::Finished);
    assert!(queue_entries(&queue).is_empty());
    assert_eq!(queue_count(&queue, "finished"), 0);
}

#[test]
fn job_queue_mark_complete_twice_does_not_duplicate() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "fetch", None);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    queue.mark_complete(1, CompletedJobStatus::Skipped);
    assert_eq!(queue_count(&queue, "finished"), 1);
    assert_eq!(queue_count(&queue, "skipped"), 0);
    assert_eq!(queue_entries(&queue).len(), 1);
}

#[test]
fn job_queue_mark_unfinished_complete_finishes_pending_and_running() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "pending-one", None);
    queue.add(2, "pending-two", None);
    queue.add(3, "running-one", None);
    queue.mark_running(3);
    queue.mark_unfinished_complete(CompletedJobStatus::Finished);
    assert_eq!(queue_count(&queue, "pending"), 0);
    assert_eq!(queue_count(&queue, "running"), 0);
    assert_eq!(queue_count(&queue, "finished"), 3);
    assert_eq!(queue_entries(&queue).len(), 3);
}

#[test]
fn job_queue_mark_unfinished_complete_skipped() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "pending", None);
    queue.add(2, "running", None);
    queue.mark_running(2);
    queue.mark_unfinished_complete(CompletedJobStatus::Skipped);
    assert_eq!(queue_count(&queue, "skipped"), 2);
    assert_eq!(queue_count(&queue, "finished"), 0);
}

#[test]
fn job_queue_mark_unfinished_complete_keeps_existing_completed() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "done", None);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    queue.add(2, "waiting", None);
    queue.mark_unfinished_complete(CompletedJobStatus::Skipped);
    assert_eq!(queue_count(&queue, "finished"), 1);
    assert_eq!(queue_count(&queue, "skipped"), 1);
    assert_eq!(queue_count(&queue, "pending"), 0);
}

#[test]
fn job_queue_mark_unfinished_complete_on_empty_is_noop() {
    let mut queue = GitJobDebugQueue::new();
    queue.mark_unfinished_complete(CompletedJobStatus::Finished);
    assert!(queue_entries(&queue).is_empty());
}

#[test]
fn job_queue_completed_running_order_follows_enqueue_time() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "first", None);
    queue.add(2, "second", None);
    queue.mark_running(2);
    queue.mark_complete(2, CompletedJobStatus::Finished);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    let ids: Vec<_> = queue_entries(&queue)
        .iter()
        .map(|entry| entry["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![1, 2]);
}

#[test]
fn job_queue_bounds_completed_history_to_last_500() {
    let mut queue = GitJobDebugQueue::new();
    for id in 1..=505u64 {
        queue.add(id, "job", None);
        queue.mark_complete(id, CompletedJobStatus::Finished);
    }
    assert_eq!(queue_count(&queue, "finished"), 500);
    let entries = queue_entries(&queue);
    assert_eq!(entries.len(), 500);
    assert_eq!(entries.first().unwrap()["id"].as_u64(), Some(6));
    assert_eq!(entries.last().unwrap()["id"].as_u64(), Some(505));
}

#[test]
fn job_queue_completed_bound_does_not_drop_pending_entries() {
    let mut queue = GitJobDebugQueue::new();
    for id in 1..=500u64 {
        queue.add(id, "job", None);
        queue.mark_complete(id, CompletedJobStatus::Finished);
    }
    queue.add(501, "pending", None);
    assert_eq!(queue_count(&queue, "finished"), 500);
    assert_eq!(queue_count(&queue, "pending"), 1);
    let value = queue.to_debug_value();
    assert_eq!(value["entries"].as_array().unwrap().len(), 501);
}

#[test]
fn job_queue_summary_counts_mixed_states() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "a", None);
    queue.add(2, "b", None);
    queue.add(3, "c", None);
    queue.add(4, "d", None);
    queue.mark_running(2);
    queue.mark_complete(3, CompletedJobStatus::Finished);
    queue.mark_complete(4, CompletedJobStatus::Skipped);
    assert_eq!(queue_count(&queue, "pending"), 1);
    assert_eq!(queue_count(&queue, "running"), 1);
    assert_eq!(queue_count(&queue, "finished"), 1);
    assert_eq!(queue_count(&queue, "skipped"), 1);
}

#[test]
fn job_queue_pending_entry_has_no_timing_fields() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "pending", None);
    let entry = queue_entry(&queue);
    assert!(entry.get("wait_time").is_none());
    assert!(entry.get("run_time").is_none());
}

#[test]
fn job_queue_running_entry_has_timing_fields() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "running", None);
    queue.mark_running(1);
    let entry = queue_entry(&queue);
    assert!(entry.get("wait_time").is_some());
    assert!(entry.get("run_time").is_some());
}

#[test]
fn job_queue_completed_entry_has_timing_fields() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(1, "done", None);
    queue.mark_complete(1, CompletedJobStatus::Finished);
    let entry = queue_entry(&queue);
    assert!(entry.get("wait_time").is_some());
    assert!(entry.get("run_time").is_some());
}

#[test]
fn job_queue_descriptions_and_keys_survive_state_transitions() {
    let mut queue = GitJobDebugQueue::new();
    queue.add(
        5,
        "long-description",
        Some(SharedString::new_static("key-value")),
    );
    queue.mark_running(5);
    queue.mark_complete(5, CompletedJobStatus::Finished);
    let entry = queue_entry(&queue);
    assert_eq!(entry["description"].as_str(), Some("long-description"));
    assert_eq!(entry["key"].as_str(), Some("key-value"));
    assert_eq!(entry["id"].as_u64(), Some(5));
}

macro_rules! image_color_case {
    ($name:ident, $color:expr, $channels:expr, $bits:expr) => {
        #[test]
        fn $name() {
            let info = ImageColorInfo::from_color_type($color).unwrap();
            assert_eq!(info.channels, $channels);
            assert_eq!(info.bits_per_channel, $bits);
            assert_eq!(info.bits_per_pixel(), $channels * $bits);
        }
    };
}

image_color_case!(image_color_l8, ExtendedColorType::L8, 1, 8);
image_color_case!(image_color_l16, ExtendedColorType::L16, 1, 16);
image_color_case!(image_color_la8, ExtendedColorType::La8, 2, 8);
image_color_case!(image_color_la16, ExtendedColorType::La16, 2, 16);
image_color_case!(image_color_rgb8, ExtendedColorType::Rgb8, 3, 8);
image_color_case!(image_color_rgb16, ExtendedColorType::Rgb16, 3, 16);
image_color_case!(image_color_rgba8, ExtendedColorType::Rgba8, 4, 8);
image_color_case!(image_color_rgba16, ExtendedColorType::Rgba16, 4, 16);
image_color_case!(image_color_a8, ExtendedColorType::A8, 1, 8);
image_color_case!(image_color_bgr8, ExtendedColorType::Bgr8, 3, 8);
image_color_case!(image_color_bgra8, ExtendedColorType::Bgra8, 4, 8);
image_color_case!(image_color_cmyk8, ExtendedColorType::Cmyk8, 4, 8);

#[test]
fn image_metadata_rejects_empty_bytes() {
    assert!(ImageItem::compute_metadata_from_bytes(&[]).is_err());
}

#[test]
fn image_metadata_rejects_plain_text_bytes() {
    assert!(ImageItem::compute_metadata_from_bytes(b"not an image").is_err());
}

fn collect_memory(
    range: RangeInclusive<u64>,
    pages: Vec<(PageAddress, PageContents)>,
) -> Vec<MemoryCell> {
    MemoryIterator::new(range, pages.into_iter()).collect()
}

#[test]
fn memory_empty_range_yields_nothing() {
    let range = std::ops::RangeInclusive::new(5, 4);
    let mut iterator =
        MemoryIterator::new(range, Vec::<(PageAddress, PageContents)>::new().into_iter());
    assert_eq!(iterator.next(), None);
}

#[test]
fn memory_single_unmapped_cell() {
    assert_eq!(collect_memory(0..=0, vec![]), vec![MemoryCell(None)]);
}

#[test]
fn memory_unmapped_page_entry_yields_none_cells() {
    let pages = vec![(PageAddress(0), PageContents::Unmapped)];
    assert_eq!(
        collect_memory(0..=2, pages),
        vec![MemoryCell(None), MemoryCell(None), MemoryCell(None)]
    );
}

#[test]
fn memory_single_mapped_cell() {
    let pages = vec![(PageAddress(0), PageContents::mapped(vec![7]))];
    assert_eq!(collect_memory(0..=0, pages), vec![MemoryCell(Some(7))]);
}

#[test]
fn memory_mapped_prefix() {
    let pages = vec![(PageAddress(0), PageContents::mapped(vec![10, 11, 12]))];
    assert_eq!(
        collect_memory(0..=2, pages),
        vec![
            MemoryCell(Some(10)),
            MemoryCell(Some(11)),
            MemoryCell(Some(12))
        ]
    );
}

#[test]
fn memory_mapped_offset_range() {
    let pages = vec![(PageAddress(0), PageContents::mapped((10..20).collect()))];
    assert_eq!(
        collect_memory(5..=7, pages),
        vec![
            MemoryCell(Some(15)),
            MemoryCell(Some(16)),
            MemoryCell(Some(17))
        ]
    );
}

#[test]
fn memory_mapped_deep_offset_range() {
    let pages = vec![(
        PageAddress(0),
        PageContents::mapped((0..200).map(|v| v as u8).collect()),
    )];
    assert_eq!(
        collect_memory(100..=102, pages),
        vec![
            MemoryCell(Some(100)),
            MemoryCell(Some(101)),
            MemoryCell(Some(102))
        ]
    );
}

#[test]
fn memory_range_beyond_mapped_length_is_unmapped() {
    let pages = vec![(PageAddress(0), PageContents::mapped(vec![1, 2]))];
    assert_eq!(
        collect_memory(0..=4, pages),
        vec![
            MemoryCell(Some(1)),
            MemoryCell(Some(2)),
            MemoryCell(None),
            MemoryCell(None),
            MemoryCell(None),
        ]
    );
}

#[test]
fn memory_range_starting_beyond_mapped_length_is_unmapped() {
    let pages = vec![(PageAddress(0), PageContents::mapped(vec![1, 2, 3, 4, 5]))];
    assert_eq!(
        collect_memory(10..=12, pages),
        vec![MemoryCell(None), MemoryCell(None), MemoryCell(None)]
    );
}

#[test]
fn memory_page_outside_range_is_ignored() {
    let pages = vec![(PageAddress(10), PageContents::mapped(vec![9]))];
    assert_eq!(
        collect_memory(0..=3, pages),
        vec![
            MemoryCell(None),
            MemoryCell(None),
            MemoryCell(None),
            MemoryCell(None)
        ]
    );
}

#[test]
fn memory_single_mapped_cell_inside_range() {
    let pages = vec![(PageAddress(5), PageContents::mapped(vec![1]))];
    let mut expected = vec![MemoryCell(None); 5];
    expected.push(MemoryCell(Some(1)));
    expected.extend(std::iter::repeat_n(MemoryCell(None), 5));
    assert_eq!(collect_memory(0..=10, pages), expected);
}

#[test]
fn memory_multiple_mapped_bytes_inside_range() {
    let pages = vec![(PageAddress(5), PageContents::mapped(vec![1, 2, 3]))];
    let mut expected = vec![MemoryCell(None); 5];
    expected.extend([
        MemoryCell(Some(1)),
        MemoryCell(Some(2)),
        MemoryCell(Some(3)),
    ]);
    expected.push(MemoryCell(None));
    assert_eq!(collect_memory(0..=8, pages), expected);
}

#[test]
fn memory_adjacent_pages_are_continuous() {
    let page_data: Vec<u8> = (0..256).map(|v| v as u8).cycle().take(4096).collect();
    let pages = vec![
        (PageAddress(0), PageContents::mapped(page_data.clone())),
        (PageAddress(4096), PageContents::mapped(page_data)),
    ];
    assert_eq!(
        collect_memory(4094..=4098, pages),
        vec![
            MemoryCell(Some(254)),
            MemoryCell(Some(255)),
            MemoryCell(Some(0)),
            MemoryCell(Some(1)),
            MemoryCell(Some(2)),
        ]
    );
}

#[test]
fn memory_mapped_empty_contents_yields_none() {
    let pages = vec![(PageAddress(0), PageContents::mapped(vec![]))];
    assert_eq!(collect_memory(0..=0, pages), vec![MemoryCell(None)]);
}

#[test]
fn memory_adjacent_unmapped_cells() {
    assert_eq!(
        collect_memory(10..=12, vec![]),
        vec![MemoryCell(None), MemoryCell(None), MemoryCell(None)]
    );
}

#[test]
fn memory_cell_ordering_and_equality() {
    assert_eq!(MemoryCell(None), MemoryCell(None));
    assert!(MemoryCell(None) < MemoryCell(Some(0)));
    assert!(MemoryCell(Some(1)) < MemoryCell(Some(2)));
}

#[test]
fn memory_cell_has_value() {
    assert_eq!(MemoryCell(Some(200)), MemoryCell(Some(200)));
    assert_ne!(MemoryCell(Some(200)), MemoryCell(Some(201)));
}

#[test]
fn page_address_ordering_and_equality() {
    assert!(PageAddress(1) < PageAddress(2));
    assert_eq!(PageAddress(4096), PageAddress(4096));
    assert_ne!(PageAddress(0), PageAddress(4096));
}

#[test]
fn page_contents_mapped_variant_has_arc_contents() {
    assert!(matches!(
        PageContents::mapped(vec![1, 2, 3]),
        PageContents::Mapped(_)
    ));
}

#[test]
fn page_contents_unmapped_variant_matches() {
    assert!(matches!(PageContents::Unmapped, PageContents::Unmapped));
}

#[test]
fn page_address_debug_format() {
    assert_eq!(format!("{:?}", PageAddress(17)), "PageAddress(17)");
}

macro_rules! yarn_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let resolved = resolve_virtual(Path::new($input));
            let expected: Option<&Path> = $expected;
            assert_eq!(resolved.as_deref(), expected);
        }
    };
}

yarn_case!(yarn_nonvirtual_absolute, "/a/b/c", None);
yarn_case!(yarn_nonvirtual_relative, "a/b", None);
yarn_case!(yarn_nonvirtual_empty, "", None);
yarn_case!(yarn_nonvirtual_slash, "/", None);
yarn_case!(yarn_nonvirtual_similar_name, "/a/__virtual__x/h/0/b", None);
yarn_case!(
    yarn_basic_pop_zero,
    "/path/to/some/folder/__virtual__/a0b1c2d3/0/subpath/file.dat",
    Some(Path::new("/path/to/some/folder/subpath/file.dat"))
);
yarn_case!(
    yarn_pop_one,
    "/path/to/some/folder/__virtual__/a0b1c2d3/1/subpath/file.dat",
    Some(Path::new("/path/to/some/subpath/file.dat"))
);
yarn_case!(
    yarn_pop_two,
    "/a/b/__virtual__/h/2/c",
    Some(Path::new("/c"))
);
yarn_case!(
    yarn_pop_two_with_tail,
    "/a/b/__virtual__/h/2/d/e",
    Some(Path::new("/d/e"))
);
yarn_case!(
    yarn_pop_beyond_root_stays_root,
    "/a/__virtual__/h/5/file",
    Some(Path::new("/file"))
);
yarn_case!(
    yarn_relative_pop_one,
    "a/__virtual__/h/1/b/c",
    Some(Path::new("b/c"))
);
yarn_case!(
    yarn_relative_pop_zero,
    "a/__virtual__/h/0/b",
    Some(Path::new("a/b"))
);
yarn_case!(
    yarn_relative_pop_two,
    "a/b/c/__virtual__/h/2/d",
    Some(Path::new("a/d"))
);
yarn_case!(
    yarn_relative_pop_beyond_components,
    "a/__virtual__/h/3/d",
    Some(Path::new("d"))
);
yarn_case!(
    yarn_virtual_first_segment,
    "/__virtual__/h/0/x",
    Some(Path::new("/x"))
);
yarn_case!(
    yarn_trailing_virtual_segment,
    "/a/__virtual__/h/0",
    Some(Path::new("/a"))
);
yarn_case!(
    yarn_only_virtual_segment,
    "__virtual__/h/0",
    Some(Path::new(""))
);
yarn_case!(
    yarn_hash_ignored,
    "/a/__virtual__/arbitrary-hash/0/file",
    Some(Path::new("/a/file"))
);
yarn_case!(
    yarn_two_virtual_segments,
    "/a/b/__virtual__/h1/1/c/__virtual__/h2/0/d",
    Some(Path::new("/a/c/d"))
);
yarn_case!(yarn_missing_hash, "/a/__virtual__", None);
yarn_case!(yarn_missing_pop_count, "/a/__virtual__/h", None);
yarn_case!(
    yarn_non_numeric_pop_count,
    "/a/__virtual__/h/abc/file",
    None
);
yarn_case!(yarn_negative_pop_count, "/a/__virtual__/h/-1/file", None);
yarn_case!(
    yarn_overflow_pop_count,
    "/a/__virtual__/h/999999999999999999999999/file",
    None
);

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn trie_path(path: &str) -> TriePath {
    TriePath::new(RelPath::from_unix_str(path).unwrap())
}

fn walk_paths<L: Ord + Clone>(trie: &RootPathTrie<L>, path: &str) -> Vec<String> {
    let mut result = Vec::new();
    trie.walk(&trie_path(path), &mut |visited, _| {
        result.push(visited.as_unix_str().to_string());
        ControlFlow::Continue(())
    });
    result
}

#[test]
fn trie_empty_walk_visits_nothing() {
    let trie = RootPathTrie::<u32>::new();
    assert!(walk_paths(&trie, "a/b").is_empty());
}

#[test]
fn trie_default_walk_visits_nothing() {
    let trie = RootPathTrie::<u32>::default();
    assert!(walk_paths(&trie, "a/b").is_empty());
}

#[test]
fn trie_walk_missing_path_visits_nothing() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    assert!(walk_paths(&trie, "x/y").is_empty());
}

#[test]
fn trie_single_exact_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_root_label_visited_for_empty_path() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path(""), 1, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, ""), vec![""]);
}

#[test]
fn trie_ancestor_query_does_not_see_descendant_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    assert!(walk_paths(&trie, "a").is_empty());
}

#[test]
fn trie_descendant_query_sees_ancestor_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b/c/d"), vec!["a/b"]);
}

#[test]
fn trie_query_prefix_shorter_than_label_is_empty() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b/c"), 1, LabelPresence::Present);
    assert!(walk_paths(&trie, "a/b").is_empty());
}

#[test]
fn trie_multiple_labels_on_node_are_sorted_by_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a"), 2, LabelPresence::Present);
    trie.insert(&trie_path("a"), 1, LabelPresence::KnownAbsent);
    let mut collected = Vec::new();
    trie.walk(&trie_path("a"), &mut |path, labels| {
        collected.push((path.as_unix_str().to_string(), labels.len()));
        let entries: Vec<_> = labels.keys().copied().collect();
        collected.push(("".to_string(), entries[0] as usize));
        collected.push(("".to_string(), entries[1] as usize));
        ControlFlow::Continue(())
    });
    assert_eq!(collected[0], ("a".to_string(), 2));
    assert_eq!(collected[1].1, 1);
    assert_eq!(collected[2].1, 2);
}

#[test]
fn trie_multiple_labels_preserve_presence_values() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a"), 7, LabelPresence::Present);
    trie.insert(&trie_path("a"), 3, LabelPresence::KnownAbsent);
    trie.walk(&trie_path("a"), &mut |_, labels| {
        assert_eq!(labels.get(&7), Some(&LabelPresence::Present));
        assert_eq!(labels.get(&3), Some(&LabelPresence::KnownAbsent));
        ControlFlow::Continue(())
    });
}

#[test]
fn trie_walks_root_to_leaf() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b"), 2, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 3, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b/c"), vec!["a", "a/b", "a/b/c"]);
}

#[test]
fn trie_branch_a_b_only() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_branch_a_c_only() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/c"), vec!["a/c"]);
}

#[test]
fn trie_branch_descendant_does_not_cross() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b/c"), vec!["a/b"]);
}

#[test]
fn trie_branch_common_parent_unlabeled() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    assert!(walk_paths(&trie, "a").is_empty());
}

#[test]
fn trie_shared_prefix_visits_labeled_parent_only() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c/d"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b/c"), vec!["a/b"]);
}

#[test]
fn trie_shared_prefix_walk_exact_parent() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c/d"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_shared_prefix_walk_exact_leaf() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c/d"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b/c/d"), vec!["a/b", "a/b/c/d"]);
}

#[test]
fn trie_break_at_first_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b"), 2, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 3, LabelPresence::Present);
    let mut visited = Vec::new();
    trie.walk(&trie_path("a/b/c"), &mut |path, _| {
        visited.push(path.as_unix_str().to_string());
        ControlFlow::Break(())
    });
    assert_eq!(visited.len(), 1);
}

#[test]
fn trie_break_at_second_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b"), 2, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 3, LabelPresence::Present);
    let mut visited = Vec::new();
    trie.walk(&trie_path("a/b/c"), &mut |path, _| {
        visited.push(path.as_unix_str().to_string());
        if visited.len() == 2 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert_eq!(visited, vec!["a", "a/b"]);
}

#[test]
fn trie_root_and_child_labels_both_visited() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path(""), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b"), 2, LabelPresence::Present);
    assert_eq!(walk_paths(&trie, "a/b"), vec!["", "a/b"]);
}

#[test]
fn trie_remove_leaf_keeps_parent_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b/c"));
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_remove_leaf_not_visited_by_descendant() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b/c"));
    assert_eq!(walk_paths(&trie, "a/b/c"), vec!["a/b"]);
}

#[test]
fn trie_remove_middle_removes_entire_subtree() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b"));
    assert!(walk_paths(&trie, "a/b/c").is_empty());
}

#[test]
fn trie_remove_middle_removes_middle_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/b/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b"));
    assert!(walk_paths(&trie, "a/b").is_empty());
}

#[test]
fn trie_remove_nonexistent_path_is_noop() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.remove(&trie_path("x/y"));
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_remove_nonexistent_leaf_is_noop() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.remove(&trie_path("a/b/c"));
    assert_eq!(walk_paths(&trie, "a/b"), vec!["a/b"]);
}

#[test]
fn trie_remove_sibling_keeps_other_branch() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b"));
    assert_eq!(walk_paths(&trie, "a/c"), vec!["a/c"]);
}

#[test]
fn trie_remove_sibling_clears_removed_branch() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.insert(&trie_path("a/c"), 2, LabelPresence::Present);
    trie.remove(&trie_path("a/b"));
    assert!(walk_paths(&trie, "a/b").is_empty());
}

#[test]
fn trie_remove_root_path_keeps_labels() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path(""), 1, LabelPresence::Present);
    trie.remove(&trie_path(""));
    assert_eq!(walk_paths(&trie, ""), vec![""]);
}

#[test]
fn trie_trie_path_from_rel_path() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    let from = TriePath::from(RelPath::from_unix_str("a/b").unwrap());
    let mut visited = Vec::new();
    trie.walk(&from, &mut |path, _| {
        visited.push(path.as_unix_str().to_string());
        ControlFlow::Continue(())
    });
    assert_eq!(visited, vec!["a/b"]);
}

#[test]
fn trie_label_presence_ordering() {
    assert!(LabelPresence::KnownAbsent < LabelPresence::Present);
    assert_eq!(LabelPresence::Present, LabelPresence::Present);
}

#[test]
fn trie_distinct_labels_at_same_depth_are_independent() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/x"), 10, LabelPresence::Present);
    trie.insert(&trie_path("a/y"), 20, LabelPresence::Present);
    trie.walk(&trie_path("a/x"), &mut |_, labels| {
        assert!(labels.contains_key(&10));
        assert!(!labels.contains_key(&20));
        ControlFlow::Continue(())
    });
    trie.walk(&trie_path("a/y"), &mut |_, labels| {
        assert!(labels.contains_key(&20));
        assert!(!labels.contains_key(&10));
        ControlFlow::Continue(())
    });
}

#[test]
fn trie_reinsert_after_remove_restores_label() {
    let mut trie = RootPathTrie::<u32>::new();
    trie.insert(&trie_path("a/b"), 1, LabelPresence::Present);
    trie.remove(&trie_path("a/b"));
    trie.insert(&trie_path("a/b"), 2, LabelPresence::KnownAbsent);
    trie.walk(&trie_path("a/b"), &mut |_, labels| {
        assert_eq!(labels.get(&2), Some(&LabelPresence::KnownAbsent));
        assert!(!labels.contains_key(&1));
        ControlFlow::Continue(())
    });
}
