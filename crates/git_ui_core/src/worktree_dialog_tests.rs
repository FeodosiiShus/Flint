#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2383 lines")
)]
use super::*;
use futures::channel::oneshot;
use git::repository::{Branch as GitBranch, CommitSummary};
use gpui::{TestAppContext, VisualTestContext};
use language::language_settings::AllLanguageSettings;
use project::{FakeFs, WorktreeSettings};
use serde_json::json;
use settings::SettingsStore;
use std::cell::RefCell;
use std::rc::Rc;
use theme::LoadThemes;
use workspace::WorkspaceSettings;

fn branch(ref_name: &str, is_head: bool, commit_timestamp: i64) -> GitBranch {
    GitBranch {
        slashed_remote: None,
        is_head,
        ref_name: ref_name.to_string().into(),
        upstream: None,
        most_recent_commit: Some(CommitSummary {
            sha: "deadbeef".into(),
            subject: "commit".into(),
            commit_timestamp,
            author_name: "author".into(),
            has_parent: true,
        }),
    }
}

fn worktree(path: &str, branch: Option<&str>, is_main: bool) -> GitWorktree {
    GitWorktree {
        path: PathBuf::from(path),
        ref_name: branch.map(|branch| format!("refs/heads/{branch}").into()),
        sha: "deadbeef".into(),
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
    branches: Vec<GitBranch>,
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
        upstream: None,
    }
}

fn remote_entry(name: &str) -> BranchEntry {
    BranchEntry {
        kind: RefKind::Remote(RemoteBranchName::parse(name).expect("a remote branch name")),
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

fn names(entries: &[BranchEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_ref()).collect()
}

#[test]
fn is_valid_branch_name_accepts_simple_main() {
    assert!(is_valid_branch_name("main"));
}

#[test]
fn is_valid_branch_name_accepts_nested_branch() {
    assert!(is_valid_branch_name("feature/login"));
}

#[test]
fn is_valid_branch_name_accepts_version_and_dash() {
    assert!(is_valid_branch_name("fix-1.2"));
}

#[test]
fn is_valid_branch_name_accepts_deep_path() {
    assert!(is_valid_branch_name("a/b/c/d/e"));
}

#[test]
fn is_valid_branch_name_accepts_at_sign_component() {
    assert!(is_valid_branch_name("user@host"));
}

#[test]
fn is_valid_branch_name_accepts_unicode_letters() {
    assert!(is_valid_branch_name("ünïcode"));
}

#[test]
fn is_valid_branch_name_accepts_cyrillic_nested() {
    assert!(is_valid_branch_name("ветка/фикс"));
}

#[test]
fn is_valid_branch_name_accepts_emoji() {
    assert!(is_valid_branch_name("🚀-launch"));
}

#[test]
fn is_valid_branch_name_accepts_single_character() {
    assert!(is_valid_branch_name("a"));
}

#[test]
fn is_valid_branch_name_accepts_leading_digit() {
    assert!(is_valid_branch_name("1"));
}

#[test]
fn is_valid_branch_name_accepts_lock_word() {
    assert!(is_valid_branch_name("a.lock.b"));
}

#[test]
fn is_valid_branch_name_accepts_non_ascii_space() {
    assert!(is_valid_branch_name("a\u{a0}b"));
}

#[test]
fn is_valid_branch_name_accepts_c1_control() {
    assert!(is_valid_branch_name("a\u{85}b"));
}

#[test]
fn is_valid_branch_name_rejects_empty() {
    assert!(!is_valid_branch_name(""));
}

#[test]
fn is_valid_branch_name_rejects_single_at() {
    assert!(!is_valid_branch_name("@"));
}

#[test]
fn is_valid_branch_name_rejects_head() {
    assert!(!is_valid_branch_name("HEAD"));
}

#[test]
fn is_valid_branch_name_rejects_leading_dash() {
    assert!(!is_valid_branch_name("-branch"));
}

#[test]
fn is_valid_branch_name_rejects_leading_slash() {
    assert!(!is_valid_branch_name("/branch"));
}

#[test]
fn is_valid_branch_name_rejects_trailing_slash() {
    assert!(!is_valid_branch_name("branch/"));
}

#[test]
fn is_valid_branch_name_rejects_trailing_dot() {
    assert!(!is_valid_branch_name("branch."));
}

#[test]
fn is_valid_branch_name_rejects_double_dot() {
    assert!(!is_valid_branch_name("a..b"));
}

#[test]
fn is_valid_branch_name_rejects_double_slash() {
    assert!(!is_valid_branch_name("a//b"));
}

#[test]
fn is_valid_branch_name_rejects_at_brace() {
    assert!(!is_valid_branch_name("a@{1}"));
}

#[test]
fn is_valid_branch_name_rejects_space() {
    assert!(!is_valid_branch_name("a b"));
}

#[test]
fn is_valid_branch_name_rejects_tilde() {
    assert!(!is_valid_branch_name("a~b"));
}

#[test]
fn is_valid_branch_name_rejects_caret() {
    assert!(!is_valid_branch_name("a^b"));
}

#[test]
fn is_valid_branch_name_rejects_colon() {
    assert!(!is_valid_branch_name("a:b"));
}

#[test]
fn is_valid_branch_name_rejects_question_mark() {
    assert!(!is_valid_branch_name("a?b"));
}

#[test]
fn is_valid_branch_name_rejects_star() {
    assert!(!is_valid_branch_name("a*b"));
}

#[test]
fn is_valid_branch_name_rejects_open_bracket() {
    assert!(!is_valid_branch_name("a[b"));
}

#[test]
fn is_valid_branch_name_rejects_backslash() {
    assert!(!is_valid_branch_name("a\\b"));
}

#[test]
fn is_valid_branch_name_rejects_ascii_control() {
    assert!(!is_valid_branch_name("a\u{1b}b"));
}

#[test]
fn is_valid_branch_name_rejects_del_character() {
    assert!(!is_valid_branch_name("a\u{7f}b"));
}

#[test]
fn is_valid_branch_name_rejects_hidden_component() {
    assert!(!is_valid_branch_name(".hidden"));
}

#[test]
fn is_valid_branch_name_rejects_nested_hidden_component() {
    assert!(!is_valid_branch_name("feature/.hidden"));
}

#[test]
fn is_valid_branch_name_rejects_lock_component() {
    assert!(!is_valid_branch_name("topic.lock"));
}

#[test]
fn is_valid_branch_name_rejects_nested_lock_component() {
    assert!(!is_valid_branch_name("feature/x.lock/y"));
}

fn refs_for_conflicts() -> LoadedRefs {
    loaded(
        vec![
            branch("refs/heads/main", true, 10),
            branch("refs/heads/feature/x", false, 9),
            branch("refs/remotes/origin/main", false, 5),
            branch("refs/remotes/origin/review", false, 4),
            branch("refs/heads/ветка", false, 3),
        ],
        Vec::new(),
        Some("origin/main"),
    )
}

#[test]
fn new_branch_problem_empty_name_message() {
    assert_eq!(
        new_branch_problem("", &refs_for_conflicts()).as_deref(),
        Some("Specify name for the new branch")
    );
}

#[test]
fn new_branch_problem_head_uppercase_reserved() {
    assert_eq!(
        new_branch_problem("HEAD", &refs_for_conflicts()).as_deref(),
        Some("HEAD is a reserved keyword")
    );
}

#[test]
fn new_branch_problem_head_mixed_case_reserved() {
    assert_eq!(
        new_branch_problem("hEaD", &refs_for_conflicts()).as_deref(),
        Some("HEAD is a reserved keyword")
    );
}

#[test]
fn new_branch_problem_invalid_name_message() {
    assert_eq!(
        new_branch_problem("bad name", &refs_for_conflicts()).as_deref(),
        Some("bad name is not a valid branch name")
    );
}

#[test]
fn new_branch_problem_existing_local_message() {
    assert_eq!(
        new_branch_problem("main", &refs_for_conflicts()).as_deref(),
        Some("Branch main already exists; choose Existing Branch to check it out")
    );
}

#[test]
fn new_branch_problem_existing_remote_message() {
    assert_eq!(
        new_branch_problem("origin/review", &refs_for_conflicts()).as_deref(),
        Some("Branch name origin/review conflicts with remote branch with the same name")
    );
}

#[test]
fn new_branch_problem_ancestor_directory_message() {
    assert_eq!(
        new_branch_problem("feature", &refs_for_conflicts()).as_deref(),
        Some("Branch name feature conflicts with local branch directory with the same name")
    );
}

#[test]
fn new_branch_problem_descendant_message() {
    assert_eq!(
        new_branch_problem("main/child", &refs_for_conflicts()).as_deref(),
        Some("Branch name main/child conflicts with local branch main")
    );
}

#[test]
fn new_branch_problem_free_nested_name() {
    assert_eq!(new_branch_problem("feature/y", &refs_for_conflicts()), None);
}

#[test]
fn new_branch_problem_local_conflict_beats_remote() {
    let refs = loaded(
        vec![
            branch("refs/heads/same", true, 2),
            branch("refs/remotes/origin/same", false, 1),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        new_branch_problem("same", &refs).as_deref(),
        Some("Branch same already exists; choose Existing Branch to check it out")
    );
}

#[test]
fn new_branch_problem_remote_must_match_whole_name() {
    let refs = refs_for_conflicts();
    assert_eq!(new_branch_problem("origin/review/x", &refs), None);
    assert_eq!(new_branch_problem("origin", &refs), None);
}

#[test]
fn new_branch_problem_unicode_local_conflict() {
    assert_eq!(
        new_branch_problem("ветка", &refs_for_conflicts()).as_deref(),
        Some("Branch ветка already exists; choose Existing Branch to check it out")
    );
}

#[test]
fn new_branch_problem_empty_repository_accepts_valid_name() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(new_branch_problem("anything", &refs), None);
}

#[test]
fn folder_name_problem_empty() {
    assert_eq!(
        folder_name_problem("").as_deref(),
        Some("Specify the name of the worktree folder")
    );
}

#[test]
fn folder_name_problem_dot() {
    assert_eq!(
        folder_name_problem(".").as_deref(),
        Some(". cannot be a folder name")
    );
}

#[test]
fn folder_name_problem_dotdot() {
    assert_eq!(
        folder_name_problem("..").as_deref(),
        Some(".. cannot be a folder name")
    );
}

#[test]
fn folder_name_problem_slash() {
    assert_eq!(
        folder_name_problem("a/b").as_deref(),
        Some("The folder name cannot contain /, \\ or :")
    );
}

#[test]
fn folder_name_problem_backslash() {
    assert_eq!(
        folder_name_problem("a\\b").as_deref(),
        Some("The folder name cannot contain /, \\ or :")
    );
}

#[test]
fn folder_name_problem_colon() {
    assert_eq!(
        folder_name_problem("a:b").as_deref(),
        Some("The folder name cannot contain /, \\ or :")
    );
}

#[test]
fn folder_name_problem_hidden_name_allowed() {
    assert_eq!(folder_name_problem(".hidden"), None);
}

#[test]
fn folder_name_problem_triple_dot_allowed() {
    assert_eq!(folder_name_problem("..."), None);
}

#[test]
fn folder_name_problem_unicode_allowed() {
    assert_eq!(folder_name_problem("мой проект"), None);
}

#[test]
fn folder_name_problem_emoji_allowed() {
    assert_eq!(folder_name_problem("🚀"), None);
}

#[test]
fn folder_name_problem_long_name_allowed() {
    assert_eq!(folder_name_problem(&"x".repeat(512)), None);
}

#[test]
fn worktree_folder_name_replaces_slash() {
    assert_eq!(worktree_folder_name("feature/login"), "feature_login");
}

#[test]
fn worktree_folder_name_replaces_space() {
    assert_eq!(worktree_folder_name("fix it"), "fix_it");
}

#[test]
fn worktree_folder_name_replaces_backslash_and_colon() {
    assert_eq!(worktree_folder_name("a\\b:c"), "a_b_c");
}

#[test]
fn worktree_folder_name_trims_trailing_dots() {
    assert_eq!(worktree_folder_name("v1.0."), "v1.0");
}

#[test]
fn worktree_folder_name_trims_trailing_underscores() {
    assert_eq!(worktree_folder_name("feature_"), "feature");
}

#[test]
fn worktree_folder_name_falls_back_for_empty() {
    assert_eq!(worktree_folder_name(""), "worktree");
}

#[test]
fn worktree_folder_name_falls_back_for_slashes() {
    assert_eq!(worktree_folder_name("///"), "worktree");
}

#[test]
fn worktree_folder_name_falls_back_for_dashes() {
    assert_eq!(worktree_folder_name("---"), "worktree");
}

#[test]
fn worktree_folder_name_keeps_leading_dash() {
    assert_eq!(worktree_folder_name("-x"), "-x");
}

#[test]
fn worktree_folder_name_keeps_leading_dot() {
    assert_eq!(worktree_folder_name(".x"), ".x");
}

#[test]
fn worktree_folder_name_handles_tabs() {
    assert_eq!(worktree_folder_name("a\tb"), "a_b");
}

#[test]
fn worktree_folder_name_handles_newlines() {
    assert_eq!(worktree_folder_name("a\nb"), "a_b");
}

#[test]
fn worktree_folder_name_handles_unicode_space() {
    assert_eq!(worktree_folder_name("a\u{3000}b"), "a_b");
}

#[test]
fn worktree_folder_name_preserves_cyrillic() {
    assert_eq!(worktree_folder_name("ветка/фикс"), "ветка_фикс");
}

#[test]
fn worktree_folder_name_preserves_emoji() {
    assert_eq!(worktree_folder_name("🚀/launch"), "🚀_launch");
}

#[test]
fn worktree_folder_name_multiple_spaces() {
    assert_eq!(worktree_folder_name("a  b"), "a__b");
}

#[test]
fn resolve_location_tilde_home() {
    assert_eq!(resolve_location("~"), Ok(util::paths::home_dir().clone()));
}

#[test]
fn resolve_location_tilde_child() {
    assert_eq!(
        resolve_location("~/trees"),
        Ok(util::paths::home_dir().join("trees"))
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
fn resolve_location_resolves_parent() {
    assert_eq!(
        resolve_location("/work/app/../trees"),
        Ok(PathBuf::from("/work/trees"))
    );
}

#[test]
fn resolve_location_resolves_dot() {
    assert_eq!(
        resolve_location("/work/./trees"),
        Ok(PathBuf::from("/work/trees"))
    );
}

#[test]
fn resolve_location_root_stays_root() {
    assert_eq!(resolve_location("/.."), Ok(PathBuf::from("/")));
}

#[test]
fn resolve_location_parent_past_root() {
    assert_eq!(resolve_location("/a/b/../../.."), Ok(PathBuf::from("/")));
}

#[test]
fn resolve_location_unicode_path() {
    assert_eq!(
        resolve_location("/work/мой/🚀"),
        Ok(PathBuf::from("/work/мой/🚀"))
    );
}

#[test]
fn resolve_location_rejects_relative_path() {
    assert_eq!(
        resolve_location("trees/x"),
        Err("The location must be an absolute path".to_string())
    );
}

#[test]
fn resolve_location_rejects_tilde_user() {
    assert_eq!(
        resolve_location("~user/trees"),
        Err("The location must be an absolute path".to_string())
    );
}

#[test]
fn resolve_location_rejects_empty() {
    assert_eq!(
        resolve_location("   "),
        Err("Specify where to put the worktree".to_string())
    );
}

#[test]
fn repository_name_from_work_directory() {
    let repository = WorktreeFormRepository::new(PathBuf::from("/work/app"));
    assert_eq!(repository.name.as_ref(), "app");
}

#[test]
fn repository_name_from_trailing_slash() {
    let repository = WorktreeFormRepository::new(PathBuf::from("/work/app/"));
    assert_eq!(repository.name.as_ref(), "app");
}

#[test]
fn repository_name_from_root() {
    let repository = WorktreeFormRepository::new(PathBuf::from("/"));
    assert_eq!(repository.name.as_ref(), "/");
}

#[test]
fn repository_name_from_unicode() {
    let repository = WorktreeFormRepository::new(PathBuf::from("/work/мой репо"));
    assert_eq!(repository.name.as_ref(), "мой репо");
}

#[test]
fn branch_entry_local_git_ref() {
    assert_eq!(local_entry("feature/x").git_ref(), "refs/heads/feature/x");
}

#[test]
fn branch_entry_remote_git_ref() {
    assert_eq!(
        remote_entry("origin/feature/x").git_ref(),
        "refs/remotes/origin/feature/x"
    );
}

#[test]
fn branch_entry_other_git_ref() {
    assert_eq!(other_ref("refs/tags/v1.0").git_ref(), "refs/tags/v1.0");
}

#[test]
fn branch_entry_remote_local_branch_name() {
    assert_eq!(
        remote_entry("upstream/feature/x").local_branch_name(),
        "feature/x"
    );
}

#[test]
fn branch_entry_is_remote_flags() {
    assert!(!local_entry("main").is_remote());
    assert!(remote_entry("origin/main").is_remote());
    assert!(!other_ref("refs/tags/v1.0").is_remote());
}

#[test]
fn branch_entry_badge_checked_out_path() {
    let entry = BranchEntry {
        checked_out_at: Some(PathBuf::from("/work/trees/topic")),
        ..local_entry("topic")
    };
    assert_eq!(entry.badge().as_deref(), Some("in topic"));
}

#[test]
fn branch_entry_badge_current() {
    let entry = BranchEntry {
        is_head: true,
        ..local_entry("main")
    };
    assert_eq!(entry.badge().as_deref(), Some("current"));
}

#[test]
fn branch_entry_badge_default() {
    let entry = BranchEntry {
        is_default: true,
        ..remote_entry("origin/main")
    };
    assert_eq!(entry.badge().as_deref(), Some("default"));
}

#[test]
fn branch_entry_badge_checked_out_beats_current() {
    let entry = BranchEntry {
        is_head: true,
        is_default: true,
        checked_out_at: Some(PathBuf::from("/work/app")),
        ..local_entry("main")
    };
    assert_eq!(entry.badge().as_deref(), Some("in app"));
}

#[test]
fn branch_entry_badge_absent() {
    assert_eq!(local_entry("feature/x").badge(), None);
}

#[test]
fn other_ref_strips_tags_prefix() {
    let entry = other_ref("refs/tags/release/2024");
    assert_eq!(entry.name.as_ref(), "release/2024");
    assert_eq!(entry.git_ref(), "refs/tags/release/2024");
}

#[test]
fn other_ref_strips_heads_prefix() {
    let entry = other_ref("refs/heads/main");
    assert_eq!(entry.name.as_ref(), "main");
    assert_eq!(entry.git_ref(), "refs/heads/main");
}

#[test]
fn other_ref_keeps_raw_ref() {
    let entry = other_ref("deadbeef");
    assert_eq!(entry.name.as_ref(), "deadbeef");
    assert_eq!(entry.git_ref(), "deadbeef");
}

#[test]
fn other_ref_empty_ref() {
    let entry = other_ref("");
    assert_eq!(entry.name.as_ref(), "");
    assert_eq!(entry.git_ref(), "");
}

#[test]
fn request_branch_name_variants() {
    let remote = RemoteBranchName::parse("origin/review").expect("remote");
    let new_request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/a"),
        branch: WorktreeBranch::New {
            name: "feature/x".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        },
    };
    assert_eq!(new_request.branch_name(), "feature/x");
    let existing = NewWorktreeRequest {
        branch: WorktreeBranch::Existing {
            name: "topic".to_string(),
        },
        ..new_request.clone()
    };
    assert_eq!(existing.branch_name(), "topic");
    let tracking = NewWorktreeRequest {
        branch: WorktreeBranch::Tracking { remote },
        ..new_request
    };
    assert_eq!(tracking.branch_name(), "review");
}

#[test]
fn request_target_new_branch() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/x"),
        branch: WorktreeBranch::New {
            name: "feature/x".to_string(),
            base_ref: "refs/remotes/origin/main".to_string(),
            base_remote: RemoteBranchName::parse("origin/main"),
        },
    };
    assert_eq!(
        request.target(),
        CreateWorktreeTarget::NewBranch {
            branch_name: "feature/x".to_string(),
            base_sha: Some("refs/remotes/origin/main".to_string()),
        }
    );
}

#[test]
fn request_target_existing_branch() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/topic"),
        branch: WorktreeBranch::Existing {
            name: "topic".to_string(),
        },
    };
    assert_eq!(
        request.target(),
        CreateWorktreeTarget::ExistingBranch {
            branch_name: "topic".to_string(),
        }
    );
}

#[test]
fn request_target_tracking_branch() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/review"),
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/review").expect("remote"),
        },
    };
    assert_eq!(
        request.target(),
        CreateWorktreeTarget::NewBranch {
            branch_name: "review".to_string(),
            base_sha: Some("refs/remotes/origin/review".to_string()),
        }
    );
}

#[test]
fn request_upstream_only_for_tracking() {
    let tracking = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/review"),
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/review").expect("remote"),
        },
    };
    assert_eq!(
        tracking.upstream(),
        Some(("review".to_string(), "origin/review".to_string()))
    );
    let existing = NewWorktreeRequest {
        branch: WorktreeBranch::Existing {
            name: "review".to_string(),
        },
        ..tracking
    };
    assert_eq!(existing.upstream(), None);
}

#[test]
fn request_remote_to_fetch_new_remote() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/x"),
        branch: WorktreeBranch::New {
            name: "x".to_string(),
            base_ref: "refs/remotes/upstream/main".to_string(),
            base_remote: RemoteBranchName::parse("upstream/main"),
        },
    };
    assert_eq!(
        request
            .remote_to_fetch()
            .map(RemoteBranchName::display_name),
        Some("upstream/main".to_string())
    );
}

#[test]
fn request_remote_to_fetch_new_local() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/x"),
        branch: WorktreeBranch::New {
            name: "x".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        },
    };
    assert_eq!(request.remote_to_fetch(), None);
}

#[test]
fn request_remote_to_fetch_existing() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/x"),
        branch: WorktreeBranch::Existing {
            name: "origin/main".to_string(),
        },
    };
    assert_eq!(request.remote_to_fetch(), None);
}

#[test]
fn request_branch_target_remote() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/review"),
        branch: WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/review").expect("remote"),
        },
    };
    assert_eq!(
        request.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "review".to_string(),
        }
    );
}

#[test]
fn request_branch_target_local() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/topic"),
        branch: WorktreeBranch::Existing {
            name: "topic".to_string(),
        },
    };
    assert_eq!(
        request.branch_target(),
        NewWorktreeBranchTarget::ExistingBranch {
            name: "topic".to_string()
        }
    );
}

#[test]
fn request_folder_name_last_segment() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/work/trees/мой проект"),
        branch: WorktreeBranch::Existing {
            name: "topic".to_string(),
        },
    };
    assert_eq!(request.folder_name(), "мой проект");
}

#[test]
fn request_folder_name_root_fallback() {
    let request = NewWorktreeRequest {
        repository: PathBuf::from("/work/app"),
        path: PathBuf::from("/"),
        branch: WorktreeBranch::Existing {
            name: "topic".to_string(),
        },
    };
    assert_eq!(request.folder_name(), "topic");
}

#[test]
fn refs_sort_head_first() {
    let refs = loaded(
        vec![
            branch("refs/heads/fresh", false, 100),
            branch("refs/heads/current", true, 1),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["current", "fresh"]);
}

#[test]
fn refs_sort_newest_local_after_head() {
    let refs = loaded(
        vec![
            branch("refs/heads/old", false, 1),
            branch("refs/heads/new", false, 9),
            branch("refs/heads/mid", false, 5),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["new", "mid", "old"]);
}

#[test]
fn refs_sort_ties_by_name() {
    let refs = loaded(
        vec![
            branch("refs/heads/zeta", false, 5),
            branch("refs/heads/alpha", false, 5),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["alpha", "zeta"]);
}

#[test]
fn refs_sort_remotes_default_first() {
    let refs = loaded(
        vec![
            branch("refs/remotes/upstream/main", false, 9),
            branch("refs/remotes/origin/main", false, 1),
        ],
        Vec::new(),
        Some("origin/main"),
    );
    assert_eq!(names(&refs.bases), ["origin/main", "upstream/main"]);
}

#[test]
fn refs_sort_remotes_newest() {
    let refs = loaded(
        vec![
            branch("refs/remotes/origin/old", false, 1),
            branch("refs/remotes/origin/new", false, 8),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["origin/new", "origin/old"]);
}

#[test]
fn refs_filter_remote_head() {
    let refs = loaded(
        vec![
            branch("refs/heads/main", true, 1),
            branch("refs/remotes/origin/HEAD", false, 5),
            branch("refs/remotes/upstream/HEAD", false, 4),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["main"]);
}

#[test]
fn refs_filter_malformed_remote_refs() {
    let refs = loaded(
        vec![
            branch("refs/remotes/origin", false, 1),
            branch("refs/remotes/origin/", false, 2),
            branch("refs/remotes//branch", false, 3),
            branch("refs/heads/main", true, 4),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(names(&refs.bases), ["main"]);
}

#[test]
fn refs_hide_remote_twins_in_checkouts() {
    let refs = loaded(
        vec![
            branch("refs/heads/topic", true, 2),
            branch("refs/remotes/origin/topic", false, 1),
            branch("refs/remotes/origin/review", false, 1),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        names(&refs.bases),
        ["topic", "origin/review", "origin/topic"]
    );
    assert_eq!(names(&refs.checkouts), ["topic", "origin/review"]);
}

#[test]
fn refs_find_checkout_remote_twin() {
    let refs = loaded(
        vec![
            branch("refs/heads/topic", true, 2),
            branch("refs/remotes/origin/topic", false, 1),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        refs.find_checkout("origin/topic")
            .map(|entry| entry.name.as_ref()),
        Some("topic")
    );
}

#[test]
fn refs_find_checkout_unknown() {
    let refs = refs_for_conflicts();
    assert_eq!(refs.find_checkout("origin/missing"), None);
    assert_eq!(refs.find_checkout(""), None);
}

#[test]
fn refs_default_base_prefers_remote_default() {
    let refs = refs_for_conflicts();
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("origin/main")
    );
    assert!(refs.default_base().is_some_and(|entry| entry.is_default));
}

#[test]
fn refs_default_base_falls_back_to_head() {
    let refs = loaded(
        vec![
            branch("refs/heads/develop", false, 9),
            branch("refs/heads/main", true, 1),
        ],
        Vec::new(),
        Some("origin/main"),
    );
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("main")
    );
}

#[test]
fn refs_default_base_falls_back_to_first() {
    let refs = loaded(
        vec![
            branch("refs/heads/old", false, 1),
            branch("refs/heads/new", false, 9),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(
        refs.default_base().map(|entry| entry.name.as_ref()),
        Some("new")
    );
}

#[test]
fn refs_default_base_empty() {
    let refs = LoadedRefs::new(RepositoryRefs::default());
    assert_eq!(refs.default_base(), None);
}

#[test]
fn refs_default_checkout_skips_checked_out() {
    let refs = loaded(
        vec![
            branch("refs/heads/main", true, 3),
            branch("refs/heads/topic", false, 2),
            branch("refs/heads/release", false, 1),
        ],
        vec![
            worktree("/work/app", Some("main"), true),
            worktree("/work/trees/topic", Some("topic"), false),
        ],
        None,
    );
    assert_eq!(
        refs.default_checkout().map(|entry| entry.name.as_ref()),
        Some("release")
    );
}

#[test]
fn refs_default_checkout_first_when_all_busy() {
    let refs = loaded(
        vec![
            branch("refs/heads/main", true, 2),
            branch("refs/heads/topic", false, 1),
        ],
        vec![
            worktree("/work/app", Some("main"), true),
            worktree("/work/trees/topic", Some("topic"), false),
        ],
        None,
    );
    assert_eq!(
        refs.default_checkout().map(|entry| entry.name.as_ref()),
        Some("main")
    );
}

#[test]
fn refs_checked_out_ignores_bare() {
    let refs = loaded(
        vec![branch("refs/heads/bare-branch", false, 1)],
        vec![bare_worktree("/work/app.git", Some("bare-branch"))],
        None,
    );
    assert_eq!(
        refs.find(BranchMode::Existing, "bare-branch")
            .and_then(|entry| entry.checked_out_at.clone()),
        None
    );
}

#[test]
fn refs_checked_out_ignores_tag_ref() {
    let refs = loaded(
        vec![branch("refs/heads/main", true, 1)],
        vec![GitWorktree {
            ref_name: Some("refs/tags/v1".into()),
            ..worktree("/work/trees/tag", None, false)
        }],
        None,
    );
    assert_eq!(
        refs.find(BranchMode::Existing, "main")
            .and_then(|entry| entry.checked_out_at.clone()),
        None
    );
}

#[test]
fn refs_checked_out_ignores_detached() {
    let refs = loaded(
        vec![branch("refs/heads/main", true, 1)],
        vec![worktree("/work/trees/detached", None, false)],
        None,
    );
    assert_eq!(
        refs.find(BranchMode::Existing, "main")
            .and_then(|entry| entry.checked_out_at.clone()),
        None
    );
}

#[test]
fn refs_worktree_paths_include_bare() {
    let refs = loaded(
        vec![branch("refs/heads/main", true, 1)],
        vec![
            worktree("/work/app", Some("main"), true),
            bare_worktree("/work/app.git", None),
        ],
        None,
    );
    assert!(refs.worktree_paths.contains(Path::new("/work/app")));
    assert!(refs.worktree_paths.contains(Path::new("/work/app.git")));
}

#[test]
fn refs_entries_match_modes() {
    let refs = refs_for_conflicts();
    assert_eq!(refs.entries(BranchMode::New).len(), refs.bases.len());
    assert_eq!(
        refs.entries(BranchMode::Existing).len(),
        refs.checkouts.len()
    );
}

#[test]
fn refs_candidates_match_entries() {
    let refs = refs_for_conflicts();
    for mode in [BranchMode::New, BranchMode::Existing] {
        let entries = refs.entries(mode);
        let candidates = refs.candidates(mode);
        assert_eq!(entries.len(), candidates.len());
        for (index, candidate) in candidates.iter().enumerate() {
            assert_eq!(candidate.id, index);
            assert_eq!(
                Some(candidate.string.as_str()),
                entries.get(index).map(|entry| entry.name.as_ref())
            );
        }
    }
}

#[test]
fn worktree_path_joins_location() {
    assert_eq!(
        worktree_path_for(Ok(PathBuf::from("/work/trees")), "spike"),
        Some(PathBuf::from("/work/trees/spike"))
    );
}

#[test]
fn worktree_path_rejects_invalid_folder() {
    assert_eq!(
        worktree_path_for(Ok(PathBuf::from("/work/trees")), "a/b"),
        None
    );
    assert_eq!(
        worktree_path_for(Ok(PathBuf::from("/work/trees")), ".."),
        None
    );
}

#[test]
fn worktree_path_rejects_invalid_location() {
    assert_eq!(
        worktree_path_for(Err("bad location".to_string()), "spike"),
        None
    );
}

#[test]
fn location_problem_folder_first() {
    assert_eq!(
        location_problem_for(
            "",
            Err("bad".to_string()),
            None,
            &PathStatus::Unreadable(String::new())
        )
        .as_deref(),
        Some("Specify the name of the worktree folder")
    );
}

#[test]
fn location_problem_accepts_available() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::Available
        ),
        None
    );
}

#[test]
fn location_problem_accepts_checking() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::Checking
        ),
        None
    );
}

#[test]
fn location_problem_not_empty() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::NotEmpty
        )
        .as_deref(),
        Some("/work/trees/spike already exists and is not empty")
    );
}

#[test]
fn location_problem_not_directory() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::NotADirectory
        )
        .as_deref(),
        Some("/work/trees/spike is a file")
    );
}

#[test]
fn location_problem_under_file() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::UnderAFile(PathBuf::from("/work/trees/notes.txt"))
        )
        .as_deref(),
        Some("/work/trees/notes.txt is a file")
    );
}

#[test]
fn location_problem_unreadable() {
    assert_eq!(
        location_problem_for(
            "spike",
            Ok(PathBuf::from("/work/trees")),
            None,
            &PathStatus::Unreadable("denied".to_string())
        )
        .as_deref(),
        Some("Cannot read /work/trees/spike: denied")
    );
}

#[test]
fn location_problem_existing_worktree() {
    let mut paths = HashSet::default();
    paths.insert(PathBuf::from("/work/trees/topic"));
    assert_eq!(
        location_problem_for(
            "topic",
            Ok(PathBuf::from("/work/trees")),
            Some(&paths),
            &PathStatus::Available
        )
        .as_deref(),
        Some("A worktree already exists at /work/trees/topic")
    );
}

#[test]
fn location_problem_existing_worktree_other_folder_ok() {
    let mut paths = HashSet::default();
    paths.insert(PathBuf::from("/work/trees/topic"));
    assert_eq!(
        location_problem_for(
            "other",
            Ok(PathBuf::from("/work/trees")),
            Some(&paths),
            &PathStatus::Available
        ),
        None
    );
}

#[test]
fn branch_problem_new_valid() {
    let refs = refs_for_conflicts();
    let main = local_entry("main");
    assert_eq!(
        branch_problem_for(&new_choice("spike", Some(&main)), &refs),
        None
    );
}

#[test]
fn branch_problem_new_missing_base() {
    let refs = refs_for_conflicts();
    assert_eq!(
        branch_problem_for(&new_choice("spike", None), &refs).as_deref(),
        Some("Choose the branch to base the new one on")
    );
}

#[test]
fn branch_problem_new_invalid_name() {
    let refs = refs_for_conflicts();
    let main = local_entry("main");
    assert_eq!(
        branch_problem_for(&new_choice("a b", Some(&main)), &refs).as_deref(),
        Some("a b is not a valid branch name")
    );
}

#[test]
fn branch_problem_existing_none() {
    let refs = refs_for_conflicts();
    assert_eq!(
        branch_problem_for(&existing_choice(None), &refs).as_deref(),
        Some("Choose the branch to check out")
    );
}

#[test]
fn branch_problem_existing_free() {
    let refs = refs_for_conflicts();
    let free = local_entry("release");
    assert_eq!(
        branch_problem_for(&existing_choice(Some(&free)), &refs),
        None
    );
}

#[test]
fn branch_problem_existing_checked_out() {
    let refs = refs_for_conflicts();
    let busy = BranchEntry {
        checked_out_at: Some(PathBuf::from("/work/trees/topic")),
        ..local_entry("topic")
    };
    assert_eq!(
        branch_problem_for(&existing_choice(Some(&busy)), &refs).as_deref(),
        Some("topic is checked out in /work/trees/topic")
    );
}

#[test]
fn branch_problem_existing_head_branch_is_checked_out_here() {
    let refs = refs_for_conflicts();
    let head = BranchEntry {
        is_head: true,
        checked_out_at: Some(PathBuf::from("/work/app")),
        ..local_entry("main")
    };
    assert_eq!(
        branch_problem_for(&existing_choice(Some(&head)), &refs).as_deref(),
        Some("main is checked out in this worktree")
    );
    let head_without_worktree = BranchEntry {
        is_head: true,
        ..local_entry("main")
    };
    assert_eq!(
        branch_problem_for(&existing_choice(Some(&head_without_worktree)), &refs).as_deref(),
        Some("main is checked out in this worktree")
    );
}

#[test]
fn worktree_branch_new_local_base() {
    let refs = refs_for_conflicts();
    let main = local_entry("main");
    assert_eq!(
        worktree_branch(&new_choice("spike", Some(&main)), &refs),
        Ok(WorktreeBranch::New {
            name: "spike".to_string(),
            base_ref: "refs/heads/main".to_string(),
            base_remote: None,
        })
    );
}

#[test]
fn worktree_branch_new_remote_base() {
    let refs = refs_for_conflicts();
    let base = remote_entry("origin/main");
    assert_eq!(
        worktree_branch(&new_choice("spike", Some(&base)), &refs),
        Ok(WorktreeBranch::New {
            name: "spike".to_string(),
            base_ref: "refs/remotes/origin/main".to_string(),
            base_remote: RemoteBranchName::parse("origin/main"),
        })
    );
}

#[test]
fn worktree_branch_new_other_base() {
    let refs = refs_for_conflicts();
    let tag = other_ref("refs/tags/v1.0");
    assert_eq!(
        worktree_branch(&new_choice("hotfix", Some(&tag)), &refs),
        Ok(WorktreeBranch::New {
            name: "hotfix".to_string(),
            base_ref: "refs/tags/v1.0".to_string(),
            base_remote: None,
        })
    );
}

#[test]
fn worktree_branch_existing_local() {
    let refs = refs_for_conflicts();
    let topic = local_entry("topic");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&topic)), &refs),
        Ok(WorktreeBranch::Existing {
            name: "topic".to_string()
        })
    );
}

#[test]
fn worktree_branch_existing_remote_tracking() {
    let refs = refs_for_conflicts();
    let review = remote_entry("origin/review");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&review)), &refs),
        Ok(WorktreeBranch::Tracking {
            remote: RemoteBranchName::parse("origin/review").expect("remote"),
        })
    );
}

#[test]
fn worktree_branch_existing_remote_twin() {
    let refs = refs_for_conflicts();
    let twin = remote_entry("origin/main");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&twin)), &refs),
        Ok(WorktreeBranch::Existing {
            name: "main".to_string()
        })
    );
}

#[test]
fn worktree_branch_existing_other() {
    let refs = refs_for_conflicts();
    let tag = other_ref("refs/tags/v1.0");
    assert_eq!(
        worktree_branch(&existing_choice(Some(&tag)), &refs),
        Ok(WorktreeBranch::Existing {
            name: "v1.0".to_string()
        })
    );
}

#[test]
fn suggested_folder_new_branch() {
    let base = local_entry("main");
    assert_eq!(
        suggested_folder_name(&new_choice("feature/login", Some(&base))),
        "feature_login"
    );
}

#[test]
fn suggested_folder_new_empty() {
    let base = local_entry("main");
    assert_eq!(suggested_folder_name(&new_choice("", Some(&base))), "");
}

#[test]
fn suggested_folder_existing_local() {
    let topic = local_entry("topic");
    assert_eq!(
        suggested_folder_name(&existing_choice(Some(&topic))),
        "topic"
    );
}

#[test]
fn suggested_folder_existing_remote() {
    let remote = remote_entry("origin/feature/ünï");
    assert_eq!(
        suggested_folder_name(&existing_choice(Some(&remote))),
        "feature_ünï"
    );
}

#[test]
fn suggested_folder_existing_none() {
    assert_eq!(suggested_folder_name(&existing_choice(None)), "");
}

#[test]
fn choices_remember_custom_location() {
    let choices = choices_to_remember(
        Some(PathBuf::from("/work/other")),
        Some(PathBuf::from("/work/worktrees/app")),
        BranchMode::New,
    );
    assert_eq!(choices.location.as_deref(), Some("/work/other"));
}

#[test]
fn choices_omit_default_location() {
    let choices = choices_to_remember(
        Some(PathBuf::from("/work/worktrees/app")),
        Some(PathBuf::from("/work/worktrees/app")),
        BranchMode::New,
    );
    assert_eq!(choices.location, None);
}

#[test]
fn choices_keep_mode() {
    let choices = choices_to_remember(None, None, BranchMode::Existing);
    assert_eq!(choices.mode, Some(BranchMode::Existing));
}

#[test]
fn recent_inserts_front() {
    assert_eq!(
        with_recent_repository(Vec::new(), Path::new("/work/a")),
        vec![PathBuf::from("/work/a")]
    );
}

#[test]
fn recent_moves_existing_front() {
    assert_eq!(
        with_recent_repository(
            vec![
                PathBuf::from("/work/a"),
                PathBuf::from("/work/b"),
                PathBuf::from("/work/c"),
            ],
            Path::new("/work/c")
        ),
        vec![
            PathBuf::from("/work/c"),
            PathBuf::from("/work/a"),
            PathBuf::from("/work/b"),
        ]
    );
}

#[test]
fn recent_drops_duplicates() {
    assert_eq!(
        with_recent_repository(
            vec![PathBuf::from("/work/a"), PathBuf::from("/work/a")],
            Path::new("/work/a")
        ),
        vec![PathBuf::from("/work/a")]
    );
}

#[test]
fn recent_truncates_limit() {
    let many: Vec<PathBuf> = (0..MAX_RECENT_REPOSITORIES + 5)
        .map(|index| PathBuf::from(format!("/work/{index}")))
        .collect();
    let recent = with_recent_repository(many, Path::new("/work/new"));
    assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES);
    assert_eq!(recent.first(), Some(&PathBuf::from("/work/new")));
}

#[test]
fn remembered_key_format() {
    assert_eq!(
        remembered_choices_key(Path::new("/work/app")),
        "git_worktree_form:/work/app"
    );
}

#[test]
fn remembered_key_distinct_paths() {
    assert_ne!(
        remembered_choices_key(Path::new("/work/app")),
        remembered_choices_key(Path::new("/work/app2"))
    );
    assert_eq!(
        remembered_choices_key(Path::new("/work/мой")),
        "git_worktree_form:/work/мой"
    );
}

#[test]
fn refs_state_no_repo_error() {
    assert_eq!(
        RefsState::NoRepository.loaded().err().as_deref(),
        Some("Choose a repository")
    );
}

#[test]
fn refs_state_loading_error() {
    assert_eq!(
        RefsState::Loading.loaded().err().as_deref(),
        Some("Loading branches…")
    );
}

#[test]
fn refs_state_failed_error() {
    assert_eq!(
        RefsState::Failed(SharedString::new_static("denied"))
            .loaded()
            .err()
            .as_deref(),
        Some("Cannot read the branches: denied")
    );
}

#[test]
fn refs_state_loaded_ok() {
    let loaded = RefsState::Loaded(Arc::new(LoadedRefs::new(RepositoryRefs::default())));
    assert!(loaded.loaded().is_ok());
}

#[test]
fn branch_modes_serialize_snake_case() {
    assert_eq!(
        serde_json::to_string(&BranchMode::New).ok().as_deref(),
        Some("\"new\"")
    );
    assert_eq!(
        serde_json::to_string(&BranchMode::Existing).ok().as_deref(),
        Some("\"existing\"")
    );
    assert_eq!(BranchMode::default(), BranchMode::New);
}

fn init_test(cx: &mut TestAppContext) {
    zlog::init_test();
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(LoadThemes::JustBase, cx);
        AllLanguageSettings::register(cx);
        editor::init(cx);
        ProjectSettings::register(cx);
        WorktreeSettings::register(cx);
        WorkspaceSettings::register(cx);
        cx.set_global(db::AppDatabase::test_new());
    });
}

#[derive(Default)]
struct ManualBackend {
    pending: RefCell<Vec<(PathBuf, oneshot::Sender<Result<RepositoryRefs>>)>>,
}

impl ManualBackend {
    fn answer(&self, path: &str, refs: RepositoryRefs) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(index) = pending
            .iter()
            .position(|(pending_path, _)| pending_path == Path::new(path))
        else {
            panic!("no load of {path} is waiting");
        };
        let (_, sender) = pending.remove(index);
        sender.send(Ok(refs)).is_ok()
    }

    fn answer_err(&self, path: &str, error: &str) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(index) = pending
            .iter()
            .position(|(pending_path, _)| pending_path == Path::new(path))
        else {
            panic!("no load of {path} is waiting");
        };
        let (_, sender) = pending.remove(index);
        sender.send(Err(anyhow::anyhow!("{error}"))).is_ok()
    }
}

impl WorktreeFormBackend for ManualBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>> {
        let (sender, receiver) = oneshot::channel();
        self.pending
            .borrow_mut()
            .push((repository.work_directory.clone(), sender));
        cx.background_spawn(async move { receiver.await? })
    }
}

fn refs_for_repository(anchor: &str, branches: Vec<GitBranch>) -> RepositoryRefs {
    RepositoryRefs {
        branches,
        worktrees: vec![worktree(anchor, Some("main"), true)],
        default_branch: None,
        anchor_path: PathBuf::from(anchor),
    }
}

fn manual_form_with<'a>(
    repositories: &[&str],
    prefill: NewWorktreePrefill,
    cx: &'a mut TestAppContext,
) -> (
    Rc<ManualBackend>,
    Entity<NewWorktreeForm>,
    &'a mut VisualTestContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    let backend = Rc::new(ManualBackend::default());
    let repositories: Vec<WorktreeFormRepository> = repositories
        .iter()
        .map(|path| WorktreeFormRepository::new(PathBuf::from(path)))
        .collect();
    let (form, cx) = cx.add_window_view({
        let backend: Rc<dyn WorktreeFormBackend> = backend.clone();
        move |window, cx| NewWorktreeForm::new(backend, fs, repositories, prefill, window, cx)
    });
    (backend, form, cx)
}

fn manual_form<'a>(
    repositories: &[&str],
    cx: &'a mut TestAppContext,
) -> (
    Rc<ManualBackend>,
    Entity<NewWorktreeForm>,
    &'a mut VisualTestContext,
) {
    manual_form_with(repositories, NewWorktreePrefill::default(), cx)
}

fn set_editor(editor: &Entity<Editor>, text: &str, cx: &mut VisualTestContext) {
    editor.update_in(cx, |editor, window, cx| editor.set_text(text, window, cx));
    cx.run_until_parked();
}

#[gpui::test]
async fn form_starts_loading_first_repository(cx: &mut TestAppContext) {
    let (_backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    form.read_with(cx, |form, _| {
        assert!(form.is_loading());
        assert_eq!(
            form.repository().map(|repository| repository.name.as_ref()),
            Some("app")
        );
    });
}

#[gpui::test]
async fn form_without_repositories_has_no_selection(cx: &mut TestAppContext) {
    let (_backend, form, cx) = manual_form(&[], cx);
    cx.run_until_parked();
    form.read_with(cx, |form, cx| {
        assert!(form.repository().is_none());
        assert!(form.loaded_refs().is_none());
        assert_eq!(
            form.request(cx).err().as_deref(),
            Some("Choose a repository")
        );
    });
}

#[gpui::test]
async fn form_load_failure_reports_error_without_refs(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/broken"], cx);
    cx.run_until_parked();
    assert!(backend.answer_err("/work/broken", "fatal: not a git repository"));
    cx.run_until_parked();
    form.read_with(cx, |form, _| {
        assert_eq!(
            form.load_error().map(|error| error.as_ref()),
            Some("fatal: not a git repository")
        );
        assert!(form.loaded_refs().is_none());
        assert!(!form.is_loading());
    });
}

#[gpui::test]
async fn form_load_success_exposes_refs(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository(
            "/work/app",
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1)
            ]
        )
    ));
    cx.run_until_parked();
    form.read_with(cx, |form, _| {
        let refs = form.loaded_refs().expect("refs loaded");
        assert_eq!(names(&refs.bases), ["main", "topic"]);
        assert_eq!(form.chosen().map(|entry| entry.name.as_ref()), Some("main"));
    });
}

#[gpui::test]
async fn form_prefill_branch_name_fills_editor(cx: &mut TestAppContext) {
    let (_backend, form, cx) = manual_form_with(
        &["/work/app"],
        NewWorktreePrefill {
            branch_name: Some("feature/prefilled".to_string()),
            ..NewWorktreePrefill::default()
        },
        cx,
    );
    cx.run_until_parked();
    let editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    assert_eq!(
        editor.read_with(cx, |editor, cx| editor.text(cx)),
        "feature/prefilled"
    );
    form.read_with(cx, |form, _| assert_eq!(form.mode(), BranchMode::New));
}

#[gpui::test]
async fn form_prefill_mode_existing_starts_existing(cx: &mut TestAppContext) {
    let (_backend, form, cx) = manual_form_with(
        &["/work/app"],
        NewWorktreePrefill {
            mode: Some(BranchMode::Existing),
            ..NewWorktreePrefill::default()
        },
        cx,
    );
    cx.run_until_parked();
    form.read_with(cx, |form, _| assert_eq!(form.mode(), BranchMode::Existing));
}

#[gpui::test]
async fn form_prefill_git_ref_selects_listed_base(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form_with(
        &["/work/app"],
        NewWorktreePrefill {
            git_ref: Some("topic".to_string()),
            ..NewWorktreePrefill::default()
        },
        cx,
    );
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository(
            "/work/app",
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1)
            ]
        )
    ));
    cx.run_until_parked();
    form.read_with(cx, |form, _| {
        let chosen = form.chosen().expect("a base is chosen");
        assert_eq!(chosen.name.as_ref(), "topic");
        assert_eq!(chosen.kind, RefKind::Local);
    });
}

#[gpui::test]
async fn form_prefill_unknown_ref_selects_other_base(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form_with(
        &["/work/app"],
        NewWorktreePrefill {
            git_ref: Some("refs/tags/v1.0".to_string()),
            ..NewWorktreePrefill::default()
        },
        cx,
    );
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    form.read_with(cx, |form, _| {
        let chosen = form.chosen().expect("a base is chosen");
        assert_eq!(chosen.name.as_ref(), "v1.0");
        assert_eq!(
            chosen.kind,
            RefKind::Other {
                git_ref: "refs/tags/v1.0".to_string()
            }
        );
    });
}

#[gpui::test]
async fn form_set_location_marks_location_custom(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        form.set_location(Path::new("/work/custom"), window, cx)
    });
    cx.run_until_parked();
    let editor = form.read_with(cx, |form, _| form.location_editor().clone());
    assert_eq!(
        editor.read_with(cx, |editor, cx| editor.text(cx)),
        "/work/custom"
    );
}

#[gpui::test]
async fn form_folder_follows_branch_editor_edit(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    let branch_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    let folder_editor = form.read_with(cx, |form, _| form.folder_name_editor().clone());
    set_editor(&branch_editor, "fix/crash start", cx);
    assert_eq!(
        folder_editor.read_with(cx, |editor, cx| editor.text(cx)),
        "fix_crash_start"
    );
}

#[gpui::test]
async fn form_custom_folder_not_overwritten_by_branch_edit(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    let branch_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    let folder_editor = form.read_with(cx, |form, _| form.folder_name_editor().clone());
    set_editor(&folder_editor, "custom", cx);
    set_editor(&branch_editor, "feature/other", cx);
    assert_eq!(
        folder_editor.read_with(cx, |editor, cx| editor.text(cx)),
        "custom"
    );
}

#[gpui::test]
async fn form_submit_emits_request_event(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    let branch_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    set_editor(&branch_editor, "spike", cx);
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.submit(true, cx));
    cx.run_until_parked();
    let events = events.borrow();
    assert_eq!(events.len(), 1);
    match &events[0] {
        NewWorktreeFormEvent::Submit {
            request,
            in_new_window,
        } => {
            assert!(*in_new_window);
            assert_eq!(request.branch_name(), "spike");
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[gpui::test]
async fn form_invalid_submit_emits_nothing(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.submit(false, cx));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());
}

#[gpui::test]
async fn form_does_not_open_the_current_worktree_for_the_head_branch(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository(
            "/work/app",
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1),
            ]
        )
    ));
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    let list = form.read_with(cx, |form, _| form.branch_list().clone());
    list.update_in(cx, |picker, window, cx| {
        let index = picker
            .delegate
            .visible_entries()
            .iter()
            .position(|entry| entry.name.as_ref() == "main")
            .expect("main listed");
        picker.set_selected_index(index, None, true, window, cx);
    });
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());
    form.read_with(cx, |form, cx| {
        assert_eq!(
            form.branch_problem(cx).as_deref(),
            Some("main is checked out in this worktree")
        );
    });
}

#[gpui::test]
async fn form_open_checked_out_worktree_emits_only_in_existing_mode(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    let refs = RepositoryRefs {
        branches: vec![
            branch("refs/heads/main", true, 2),
            branch("refs/heads/topic", false, 1),
        ],
        worktrees: vec![
            worktree("/work/app", Some("main"), true),
            worktree("/work/trees/topic", Some("topic"), false),
        ],
        default_branch: None,
        anchor_path: PathBuf::from("/work/app"),
    };
    assert!(backend.answer("/work/app", refs));
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    assert!(events.borrow().is_empty());
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    let list = form.read_with(cx, |form, _| form.branch_list().clone());
    list.update_in(cx, |picker, window, cx| {
        let index = picker
            .delegate
            .visible_entries()
            .iter()
            .position(|entry| entry.name.as_ref() == "topic")
            .expect("topic listed");
        picker.set_selected_index(index, None, true, window, cx);
    });
    cx.run_until_parked();
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    cx.run_until_parked();
    assert_eq!(
        events.borrow().as_slice(),
        [NewWorktreeFormEvent::OpenWorktree(PathBuf::from(
            "/work/trees/topic"
        ))]
    );
}

#[gpui::test]
async fn form_set_mode_moves_focus(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        assert!(
            form.branch_filter()
                .focus_handle(cx)
                .contains_focused(window, cx)
        );
        form.set_mode(BranchMode::New, window, cx);
    });
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        assert!(
            form.branch_name_editor()
                .focus_handle(cx)
                .contains_focused(window, cx)
        );
    });
}

#[gpui::test]
async fn check_worktree_path_reports_missing_available(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        "/work",
        json!({ "empty": {}, "busy": { "file.txt": "" }, "file.txt": "" }),
    )
    .await;
    assert_eq!(
        check_worktree_path(fs.as_ref(), Path::new("/work/fresh")).await,
        PathStatus::Available
    );
}

#[gpui::test]
async fn check_worktree_path_reports_empty_directory_available(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree("/work", json!({ "empty": {} })).await;
    assert_eq!(
        check_worktree_path(fs.as_ref(), Path::new("/work/empty")).await,
        PathStatus::Available
    );
}

#[gpui::test]
async fn check_worktree_path_reports_busy_directory(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree("/work", json!({ "busy": { "file.txt": "" } }))
        .await;
    assert_eq!(
        check_worktree_path(fs.as_ref(), Path::new("/work/busy")).await,
        PathStatus::NotEmpty
    );
}

#[gpui::test]
async fn check_worktree_path_reports_file(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree("/work", json!({ "file.txt": "" })).await;
    assert_eq!(
        check_worktree_path(fs.as_ref(), Path::new("/work/file.txt")).await,
        PathStatus::NotADirectory
    );
}

#[gpui::test]
async fn check_worktree_path_reports_under_file(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree("/work", json!({ "file.txt": "" })).await;
    assert_eq!(
        check_worktree_path(fs.as_ref(), Path::new("/work/file.txt/nested/tree")).await,
        PathStatus::UnderAFile(PathBuf::from("/work/file.txt"))
    );
}

#[gpui::test]
async fn form_confirm_remembers_choices(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository(
            "/work/app",
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1)
            ]
        )
    ));
    cx.run_until_parked();
    let branch_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    set_editor(&branch_editor, "spike", cx);
    form.update_in(cx, |form, window, cx| {
        form.set_location(Path::new("/work/other"), window, cx)
    });
    cx.run_until_parked();
    let request = form
        .update(cx, |form, cx| form.confirm(cx))
        .expect("valid form");
    assert_eq!(request.path, PathBuf::from("/work/other/spike"));
    cx.run_until_parked();
    let anchor = PathBuf::from("/work/app");
    let choices = cx.update(|_, cx| remembered_choices(&anchor, cx));
    assert_eq!(choices.location.as_deref(), Some("/work/other"));
}
