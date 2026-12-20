use std::path::{Path, PathBuf};

use collections::HashSet;
use git::repository::{Branch, CommitSummary, CreateWorktreeTarget, Worktree as GitWorktree};
use gpui::SharedString;

use super::*;
use crate::worktree_service::{
    RemoteBranchName, WorktreeCreateTarget, resolve_worktree_branch_target,
};
use zed_actions::NewWorktreeBranchTarget;

fn git_branch(ref_name: &str, is_head: bool, timestamp: i64) -> Branch {
    Branch {
        is_head,
        ref_name: SharedString::from(ref_name.to_string()),
        upstream: None,
        most_recent_commit: Some(CommitSummary {
            sha: SharedString::from("deadbeef".to_string()),
            subject: SharedString::from("commit".to_string()),
            commit_timestamp: timestamp,
            author_name: SharedString::from("author".to_string()),
            has_parent: true,
        }),
    }
}

fn git_branch_without_commit(ref_name: &str) -> Branch {
    Branch {
        is_head: false,
        ref_name: SharedString::from(ref_name.to_string()),
        upstream: None,
        most_recent_commit: None,
    }
}

fn worktree(path: &str, branch: Option<&str>, is_main: bool) -> GitWorktree {
    GitWorktree {
        path: PathBuf::from(path),
        ref_name: branch.map(|name| SharedString::from(format!("refs/heads/{name}"))),
        sha: SharedString::from("deadbeef".to_string()),
        is_main,
        is_bare: false,
    }
}

fn bare_worktree(path: &str, branch: Option<&str>) -> GitWorktree {
    GitWorktree {
        is_bare: true,
        ..worktree(path, branch, false)
    }
}

fn loaded(
    branches: Vec<Branch>,
    worktrees: Vec<GitWorktree>,
    default_branch: Option<&str>,
) -> LoadedRefs {
    LoadedRefs::new(RepositoryRefs {
        branches,
        worktrees,
        default_branch: default_branch.map(|name| SharedString::from(name.to_string())),
        anchor_path: PathBuf::from("/work/app"),
    })
}

fn local_entry(name: &str) -> BranchEntry {
    BranchEntry {
        name: SharedString::from(name.to_string()),
        kind: RefKind::Local,
        is_head: false,
        is_default: false,
        checked_out_at: None,
    }
}

fn remote_entry(name: &str) -> BranchEntry {
    BranchEntry {
        kind: RefKind::Remote(RemoteBranchName::parse(name).expect("remote branch name")),
        ..local_entry(name)
    }
}

fn new_choice<'a>(name: &str, base: Option<&'a BranchEntry>) -> BranchChoice<'a> {
    BranchChoice {
        mode: BranchMode::New,
        new_branch_name: name.to_string(),
        base,
        checkout: None,
    }
}

fn existing_choice(checkout: Option<&BranchEntry>) -> BranchChoice<'_> {
    BranchChoice {
        mode: BranchMode::Existing,
        new_branch_name: String::new(),
        base: None,
        checkout,
    }
}

macro_rules! branch_name_valid_cases {
    ($(($name:ident, $value:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(is_valid_branch_name($value), "{:?}", $value);
            }
        )*
    };
}

macro_rules! branch_name_invalid_cases {
    ($(($name:ident, $value:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(!is_valid_branch_name($value), "{:?}", $value);
            }
        )*
    };
}

branch_name_valid_cases![
    (branch_name_valid_simple, "topic"),
    (branch_name_valid_dotted, "release/1.2.3"),
    (branch_name_valid_at_in_word, "user@host"),
    (branch_name_valid_underscore, "my_branch"),
    (branch_name_valid_slash_nested, "a/b/c/d"),
    (branch_name_valid_mixed_unicode, "фича/🚀/one"),
    (branch_name_valid_digits, "123/456"),
    (branch_name_valid_c1_control, "a\u{85}b"),
    (branch_name_valid_non_breaking_space, "a\u{a0}b"),
    (branch_name_valid_double_underscore, "a__b"),
    (branch_name_valid_lock_inside, "a.lock.b"),
    (branch_name_valid_plus, "a+b"),
];

branch_name_invalid_cases![
    (branch_name_invalid_empty, ""),
    (branch_name_invalid_at_only, "@"),
    (branch_name_invalid_head, "HEAD"),
    (branch_name_invalid_leading_dash, "-topic"),
    (branch_name_invalid_leading_slash, "/topic"),
    (branch_name_invalid_trailing_slash, "topic/"),
    (branch_name_invalid_trailing_dot, "topic."),
    (branch_name_invalid_double_dot, "a..b"),
    (branch_name_invalid_double_slash, "a//b"),
    (branch_name_invalid_at_brace, "a@{1}"),
    (branch_name_invalid_space, "a b"),
    (branch_name_invalid_tab, "a\tb"),
    (branch_name_invalid_newline, "a\nb"),
    (branch_name_invalid_tilde, "a~b"),
    (branch_name_invalid_caret, "a^b"),
    (branch_name_invalid_colon, "a:b"),
    (branch_name_invalid_question, "a?b"),
    (branch_name_invalid_star, "a*b"),
    (branch_name_invalid_open_bracket, "a[b"),
    (branch_name_invalid_backslash, "a\\b"),
    (branch_name_invalid_del, "a\u{7f}b"),
    (branch_name_invalid_nul, "a\u{0}b"),
    (branch_name_invalid_hidden_root, ".hidden"),
    (branch_name_invalid_hidden_nested, "a/.hidden"),
    (branch_name_invalid_lock_root, "a.lock"),
    (branch_name_invalid_lock_nested, "a/b.lock/c"),
    (branch_name_invalid_trailing_dot_component, "a/b."),
    (branch_name_invalid_dot_component, "a/./b"),
];

#[test]
fn folder_name_problem_empty_message() {
    assert_eq!(
        folder_name_problem("").as_deref(),
        Some("Specify the name of the worktree folder")
    );
}

#[test]
fn folder_name_problem_dot_and_double_dot() {
    assert_eq!(
        folder_name_problem(".").as_deref(),
        Some(". cannot be a folder name")
    );
    assert_eq!(
        folder_name_problem("..").as_deref(),
        Some(".. cannot be a folder name")
    );
}

#[test]
fn folder_name_problem_slash_backslash_colon() {
    for name in ["a/b", "a\\b", "a:b"] {
        assert_eq!(
            folder_name_problem(name).as_deref(),
            Some("The folder name cannot contain /, \\ or :"),
            "{name:?}"
        );
    }
}

#[test]
fn folder_name_problem_allows_regular_names() {
    for name in [
        "worktree",
        "my worktree",
        "ветка",
        ".hidden",
        "a-b_c.d",
        "a..b",
        "a b/c",
    ] {
        if name.contains('/') {
            assert!(folder_name_problem(name).is_some());
        } else {
            assert_eq!(folder_name_problem(name), None, "{name:?}");
        }
    }
}

#[test]
fn worktree_folder_name_keeps_clean_branch() {
    assert_eq!(worktree_folder_name("feature-login"), "feature-login");
}

#[test]
fn worktree_folder_name_replaces_separators_and_spaces() {
    assert_eq!(worktree_folder_name("feature/login"), "feature_login");
    assert_eq!(worktree_folder_name("a b\tc"), "a_b_c");
    assert_eq!(worktree_folder_name("a:b\\c"), "a_b_c");
}

#[test]
fn worktree_folder_name_trims_trailing_dashes_underscores_dots() {
    assert_eq!(worktree_folder_name("branch---"), "branch");
    assert_eq!(worktree_folder_name("branch___"), "branch");
    assert_eq!(worktree_folder_name("branch..."), "branch");
    assert_eq!(worktree_folder_name("branch-_."), "branch");
}

#[test]
fn worktree_folder_name_keeps_leading_separators() {
    assert_eq!(worktree_folder_name("-branch"), "-branch");
    assert_eq!(worktree_folder_name("_branch"), "_branch");
}

#[test]
fn worktree_folder_name_falls_back_for_blank_results() {
    assert_eq!(worktree_folder_name(""), "worktree");
    assert_eq!(worktree_folder_name("---"), "worktree");
    assert_eq!(worktree_folder_name("///"), "worktree");
    assert_eq!(worktree_folder_name("   "), "worktree");
}

#[test]
fn worktree_folder_name_preserves_unicode_and_emoji() {
    assert_eq!(worktree_folder_name("ветка/🚀"), "ветка_🚀");
}

#[test]
fn resolve_location_empty_and_whitespace_are_errors() {
    assert_eq!(
        resolve_location(""),
        Err("Specify where to put the worktree".to_string())
    );
    assert_eq!(
        resolve_location("   "),
        Err("Specify where to put the worktree".to_string())
    );
}

#[test]
fn resolve_location_relative_is_error() {
    assert_eq!(
        resolve_location("worktrees/x"),
        Err("The location must be an absolute path".to_string())
    );
    assert_eq!(
        resolve_location("./x"),
        Err("The location must be an absolute path".to_string())
    );
}

#[test]
fn resolve_location_keeps_absolute_path() {
    assert_eq!(
        resolve_location("/work/trees"),
        Ok(PathBuf::from("/work/trees"))
    );
}

#[test]
fn resolve_location_trims_whitespace() {
    assert_eq!(
        resolve_location("  /work/trees  "),
        Ok(PathBuf::from("/work/trees"))
    );
}

#[test]
fn resolve_location_removes_current_dir_components() {
    assert_eq!(resolve_location("/a/./b/./c"), Ok(PathBuf::from("/a/b/c")));
}

#[test]
fn resolve_location_resolves_parent_components() {
    assert_eq!(resolve_location("/a/b/../c"), Ok(PathBuf::from("/a/c")));
    assert_eq!(resolve_location("/a/b/c/.."), Ok(PathBuf::from("/a/b")));
}

#[test]
fn resolve_location_clamps_parent_dirs_at_root() {
    assert_eq!(resolve_location("/../b"), Ok(PathBuf::from("/b")));
    assert_eq!(resolve_location("/a/../../b"), Ok(PathBuf::from("/b")));
}

#[test]
fn resolve_location_normalizes_repeated_slashes_and_trailing_slash() {
    assert_eq!(resolve_location("/a//b/"), Ok(PathBuf::from("/a/b")));
}

#[test]
fn resolve_location_root_is_root() {
    assert_eq!(resolve_location("/"), Ok(PathBuf::from("/")));
}

#[test]
fn resolve_location_expands_tilde_to_home() {
    assert_eq!(resolve_location("~"), Ok(util::paths::home_dir().clone()));
}

#[test]
fn resolve_location_expands_tilde_subpath() {
    assert_eq!(
        resolve_location("~/worktrees/app"),
        Ok(util::paths::home_dir().join("worktrees/app"))
    );
}

#[test]
fn resolve_location_does_not_expand_tilde_with_space() {
    assert_eq!(
        resolve_location("~ /x"),
        Err("The location must be an absolute path".to_string())
    );
}

#[test]
fn resolve_location_keeps_unicode_absolute_path() {
    assert_eq!(
        resolve_location("/работа/дерево"),
        Ok(PathBuf::from("/работа/дерево"))
    );
}

#[test]
fn worktree_path_for_joins_valid_location_and_folder() {
    assert_eq!(
        worktree_path_for(Ok(PathBuf::from("/work")), "feature_login"),
        Some(PathBuf::from("/work/feature_login"))
    );
}

#[test]
fn worktree_path_for_rejects_bad_folder() {
    assert_eq!(
        worktree_path_for(Ok(PathBuf::from("/work")), "bad/name"),
        None
    );
}

#[test]
fn worktree_path_for_rejects_bad_location() {
    assert_eq!(worktree_path_for(Err("bad".to_string()), "folder"), None);
}

#[test]
fn location_problem_for_reports_folder_problem_first() {
    let problem = location_problem_for(
        "",
        Err("location error".to_string()),
        None,
        &PathStatus::Available,
    );
    assert_eq!(
        problem.as_deref(),
        Some("Specify the name of the worktree folder")
    );
}

#[test]
fn location_problem_for_reports_location_error() {
    let problem = location_problem_for(
        "folder",
        Err("The location must be an absolute path".to_string()),
        None,
        &PathStatus::Available,
    );
    assert_eq!(
        problem.as_deref(),
        Some("The location must be an absolute path")
    );
}

#[test]
fn location_problem_for_reports_existing_worktree_path() {
    let path = PathBuf::from("/work/trees/folder");
    let paths: HashSet<PathBuf> = [path].into_iter().collect();
    let problem = location_problem_for(
        "folder",
        Ok(PathBuf::from("/work/trees")),
        Some(&paths),
        &PathStatus::Available,
    );
    assert_eq!(
        problem,
        Some("A worktree already exists at /work/trees/folder".to_string())
    );
}

#[test]
fn location_problem_for_accepts_checking_and_available() {
    assert_eq!(
        location_problem_for(
            "folder",
            Ok(PathBuf::from("/work")),
            None,
            &PathStatus::Checking
        ),
        None
    );
    assert_eq!(
        location_problem_for(
            "folder",
            Ok(PathBuf::from("/work")),
            None,
            &PathStatus::Available
        ),
        None
    );
}

#[test]
fn location_problem_for_reports_not_empty_folder() {
    let problem = location_problem_for(
        "folder",
        Ok(PathBuf::from("/work")),
        None,
        &PathStatus::NotEmpty,
    );
    assert_eq!(
        problem,
        Some("/work/folder already exists and is not empty".to_string())
    );
}

#[test]
fn location_problem_for_reports_not_a_directory() {
    let problem = location_problem_for(
        "folder",
        Ok(PathBuf::from("/work")),
        None,
        &PathStatus::NotADirectory,
    );
    assert_eq!(problem, Some("/work/folder is a file".to_string()));
}

#[test]
fn location_problem_for_reports_file_blocking_parent() {
    let problem = location_problem_for(
        "folder",
        Ok(PathBuf::from("/work")),
        None,
        &PathStatus::UnderAFile(PathBuf::from("/work/file")),
    );
    assert_eq!(problem, Some("/work/file is a file".to_string()));
}

#[test]
fn location_problem_for_reports_unreadable_path() {
    let problem = location_problem_for(
        "folder",
        Ok(PathBuf::from("/work")),
        None,
        &PathStatus::Unreadable("permission denied".to_string()),
    );
    assert_eq!(
        problem,
        Some("Cannot read /work/folder: permission denied".to_string())
    );
}

#[test]
fn branch_problem_for_new_requires_valid_name() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(
        branch_problem_for(&new_choice("bad name", None), &refs).as_deref(),
        Some("bad name is not a valid branch name")
    );
}

#[test]
fn branch_problem_for_new_requires_base() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(
        branch_problem_for(&new_choice("feature", None), &refs).as_deref(),
        Some("Choose the branch to base the new one on")
    );
}

#[test]
fn branch_problem_for_new_accepts_valid_name_and_base() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let base = local_entry("main");
    assert_eq!(
        branch_problem_for(&new_choice("feature", Some(&base)), &refs),
        None
    );
}

#[test]
fn branch_problem_for_existing_requires_checkout() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(
        branch_problem_for(&existing_choice(None), &refs).as_deref(),
        Some("Choose the branch to check out")
    );
}

#[test]
fn branch_problem_for_existing_reports_checked_out_branch() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let mut entry = local_entry("main");
    entry.checked_out_at = Some(PathBuf::from("/work/main-wt"));
    let problem = branch_problem_for(&existing_choice(Some(&entry)), &refs).expect("problem");
    assert!(problem.starts_with("main is checked out in "));
    assert!(problem.ends_with("main-wt"));
}

#[test]
fn branch_problem_for_existing_accepts_free_branch() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let entry = local_entry("main");
    assert_eq!(
        branch_problem_for(&existing_choice(Some(&entry)), &refs),
        None
    );
}

#[test]
fn worktree_branch_new_local_base() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let base = local_entry("main");
    let branch = worktree_branch(&new_choice("feature", Some(&base)), &refs).expect("branch");
    assert_eq!(
        branch,
        WorktreeBranch::New {
            name: "feature".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        }
    );
}

#[test]
fn worktree_branch_new_remote_base_records_remote() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let base = remote_entry("origin/main");
    let branch = worktree_branch(&new_choice("feature", Some(&base)), &refs).expect("branch");
    assert_eq!(
        branch,
        WorktreeBranch::New {
            name: "feature".to_string(),
            base_ref: "refs/remotes/origin/main".to_string(),
            base_remote: Some(RemoteBranchName::parse("origin/main").unwrap()),
        }
    );
}

#[test]
fn worktree_branch_new_other_base_uses_git_ref() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let base = BranchEntry {
        kind: RefKind::Other {
            git_ref: "refs/tags/v1".to_string(),
        },
        ..local_entry("v1")
    };
    let branch = worktree_branch(&new_choice("feature", Some(&base)), &refs).expect("branch");
    assert_eq!(
        branch,
        WorktreeBranch::New {
            name: "feature".to_string(),
            base_ref: "refs/tags/v1".to_string(),
            base_remote: None,
        }
    );
}

#[test]
fn worktree_branch_new_without_base_errors() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(
        worktree_branch(&new_choice("feature", None), &refs),
        Err("Choose the branch to base the new one on".to_string())
    );
}

#[test]
fn worktree_branch_existing_local() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    let entry = local_entry("main");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&entry)), &refs),
        Ok(WorktreeBranch::Existing {
            name: "main".to_string()
        })
    );
}

#[test]
fn worktree_branch_existing_remote_with_local_twin_checks_out_local() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/remotes/origin/main", false, 5),
        ],
        Vec::new(),
        None,
    );
    let entry = remote_entry("origin/main");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&entry)), &refs),
        Ok(WorktreeBranch::Existing {
            name: "main".to_string()
        })
    );
}

#[test]
fn worktree_branch_existing_remote_without_local_twin_tracks_it() {
    let refs = loaded(
        vec![git_branch("refs/remotes/origin/feature", false, 5)],
        Vec::new(),
        None,
    );
    let entry = remote_entry("origin/feature");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&entry)), &refs),
        Ok(WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/feature").unwrap()
        })
    );
}

#[test]
fn worktree_branch_existing_without_choice_errors() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(
        worktree_branch(&existing_choice(None), &refs),
        Err("Choose the branch to check out".to_string())
    );
}

#[test]
fn suggested_folder_name_for_new_branch_sanitizes() {
    let choice = new_choice("feature/login", None);
    assert_eq!(suggested_folder_name(&choice), "feature_login");
}

#[test]
fn suggested_folder_name_for_empty_new_branch_is_empty() {
    let choice = new_choice("", None);
    assert_eq!(suggested_folder_name(&choice), "");
}

#[test]
fn suggested_folder_name_for_existing_local_sanitizes() {
    let entry = local_entry("feature/login");
    assert_eq!(
        suggested_folder_name(&existing_choice(Some(&entry))),
        "feature_login"
    );
}

#[test]
fn suggested_folder_name_for_existing_remote_uses_local_branch_name() {
    let entry = remote_entry("origin/feature/login");
    assert_eq!(
        suggested_folder_name(&existing_choice(Some(&entry))),
        "feature_login"
    );
}

#[test]
fn suggested_folder_name_without_checkout_is_empty() {
    assert_eq!(suggested_folder_name(&existing_choice(None)), "");
}

#[test]
fn choices_to_remember_keeps_non_default_location() {
    let remembered = choices_to_remember(
        Some(PathBuf::from("/custom")),
        Some(PathBuf::from("/default")),
        BranchMode::New,
        None,
    );
    assert_eq!(remembered.location.as_deref(), Some("/custom"));
    assert_eq!(remembered.mode, Some(BranchMode::New));
    assert_eq!(remembered.base, None);
}

#[test]
fn choices_to_remember_drops_default_location() {
    let remembered = choices_to_remember(
        Some(PathBuf::from("/default")),
        Some(PathBuf::from("/default")),
        BranchMode::Existing,
        None,
    );
    assert_eq!(remembered.location, None);
    assert_eq!(remembered.mode, Some(BranchMode::Existing));
}

#[test]
fn choices_to_remember_keeps_location_when_no_default_is_known() {
    let remembered =
        choices_to_remember(Some(PathBuf::from("/custom")), None, BranchMode::New, None);
    assert_eq!(remembered.location.as_deref(), Some("/custom"));
}

#[test]
fn choices_to_remember_records_listed_base_only() {
    let base = local_entry("main");
    let remembered = choices_to_remember(None, None, BranchMode::New, Some(&base));
    assert_eq!(remembered.base.as_deref(), Some("main"));
    let other = BranchEntry {
        kind: RefKind::Other {
            git_ref: "refs/tags/v1".to_string(),
        },
        ..local_entry("v1")
    };
    let remembered = choices_to_remember(None, None, BranchMode::New, Some(&other));
    assert_eq!(remembered.base, None);
}

#[test]
fn remembered_choices_key_prefixes_anchor() {
    assert_eq!(
        remembered_choices_key(Path::new("/work/app")),
        "git_worktree_form:/work/app"
    );
}

#[test]
fn with_recent_repository_inserts_at_front() {
    let updated = with_recent_repository(
        vec![PathBuf::from("/a"), PathBuf::from("/b")],
        Path::new("/c"),
    );
    assert_eq!(
        updated,
        vec![
            PathBuf::from("/c"),
            PathBuf::from("/a"),
            PathBuf::from("/b")
        ]
    );
}

#[test]
fn with_recent_repository_moves_existing_to_front() {
    let updated = with_recent_repository(
        vec![
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/c"),
        ],
        Path::new("/c"),
    );
    assert_eq!(
        updated,
        vec![
            PathBuf::from("/c"),
            PathBuf::from("/a"),
            PathBuf::from("/b")
        ]
    );
}

#[test]
fn with_recent_repository_truncates_to_ten_entries() {
    let recent: Vec<PathBuf> = (0..12)
        .map(|index| PathBuf::from(format!("/r{index}")))
        .collect();
    let updated = with_recent_repository(recent, Path::new("/new"));
    assert_eq!(updated.len(), MAX_RECENT_REPOSITORIES);
    assert_eq!(updated[0], PathBuf::from("/new"));
    assert_eq!(updated[9], PathBuf::from("/r8"));
}

#[test]
fn with_recent_repository_on_empty_is_single() {
    assert_eq!(
        with_recent_repository(Vec::new(), Path::new("/a")),
        vec![PathBuf::from("/a")]
    );
}

#[test]
fn branch_entry_git_ref_formats_each_kind() {
    assert_eq!(local_entry("main").git_ref(), "refs/heads/main");
    assert_eq!(
        remote_entry("origin/main").git_ref(),
        "refs/remotes/origin/main"
    );
    let other = BranchEntry {
        kind: RefKind::Other {
            git_ref: "refs/tags/v1".to_string(),
        },
        ..local_entry("v1")
    };
    assert_eq!(other.git_ref(), "refs/tags/v1");
}

#[test]
fn branch_entry_local_branch_name_strips_remote_prefix() {
    assert_eq!(local_entry("main").local_branch_name(), "main");
    assert_eq!(
        remote_entry("origin/feature/x").local_branch_name(),
        "feature/x"
    );
    let other = BranchEntry {
        kind: RefKind::Other {
            git_ref: "refs/tags/v1".to_string(),
        },
        ..local_entry("v1")
    };
    assert_eq!(other.local_branch_name(), "v1");
}

#[test]
fn branch_entry_is_remote_only_for_remote_kind() {
    assert!(!local_entry("main").is_remote());
    assert!(remote_entry("origin/main").is_remote());
    let other = BranchEntry {
        kind: RefKind::Other {
            git_ref: "refs/tags/v1".to_string(),
        },
        ..local_entry("v1")
    };
    assert!(!other.is_remote());
}

#[test]
fn branch_entry_badge_prefers_checked_out_path() {
    let mut entry = local_entry("main");
    entry.is_head = true;
    entry.is_default = true;
    entry.checked_out_at = Some(PathBuf::from("/work/main-wt"));
    assert_eq!(entry.badge().as_deref(), Some("in main-wt"));
}

#[test]
fn branch_entry_badge_uses_path_display_when_no_file_name() {
    let mut entry = local_entry("main");
    entry.checked_out_at = Some(PathBuf::from("/"));
    assert_eq!(entry.badge().as_deref(), Some("in /"));
}

#[test]
fn branch_entry_badge_shows_current_then_default() {
    let mut entry = local_entry("main");
    assert_eq!(entry.badge(), None);
    entry.is_default = true;
    assert_eq!(entry.badge().as_deref(), Some("default"));
    entry.is_head = true;
    assert_eq!(entry.badge().as_deref(), Some("current"));
}

#[test]
fn branch_entry_badge_current_beats_default() {
    let mut entry = local_entry("main");
    entry.is_head = true;
    entry.is_default = true;
    assert_eq!(entry.badge().as_deref(), Some("current"));
}

#[test]
fn loaded_refs_orders_local_head_then_recent_then_name() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/alpha", false, 10),
            git_branch("refs/heads/beta", false, 30),
            git_branch("refs/heads/head", true, 1),
            git_branch("refs/heads/gamma", false, 20),
        ],
        Vec::new(),
        None,
    );
    let names: Vec<&str> = refs
        .entries(BranchMode::New)
        .iter()
        .map(|entry| entry.name.as_ref())
        .collect();
    assert_eq!(names, vec!["head", "beta", "gamma", "alpha"]);
}

#[test]
fn loaded_refs_orders_remote_default_then_recent_then_name() {
    let refs = loaded(
        vec![
            git_branch("refs/remotes/origin/alpha", false, 10),
            git_branch("refs/remotes/origin/beta", false, 30),
            git_branch("refs/remotes/upstream/main", false, 1),
        ],
        Vec::new(),
        Some("upstream/main"),
    );
    let names: Vec<&str> = refs
        .entries(BranchMode::New)
        .iter()
        .map(|entry| entry.name.as_ref())
        .collect();
    assert_eq!(names, vec!["upstream/main", "origin/beta", "origin/alpha"]);
}

#[test]
fn loaded_refs_skips_remote_head_and_unparsable_remote_names() {
    let refs = loaded(
        vec![
            git_branch("refs/remotes/origin/HEAD", false, 10),
            git_branch("refs/remotes/origin/main", false, 5),
            git_branch("refs/remotes/single", false, 3),
            git_branch_without_commit("refs/remotes/origin/feature"),
        ],
        Vec::new(),
        None,
    );
    let names: Vec<&str> = refs
        .entries(BranchMode::New)
        .iter()
        .map(|entry| entry.name.as_ref())
        .collect();
    assert_eq!(names, vec!["origin/main", "origin/feature"]);
}

#[test]
fn loaded_refs_marks_checkout_worktree_for_local_branch() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/heads/feature", false, 5),
        ],
        vec![
            worktree("/work/main", Some("main"), true),
            worktree("/work/feature", Some("feature"), false),
        ],
        None,
    );
    let main = refs
        .entries(BranchMode::New)
        .iter()
        .find(|entry| entry.name.as_ref() == "main")
        .unwrap();
    assert_eq!(
        main.checked_out_at.as_deref(),
        Some(Path::new("/work/main"))
    );
    let feature = refs
        .entries(BranchMode::New)
        .iter()
        .find(|entry| entry.name.as_ref() == "feature")
        .unwrap();
    assert_eq!(
        feature.checked_out_at.as_deref(),
        Some(Path::new("/work/feature"))
    );
}

#[test]
fn loaded_refs_ignores_bare_worktrees_for_checked_out() {
    let refs = loaded(
        vec![git_branch("refs/heads/main", true, 10)],
        vec![bare_worktree("/work/bare", Some("main"))],
        None,
    );
    let main = refs
        .entries(BranchMode::New)
        .iter()
        .find(|entry| entry.name.as_ref() == "main")
        .unwrap();
    assert_eq!(main.checked_out_at, None);
}

#[test]
fn loaded_refs_checkouts_exclude_remote_with_local_twin() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/remotes/origin/main", false, 5),
            git_branch("refs/remotes/origin/only-remote", false, 4),
        ],
        Vec::new(),
        None,
    );
    let names: Vec<&str> = refs
        .entries(BranchMode::Existing)
        .iter()
        .map(|entry| entry.name.as_ref())
        .collect();
    assert_eq!(names, vec!["main", "origin/only-remote"]);
}

#[test]
fn loaded_refs_bases_include_local_and_remote_branches() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/remotes/origin/main", false, 5),
        ],
        Vec::new(),
        Some("origin/main"),
    );
    let names: Vec<&str> = refs
        .entries(BranchMode::New)
        .iter()
        .map(|entry| entry.name.as_ref())
        .collect();
    assert_eq!(names, vec!["main", "origin/main"]);
    assert_eq!(refs.entries(BranchMode::New).len(), 2);
    assert_eq!(refs.entries(BranchMode::Existing).len(), 1);
}

#[test]
fn loaded_refs_default_base_prefers_default_remote() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/remotes/origin/main", false, 5),
        ],
        Vec::new(),
        Some("origin/main"),
    );
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("origin/main")
    );
    let entry = refs.default_base().unwrap();
    assert!(entry.is_default);
    assert!(entry.is_remote());
}

#[test]
fn loaded_refs_default_base_falls_back_to_head_then_first() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/alpha", false, 20),
            git_branch("refs/heads/main", true, 10),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("main")
    );
    let refs = loaded(
        vec![
            git_branch("refs/heads/beta", false, 10),
            git_branch("refs/heads/alpha", false, 20),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("alpha")
    );
    let empty = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(empty.default_base(), None);
}

#[test]
fn loaded_refs_default_checkout_prefers_unchecked_out_branch() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 20),
            git_branch("refs/heads/feature", false, 10),
        ],
        vec![worktree("/work/main", Some("main"), true)],
        None,
    );
    assert_eq!(
        refs.default_checkout().map(|entry| entry.name.as_ref()),
        Some("feature")
    );
}

#[test]
fn loaded_refs_default_checkout_falls_back_to_first_when_all_checked_out() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 20),
            git_branch("refs/heads/feature", false, 10),
        ],
        vec![
            worktree("/work/main", Some("main"), true),
            worktree("/work/feature", Some("feature"), false),
        ],
        None,
    );
    assert_eq!(
        refs.default_checkout().map(|entry| entry.name.as_ref()),
        Some("main")
    );
    let empty = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(empty.default_checkout(), None);
}

#[test]
fn loaded_refs_find_and_find_checkout_resolve_remote_local_twin() {
    let refs = loaded(
        vec![
            git_branch("refs/heads/main", true, 10),
            git_branch("refs/remotes/origin/main", false, 5),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        refs.find(BranchMode::New, "origin/main")
            .map(|entry| entry.name.as_ref()),
        Some("origin/main")
    );
    assert_eq!(refs.find(BranchMode::Existing, "origin/main"), None);
    assert_eq!(
        refs.find_checkout("origin/main")
            .map(|entry| entry.name.as_ref()),
        Some("main")
    );
    assert_eq!(refs.find_checkout("missing"), None);
}

#[test]
fn new_worktree_request_branch_name_for_each_variant() {
    let repository = PathBuf::from("/repo");
    let path = PathBuf::from("/tree/work");
    let new = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::New {
            name: "feature".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        },
    };
    assert_eq!(new.branch_name(), "feature");
    let existing = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(existing.branch_name(), "main");
    let tracking = NewWorktreeRequest {
        repository,
        path,
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/feature").unwrap(),
        },
    };
    assert_eq!(tracking.branch_name(), "feature");
}

#[test]
fn new_worktree_request_target_for_each_variant() {
    let repository = PathBuf::from("/repo");
    let path = PathBuf::from("/tree/work");
    let new = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::New {
            name: "feature".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        },
    };
    assert_eq!(
        new.target(),
        CreateWorktreeTarget::NewBranch {
            branch_name: "feature".to_string(),
            base_sha: Some("refs/heads/main".to_string()),
        }
    );
    let existing = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(
        existing.target(),
        CreateWorktreeTarget::ExistingBranch {
            branch_name: "main".to_string(),
        }
    );
    let tracking = NewWorktreeRequest {
        repository,
        path,
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/feature").unwrap(),
        },
    };
    assert_eq!(
        tracking.target(),
        CreateWorktreeTarget::NewBranch {
            branch_name: "feature".to_string(),
            base_sha: Some("refs/remotes/origin/feature".to_string()),
        }
    );
}

#[test]
fn new_worktree_request_upstream_only_for_tracking() {
    let repository = PathBuf::from("/repo");
    let path = PathBuf::from("/tree/work");
    let tracking = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/feature").unwrap(),
        },
    };
    assert_eq!(
        tracking.upstream(),
        Some(("feature".to_string(), "origin/feature".to_string()))
    );
    for branch in [
        WorktreeBranch::New {
            name: "x".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        },
        WorktreeBranch::Existing {
            name: "x".to_string(),
        },
    ] {
        let request = NewWorktreeRequest {
            repository: repository.clone(),
            path: path.clone(),
            branch,
        };
        assert_eq!(request.upstream(), None);
    }
}

#[test]
fn new_worktree_request_remote_to_fetch() {
    let repository = PathBuf::from("/repo");
    let path = PathBuf::from("/tree/work");
    let remote = RemoteBranchName::parse("origin/main").unwrap();
    let new = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::New {
            name: "x".to_string(),
            base_ref: "refs/remotes/origin/main".to_string(),
            base_remote: Some(remote.clone()),
        },
    };
    assert_eq!(new.remote_to_fetch(), Some(&remote));
    let existing = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(existing.remote_to_fetch(), None);
    let tracking = NewWorktreeRequest {
        repository,
        path,
        branch: WorktreeBranch::Tracking {
            remote: remote.clone(),
        },
    };
    assert_eq!(tracking.remote_to_fetch(), Some(&remote));
}

#[test]
fn new_worktree_request_branch_target_uses_remote_when_fetching() {
    let repository = PathBuf::from("/repo");
    let path = PathBuf::from("/tree/work");
    let tracking = NewWorktreeRequest {
        repository: repository.clone(),
        path: path.clone(),
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/feature").unwrap(),
        },
    };
    assert_eq!(
        tracking.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "feature".to_string(),
        }
    );
    let existing = NewWorktreeRequest {
        repository,
        path,
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(
        existing.branch_target(),
        NewWorktreeBranchTarget::ExistingBranch {
            name: "main".to_string()
        }
    );
}

#[test]
fn new_worktree_request_folder_name_uses_path_last_component() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/repo"),
        path: PathBuf::from("/tree/feature-login"),
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(request.folder_name(), "feature-login");
}

#[test]
fn new_worktree_request_folder_name_falls_back_to_branch_for_root_path() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/repo"),
        path: PathBuf::from("/"),
        branch: WorktreeBranch::Existing {
            name: "main".to_string(),
        },
    };
    assert_eq!(request.folder_name(), "main");
}

#[test]
fn new_worktree_prefill_default_has_every_field_empty() {
    let prefill = NewWorktreePrefill::default();
    assert_eq!(prefill.repository, None);
    assert_eq!(prefill.mode, None);
    assert_eq!(prefill.branch_name, None);
    assert_eq!(prefill.git_ref, None);
}

#[test]
fn worktree_form_repository_name_uses_last_component_or_full_path() {
    let repository = WorktreeFormRepository::new(PathBuf::from("/work/app"));
    assert_eq!(repository.name.as_ref(), "app");
    assert_eq!(repository.work_directory, PathBuf::from("/work/app"));
    let root = WorktreeFormRepository::new(PathBuf::from("/"));
    assert_eq!(root.name.as_ref(), "/");
}

#[test]
fn remote_branch_name_parse_extra_cases() {
    assert_eq!(
        RemoteBranchName::parse("origin/feature/x/y"),
        Some(RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: "feature/x/y".to_string(),
        })
    );
    assert_eq!(RemoteBranchName::parse("origin/"), None);
    assert_eq!(RemoteBranchName::parse("/main"), None);
    assert_eq!(RemoteBranchName::parse("origin"), None);
    assert_eq!(RemoteBranchName::parse(""), None);
    assert_eq!(
        RemoteBranchName::parse("refs/remotes/origin/HEAD"),
        Some(RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: "HEAD".to_string(),
        })
    );
}

#[test]
fn resolve_worktree_branch_target_maps_each_action() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::CurrentBranch),
        None
    );
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::ExistingBranch {
            name: "feature".to_string()
        }),
        Some("feature".to_string())
    );
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "feature".to_string()
        }),
        Some("refs/remotes/origin/feature".to_string())
    );
}

#[test]
fn worktree_create_target_branch_label() {
    let remote = WorktreeCreateTarget::DefaultBranch(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    });
    assert_eq!(remote.branch_label(false, Some("feature")), "origin/main");
    let current = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(current.branch_label(false, Some("feature")), "feature");
    assert_eq!(current.branch_label(false, None), "HEAD");
    assert_eq!(
        current.branch_label(true, Some("feature")),
        "current branches"
    );
}

#[test]
fn worktree_create_target_branch_target() {
    let remote = WorktreeCreateTarget::DefaultBranch(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    });
    assert_eq!(
        remote.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string(),
        }
    );
    assert_eq!(
        WorktreeCreateTarget::CurrentBranch.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_variants() {
    let remote = || RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    };
    assert_eq!(
        crate::worktree_service::worktree_create_targets(false, Some(remote()), Some("main")),
        vec![WorktreeCreateTarget::DefaultBranch(remote())]
    );
    assert_eq!(
        crate::worktree_service::worktree_create_targets(false, Some(remote()), Some("dev")),
        vec![
            WorktreeCreateTarget::DefaultBranch(remote()),
            WorktreeCreateTarget::CurrentBranch
        ]
    );
    assert_eq!(
        crate::worktree_service::worktree_create_targets(true, Some(remote()), Some("dev")),
        vec![WorktreeCreateTarget::CurrentBranch]
    );
    assert_eq!(
        crate::worktree_service::worktree_create_targets(false, None, Some("dev")),
        vec![WorktreeCreateTarget::CurrentBranch]
    );
}
