#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2378 lines")
)]
use super::*;
use zed_actions::NewWorktreeBranchTarget;

#[test]
fn remote_branch_name_parse_valid_0() {
    let parsed = RemoteBranchName::parse("origin/main").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), format!("{}/{}", "origin", "main"));
}

#[test]
fn remote_branch_name_parse_valid_1() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/main").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), format!("{}/{}", "origin", "main"));
}

#[test]
fn remote_branch_name_parse_valid_2() {
    let parsed = RemoteBranchName::parse("upstream/release-1").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "release-1");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "upstream", "release-1")
    );
}

#[test]
fn remote_branch_name_parse_valid_3() {
    let parsed = RemoteBranchName::parse("origin/feature/foo").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "feature/foo");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin", "feature/foo")
    );
}

#[test]
fn remote_branch_name_parse_valid_4() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/dev").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), format!("{}/{}", "upstream", "dev"));
}

#[test]
fn remote_branch_name_parse_valid_5() {
    let parsed = RemoteBranchName::parse("fork/my-branch").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "my-branch");
    assert_eq!(parsed.display_name(), format!("{}/{}", "fork", "my-branch"));
}

#[test]
fn remote_branch_name_parse_valid_6() {
    let parsed = RemoteBranchName::parse("origin/HEAD-like").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "HEAD-like");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin", "HEAD-like")
    );
}

#[test]
fn remote_branch_name_parse_valid_7() {
    let parsed = RemoteBranchName::parse("remote/a").unwrap();
    assert_eq!(parsed.remote_name, "remote");
    assert_eq!(parsed.branch_name, "a");
    assert_eq!(parsed.display_name(), format!("{}/{}", "remote", "a"));
}

#[test]
fn remote_branch_name_parse_valid_8() {
    let parsed = RemoteBranchName::parse("r/b/c/d").unwrap();
    assert_eq!(parsed.remote_name, "r");
    assert_eq!(parsed.branch_name, "b/c/d");
    assert_eq!(parsed.display_name(), format!("{}/{}", "r", "b/c/d"));
}

#[test]
fn remote_branch_name_parse_valid_9() {
    let parsed = RemoteBranchName::parse("origin/123").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "123");
    assert_eq!(parsed.display_name(), format!("{}/{}", "origin", "123"));
}

#[test]
fn remote_branch_name_parse_valid_10() {
    let parsed = RemoteBranchName::parse("origin/release/v2.0.0").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "release/v2.0.0");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin", "release/v2.0.0")
    );
}

#[test]
fn remote_branch_name_parse_valid_11() {
    let parsed = RemoteBranchName::parse("github/user-topic").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "user-topic");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "github", "user-topic")
    );
}

#[test]
fn remote_branch_name_parse_valid_12() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/feature/nested/deep").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "feature/nested/deep");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin", "feature/nested/deep")
    );
}

#[test]
fn remote_branch_name_parse_valid_13() {
    let parsed = RemoteBranchName::parse("a/b").unwrap();
    assert_eq!(parsed.remote_name, "a");
    assert_eq!(parsed.branch_name, "b");
    assert_eq!(parsed.display_name(), format!("{}/{}", "a", "b"));
}

#[test]
fn remote_branch_name_parse_valid_14() {
    let parsed = RemoteBranchName::parse("A/B").unwrap();
    assert_eq!(parsed.remote_name, "A");
    assert_eq!(parsed.branch_name, "B");
    assert_eq!(parsed.display_name(), format!("{}/{}", "A", "B"));
}

#[test]
fn remote_branch_name_parse_valid_15() {
    let parsed = RemoteBranchName::parse("origin-hub/main").unwrap();
    assert_eq!(parsed.remote_name, "origin-hub");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin-hub", "main")
    );
}

#[test]
fn remote_branch_name_parse_valid_16() {
    let parsed = RemoteBranchName::parse("origin/main_2").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "main_2");
    assert_eq!(parsed.display_name(), format!("{}/{}", "origin", "main_2"));
}

#[test]
fn remote_branch_name_parse_valid_17() {
    let parsed = RemoteBranchName::parse("origin/MAIN").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "MAIN");
    assert_eq!(parsed.display_name(), format!("{}/{}", "origin", "MAIN"));
}

#[test]
fn remote_branch_name_parse_valid_18() {
    let parsed = RemoteBranchName::parse("o/m").unwrap();
    assert_eq!(parsed.remote_name, "o");
    assert_eq!(parsed.branch_name, "m");
    assert_eq!(parsed.display_name(), format!("{}/{}", "o", "m"));
}

#[test]
fn remote_branch_name_parse_valid_19() {
    let parsed = RemoteBranchName::parse("origin/fix/bug-123").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "fix/bug-123");
    assert_eq!(
        parsed.display_name(),
        format!("{}/{}", "origin", "fix/bug-123")
    );
}

#[test]
fn remote_branch_name_parse_invalid_0() {
    assert!(RemoteBranchName::parse("").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_1() {
    assert!(RemoteBranchName::parse("main").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_2() {
    assert!(RemoteBranchName::parse("origin").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_3() {
    assert!(RemoteBranchName::parse("refs/heads/main").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_4() {
    assert!(RemoteBranchName::parse("/main").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_5() {
    assert!(RemoteBranchName::parse("origin/").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_6() {
    assert!(RemoteBranchName::parse("/").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_7() {
    assert!(RemoteBranchName::parse("refs/remotes//main").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_8() {
    assert!(RemoteBranchName::parse("refs/remotes/origin/").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_9() {
    assert!(RemoteBranchName::parse("refs/remotes/").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_10() {
    assert!(RemoteBranchName::parse("HEAD").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_11() {
    assert!(RemoteBranchName::parse("feature").is_none());
}

#[test]
fn remote_branch_name_parse_invalid_12() {
    assert!(RemoteBranchName::parse("refs/tags/v1").is_none());
}

#[test]
fn worktree_target_label_case_0() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
    assert_eq!(target.branch_label(false, None), "HEAD");
}

#[test]
fn worktree_target_label_case_1() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
    assert_eq!(target.branch_label(false, Some("main")), "main");
}

#[test]
fn worktree_target_label_case_2() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
    assert_eq!(target.branch_label(false, Some("feature")), "feature");
}

#[test]
fn worktree_target_label_case_3() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
    assert_eq!(target.branch_label(true, Some("main")), "current branches");
}

#[test]
fn worktree_target_label_case_4() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
    assert_eq!(target.branch_label(true, None), "current branches");
}

#[test]
fn worktree_target_label_case_5() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("dev")), "origin/main");
}

#[test]
fn worktree_target_label_case_6() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, None), "origin/main");
}

#[test]
fn worktree_target_label_case_7() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "develop".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "develop".to_string()
        }
    );
    assert_eq!(target.branch_label(true, Some("dev")), "upstream/develop");
}

#[test]
fn worktree_target_label_case_8() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "release-1".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "release-1".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("release-1")),
        "fork/release-1"
    );
}

#[test]
fn worktree_create_targets_matrix_0() {
    let default_branch = None;
    let targets = worktree_create_targets(true, default_branch, None);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_1() {
    let default_branch = None;
    let targets = worktree_create_targets(true, default_branch, Some("main"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_2() {
    let default_branch = None;
    let targets = worktree_create_targets(true, default_branch, Some("dev"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_3() {
    let default_branch = None;
    let targets = worktree_create_targets(true, default_branch, Some("feature"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_4() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, None);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_5() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("main"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_6() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("dev"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_7() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("feature"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_8() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "dev".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, None);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_9() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "dev".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("main"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_10() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "dev".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("dev"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_11() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "dev".to_string(),
    }));
    let targets = worktree_create_targets(true, default_branch, Some("feature"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_12() {
    let default_branch = None;
    let targets = worktree_create_targets(false, default_branch, None);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_13() {
    let default_branch = None;
    let targets = worktree_create_targets(false, default_branch, Some("main"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_14() {
    let default_branch = None;
    let targets = worktree_create_targets(false, default_branch, Some("feature"));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0], WorktreeCreateTarget::CurrentBranch);
    assert_eq!(
        targets[0].branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_targets_matrix_15() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, Some("main"));
    assert_eq!(targets.len(), 1);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }))
    );
}

#[test]
fn worktree_create_targets_matrix_16() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "develop".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, Some("develop"));
    assert_eq!(targets.len(), 1);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "upstream".to_string(),
            branch_name: "develop".to_string()
        }))
    );
}

#[test]
fn worktree_create_targets_matrix_17() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, Some("feature"));
    assert_eq!(targets.len(), 2);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }))
    );
    assert_eq!(targets[1], WorktreeCreateTarget::CurrentBranch);
}

#[test]
fn worktree_create_targets_matrix_18() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, None);
    assert_eq!(targets.len(), 2);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }))
    );
    assert_eq!(targets[1], WorktreeCreateTarget::CurrentBranch);
}

#[test]
fn worktree_create_targets_matrix_19() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "master".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, Some("main"));
    assert_eq!(targets.len(), 2);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "upstream".to_string(),
            branch_name: "master".to_string()
        }))
    );
    assert_eq!(targets[1], WorktreeCreateTarget::CurrentBranch);
}

#[test]
fn worktree_create_targets_matrix_20() {
    let default_branch = Some(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "release".to_string(),
    }));
    let targets = worktree_create_targets(false, default_branch, Some("dev"));
    assert_eq!(targets.len(), 2);
    assert_eq!(
        targets[0],
        WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
            remote_name: "fork".to_string(),
            branch_name: "release".to_string()
        }))
    );
    assert_eq!(targets[1], WorktreeCreateTarget::CurrentBranch);
}

#[test]
fn remote_branch_name_parse_combo_20() {
    let parsed = RemoteBranchName::parse("origin/main").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "origin/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_20() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/main").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_21() {
    let parsed = RemoteBranchName::parse("origin/master").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "origin/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_21() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/master").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_22() {
    let parsed = RemoteBranchName::parse("origin/develop").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "origin/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_22() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/develop").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_23() {
    let parsed = RemoteBranchName::parse("origin/dev").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "origin/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_23() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/dev").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_24() {
    let parsed = RemoteBranchName::parse("origin/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "origin/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_24() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_25() {
    let parsed = RemoteBranchName::parse("origin/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "origin/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_25() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_26() {
    let parsed = RemoteBranchName::parse("origin/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "origin/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_26() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_27() {
    let parsed = RemoteBranchName::parse("origin/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "origin/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_27() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_28() {
    let parsed = RemoteBranchName::parse("origin/v1").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "origin/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_28() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/v1").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_29() {
    let parsed = RemoteBranchName::parse("origin/wip").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "origin/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_29() {
    let parsed = RemoteBranchName::parse("refs/remotes/origin/wip").unwrap();
    assert_eq!(parsed.remote_name, "origin");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_30() {
    let parsed = RemoteBranchName::parse("upstream/main").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "upstream/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_30() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/main").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_31() {
    let parsed = RemoteBranchName::parse("upstream/master").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "upstream/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_31() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/master").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_32() {
    let parsed = RemoteBranchName::parse("upstream/develop").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "upstream/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_32() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/develop").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_33() {
    let parsed = RemoteBranchName::parse("upstream/dev").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "upstream/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_33() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/dev").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_34() {
    let parsed = RemoteBranchName::parse("upstream/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "upstream/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_34() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_35() {
    let parsed = RemoteBranchName::parse("upstream/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "upstream/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_35() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_36() {
    let parsed = RemoteBranchName::parse("upstream/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "upstream/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_36() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_37() {
    let parsed = RemoteBranchName::parse("upstream/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "upstream/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_37() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_38() {
    let parsed = RemoteBranchName::parse("upstream/v1").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "upstream/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_38() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/v1").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_39() {
    let parsed = RemoteBranchName::parse("upstream/wip").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "upstream/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_39() {
    let parsed = RemoteBranchName::parse("refs/remotes/upstream/wip").unwrap();
    assert_eq!(parsed.remote_name, "upstream");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_40() {
    let parsed = RemoteBranchName::parse("fork/main").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "fork/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_40() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/main").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_41() {
    let parsed = RemoteBranchName::parse("fork/master").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "fork/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_41() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/master").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_42() {
    let parsed = RemoteBranchName::parse("fork/develop").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "fork/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_42() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/develop").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_43() {
    let parsed = RemoteBranchName::parse("fork/dev").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "fork/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_43() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/dev").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_44() {
    let parsed = RemoteBranchName::parse("fork/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "fork/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_44() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_45() {
    let parsed = RemoteBranchName::parse("fork/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "fork/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_45() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_46() {
    let parsed = RemoteBranchName::parse("fork/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "fork/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_46() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_47() {
    let parsed = RemoteBranchName::parse("fork/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "fork/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_47() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_48() {
    let parsed = RemoteBranchName::parse("fork/v1").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "fork/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_48() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/v1").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_49() {
    let parsed = RemoteBranchName::parse("fork/wip").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "fork/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_49() {
    let parsed = RemoteBranchName::parse("refs/remotes/fork/wip").unwrap();
    assert_eq!(parsed.remote_name, "fork");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_50() {
    let parsed = RemoteBranchName::parse("github/main").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "github/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_50() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/main").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_51() {
    let parsed = RemoteBranchName::parse("github/master").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "github/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_51() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/master").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_52() {
    let parsed = RemoteBranchName::parse("github/develop").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "github/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_52() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/develop").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_53() {
    let parsed = RemoteBranchName::parse("github/dev").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "github/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_53() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/dev").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_54() {
    let parsed = RemoteBranchName::parse("github/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "github/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_54() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_55() {
    let parsed = RemoteBranchName::parse("github/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "github/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_55() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_56() {
    let parsed = RemoteBranchName::parse("github/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "github/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_56() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_57() {
    let parsed = RemoteBranchName::parse("github/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "github/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_57() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_58() {
    let parsed = RemoteBranchName::parse("github/v1").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "github/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_58() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/v1").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_59() {
    let parsed = RemoteBranchName::parse("github/wip").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "github/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_59() {
    let parsed = RemoteBranchName::parse("refs/remotes/github/wip").unwrap();
    assert_eq!(parsed.remote_name, "github");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_60() {
    let parsed = RemoteBranchName::parse("gitlab/main").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "gitlab/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_60() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/main").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_61() {
    let parsed = RemoteBranchName::parse("gitlab/master").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "gitlab/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_61() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/master").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_62() {
    let parsed = RemoteBranchName::parse("gitlab/develop").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "gitlab/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_62() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/develop").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_63() {
    let parsed = RemoteBranchName::parse("gitlab/dev").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "gitlab/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_63() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/dev").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_64() {
    let parsed = RemoteBranchName::parse("gitlab/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "gitlab/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_64() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_65() {
    let parsed = RemoteBranchName::parse("gitlab/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "gitlab/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_65() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_66() {
    let parsed = RemoteBranchName::parse("gitlab/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "gitlab/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_66() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_67() {
    let parsed = RemoteBranchName::parse("gitlab/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "gitlab/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_67() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_68() {
    let parsed = RemoteBranchName::parse("gitlab/v1").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "gitlab/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_68() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/v1").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_69() {
    let parsed = RemoteBranchName::parse("gitlab/wip").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "gitlab/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_69() {
    let parsed = RemoteBranchName::parse("refs/remotes/gitlab/wip").unwrap();
    assert_eq!(parsed.remote_name, "gitlab");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_70() {
    let parsed = RemoteBranchName::parse("my-remote/main").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "my-remote/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_70() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/main").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_71() {
    let parsed = RemoteBranchName::parse("my-remote/master").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "my-remote/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_71() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/master").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_72() {
    let parsed = RemoteBranchName::parse("my-remote/develop").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "my-remote/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_72() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/develop").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_73() {
    let parsed = RemoteBranchName::parse("my-remote/dev").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "my-remote/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_73() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/dev").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_74() {
    let parsed = RemoteBranchName::parse("my-remote/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "my-remote/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_74() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_75() {
    let parsed = RemoteBranchName::parse("my-remote/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "my-remote/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_75() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_76() {
    let parsed = RemoteBranchName::parse("my-remote/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "my-remote/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_76() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_77() {
    let parsed = RemoteBranchName::parse("my-remote/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "my-remote/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_77() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_78() {
    let parsed = RemoteBranchName::parse("my-remote/v1").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "my-remote/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_78() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/v1").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_79() {
    let parsed = RemoteBranchName::parse("my-remote/wip").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "my-remote/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_79() {
    let parsed = RemoteBranchName::parse("refs/remotes/my-remote/wip").unwrap();
    assert_eq!(parsed.remote_name, "my-remote");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_80() {
    let parsed = RemoteBranchName::parse("r1/main").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "r1/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_80() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/main").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_81() {
    let parsed = RemoteBranchName::parse("r1/master").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "r1/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_81() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/master").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_82() {
    let parsed = RemoteBranchName::parse("r1/develop").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "r1/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_82() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/develop").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_83() {
    let parsed = RemoteBranchName::parse("r1/dev").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "r1/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_83() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/dev").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_84() {
    let parsed = RemoteBranchName::parse("r1/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "r1/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_84() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_85() {
    let parsed = RemoteBranchName::parse("r1/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "r1/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_85() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_86() {
    let parsed = RemoteBranchName::parse("r1/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "r1/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_86() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_87() {
    let parsed = RemoteBranchName::parse("r1/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "r1/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_87() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_88() {
    let parsed = RemoteBranchName::parse("r1/v1").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "r1/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_88() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/v1").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_89() {
    let parsed = RemoteBranchName::parse("r1/wip").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "r1/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_89() {
    let parsed = RemoteBranchName::parse("refs/remotes/r1/wip").unwrap();
    assert_eq!(parsed.remote_name, "r1");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn remote_branch_name_parse_combo_90() {
    let parsed = RemoteBranchName::parse("a_b/main").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "main");
    assert_eq!(parsed.display_name(), "a_b/main");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_90() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/main").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "main");
}

#[test]
fn remote_branch_name_parse_combo_91() {
    let parsed = RemoteBranchName::parse("a_b/master").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "master");
    assert_eq!(parsed.display_name(), "a_b/master");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_91() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/master").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "master");
}

#[test]
fn remote_branch_name_parse_combo_92() {
    let parsed = RemoteBranchName::parse("a_b/develop").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "develop");
    assert_eq!(parsed.display_name(), "a_b/develop");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_92() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/develop").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "develop");
}

#[test]
fn remote_branch_name_parse_combo_93() {
    let parsed = RemoteBranchName::parse("a_b/dev").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "dev");
    assert_eq!(parsed.display_name(), "a_b/dev");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_93() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/dev").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "dev");
}

#[test]
fn remote_branch_name_parse_combo_94() {
    let parsed = RemoteBranchName::parse("a_b/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "release/1.0");
    assert_eq!(parsed.display_name(), "a_b/release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_94() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/release/1.0").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "release/1.0");
}

#[test]
fn remote_branch_name_parse_combo_95() {
    let parsed = RemoteBranchName::parse("a_b/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "feature/x");
    assert_eq!(parsed.display_name(), "a_b/feature/x");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_95() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/feature/x").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "feature/x");
}

#[test]
fn remote_branch_name_parse_combo_96() {
    let parsed = RemoteBranchName::parse("a_b/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "bugfix/y");
    assert_eq!(parsed.display_name(), "a_b/bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_96() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/bugfix/y").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "bugfix/y");
}

#[test]
fn remote_branch_name_parse_combo_97() {
    let parsed = RemoteBranchName::parse("a_b/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "hotfix/z");
    assert_eq!(parsed.display_name(), "a_b/hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_97() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/hotfix/z").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "hotfix/z");
}

#[test]
fn remote_branch_name_parse_combo_98() {
    let parsed = RemoteBranchName::parse("a_b/v1").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "v1");
    assert_eq!(parsed.display_name(), "a_b/v1");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_98() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/v1").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "v1");
}

#[test]
fn remote_branch_name_parse_combo_99() {
    let parsed = RemoteBranchName::parse("a_b/wip").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "wip");
    assert_eq!(parsed.display_name(), "a_b/wip");
}

#[test]
fn remote_branch_name_parse_combo_prefixed_99() {
    let parsed = RemoteBranchName::parse("refs/remotes/a_b/wip").unwrap();
    assert_eq!(parsed.remote_name, "a_b");
    assert_eq!(parsed.branch_name, "wip");
}

#[test]
fn current_branch_label_single_repo_0() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("main")), "main");
}

#[test]
fn current_branch_label_multi_repo_0() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(true, Some("main")), "current branches");
}

#[test]
fn current_branch_label_single_repo_1() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("master")), "master");
}

#[test]
fn current_branch_label_multi_repo_1() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(true, Some("master")),
        "current branches"
    );
}

#[test]
fn current_branch_label_single_repo_2() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("dev")), "dev");
}

#[test]
fn current_branch_label_multi_repo_2() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(true, Some("dev")), "current branches");
}

#[test]
fn current_branch_label_single_repo_3() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("feature/x")), "feature/x");
}

#[test]
fn current_branch_label_multi_repo_3() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(true, Some("feature/x")),
        "current branches"
    );
}

#[test]
fn current_branch_label_single_repo_4() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(false, Some("release/1.0")),
        "release/1.0"
    );
}

#[test]
fn current_branch_label_multi_repo_4() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(true, Some("release/1.0")),
        "current branches"
    );
}

#[test]
fn current_branch_label_single_repo_5() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("hotfix/a")), "hotfix/a");
}

#[test]
fn current_branch_label_multi_repo_5() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(true, Some("hotfix/a")),
        "current branches"
    );
}

#[test]
fn current_branch_label_single_repo_6() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("bug-1")), "bug-1");
}

#[test]
fn current_branch_label_multi_repo_6() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(true, Some("bug-1")), "current branches");
}

#[test]
fn current_branch_label_single_repo_7() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("A")), "A");
}

#[test]
fn current_branch_label_multi_repo_7() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(true, Some("A")), "current branches");
}

#[test]
fn current_branch_label_single_repo_8() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("z")), "z");
}

#[test]
fn current_branch_label_multi_repo_8() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(true, Some("z")), "current branches");
}

#[test]
fn current_branch_label_single_repo_9() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(false, Some("very-long-branch-name-with-many-parts")),
        "very-long-branch-name-with-many-parts"
    );
}

#[test]
fn current_branch_label_multi_repo_9() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(
        target.branch_label(true, Some("very-long-branch-name-with-many-parts")),
        "current branches"
    );
}

#[test]
fn default_branch_target_roundtrip_0() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "origin/main");
    assert_eq!(target.branch_label(true, None), "origin/main");
}

#[test]
fn default_branch_target_roundtrip_1() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "master".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "master".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "origin/master");
    assert_eq!(target.branch_label(true, None), "origin/master");
}

#[test]
fn default_branch_target_roundtrip_2() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "develop".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "develop".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "origin/develop");
    assert_eq!(target.branch_label(true, None), "origin/develop");
}

#[test]
fn default_branch_target_roundtrip_3() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "release/1".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "release/1".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("other")),
        "origin/release/1"
    );
    assert_eq!(target.branch_label(true, None), "origin/release/1");
}

#[test]
fn default_branch_target_roundtrip_4() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "origin".to_string(),
        branch_name: "feature/x".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "feature/x".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("other")),
        "origin/feature/x"
    );
    assert_eq!(target.branch_label(true, None), "origin/feature/x");
}

#[test]
fn default_branch_target_roundtrip_5() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "upstream/main");
    assert_eq!(target.branch_label(true, None), "upstream/main");
}

#[test]
fn default_branch_target_roundtrip_6() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "master".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "master".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "upstream/master");
    assert_eq!(target.branch_label(true, None), "upstream/master");
}

#[test]
fn default_branch_target_roundtrip_7() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "develop".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "develop".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("other")),
        "upstream/develop"
    );
    assert_eq!(target.branch_label(true, None), "upstream/develop");
}

#[test]
fn default_branch_target_roundtrip_8() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "release/1".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "release/1".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("other")),
        "upstream/release/1"
    );
    assert_eq!(target.branch_label(true, None), "upstream/release/1");
}

#[test]
fn default_branch_target_roundtrip_9() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "upstream".to_string(),
        branch_name: "feature/x".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "feature/x".to_string()
        }
    );
    assert_eq!(
        target.branch_label(false, Some("other")),
        "upstream/feature/x"
    );
    assert_eq!(target.branch_label(true, None), "upstream/feature/x");
}

#[test]
fn default_branch_target_roundtrip_10() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "fork/main");
    assert_eq!(target.branch_label(true, None), "fork/main");
}

#[test]
fn default_branch_target_roundtrip_11() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "master".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "master".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "fork/master");
    assert_eq!(target.branch_label(true, None), "fork/master");
}

#[test]
fn default_branch_target_roundtrip_12() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "develop".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "develop".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "fork/develop");
    assert_eq!(target.branch_label(true, None), "fork/develop");
}

#[test]
fn default_branch_target_roundtrip_13() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "release/1".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "release/1".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "fork/release/1");
    assert_eq!(target.branch_label(true, None), "fork/release/1");
}

#[test]
fn default_branch_target_roundtrip_14() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "fork".to_string(),
        branch_name: "feature/x".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "feature/x".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "fork/feature/x");
    assert_eq!(target.branch_label(true, None), "fork/feature/x");
}

#[test]
fn default_branch_target_roundtrip_15() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "mine".to_string(),
        branch_name: "main".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "mine".to_string(),
            branch_name: "main".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "mine/main");
    assert_eq!(target.branch_label(true, None), "mine/main");
}

#[test]
fn default_branch_target_roundtrip_16() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "mine".to_string(),
        branch_name: "master".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "mine".to_string(),
            branch_name: "master".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "mine/master");
    assert_eq!(target.branch_label(true, None), "mine/master");
}

#[test]
fn default_branch_target_roundtrip_17() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "mine".to_string(),
        branch_name: "develop".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "mine".to_string(),
            branch_name: "develop".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "mine/develop");
    assert_eq!(target.branch_label(true, None), "mine/develop");
}

#[test]
fn default_branch_target_roundtrip_18() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "mine".to_string(),
        branch_name: "release/1".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "mine".to_string(),
            branch_name: "release/1".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "mine/release/1");
    assert_eq!(target.branch_label(true, None), "mine/release/1");
}

#[test]
fn default_branch_target_roundtrip_19() {
    let target = WorktreeCreateTarget::DefaultBranch(DefaultBranch::Remote(RemoteBranchName {
        remote_name: "mine".to_string(),
        branch_name: "feature/x".to_string(),
    }));
    assert_eq!(
        target.branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "mine".to_string(),
            branch_name: "feature/x".to_string()
        }
    );
    assert_eq!(target.branch_label(false, Some("other")), "mine/feature/x");
    assert_eq!(target.branch_label(true, None), "mine/feature/x");
}
