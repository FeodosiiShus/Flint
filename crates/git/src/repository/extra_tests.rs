#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3171 lines")
)]
use std::{
    collections::HashSet,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::anyhow;
use gpui::SharedString;

use super::*;

fn rp(path: &str) -> RepoPath {
    RepoPath::new(path).unwrap()
}

fn oid(hex: &str) -> Oid {
    hex.parse().unwrap()
}

fn ss(text: &str) -> SharedString {
    SharedString::from(text.to_string())
}

fn make_branch(
    ref_name: &str,
    is_head: bool,
    upstream: Option<Upstream>,
    commit: Option<CommitSummary>,
) -> Branch {
    Branch {
        slashed_remote: None,
        is_head,
        ref_name: ss(ref_name),
        upstream,
        most_recent_commit: commit,
    }
}

fn commit_summary(timestamp: i64) -> CommitSummary {
    CommitSummary {
        sha: ss("1111111111111111111111111111111111111111"),
        subject: ss("subject"),
        commit_timestamp: timestamp,
        author_name: ss("Author"),
        has_parent: true,
    }
}

fn tracked_status(ahead: u32, behind: u32) -> UpstreamTracking {
    UpstreamTracking::Tracked(UpstreamTrackingStatus { ahead, behind })
}

fn upstream_with(ref_name: &str, tracking: UpstreamTracking) -> Upstream {
    Upstream {
        slashed_remote: None,
        ref_name: ss(ref_name),
        tracking,
    }
}

fn text_filter(pattern: &str, regex: bool, match_case: bool) -> LogTextFilter {
    LogTextFilter {
        pattern: ss(pattern),
        regex,
        match_case,
    }
}

macro_rules! original_common_dir_cases {
    ($($name:ident: $path:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let expected = $expected;
                assert_eq!(
                    original_repo_path_from_common_dir(Path::new($path)),
                    expected
                );
            }
        )*
    };
}

original_common_dir_cases! {
    original_repo_standard_checkout: "/repo/.git" => Some(PathBuf::from("/repo")),
    original_repo_nested_checkout: "/home/user/projects/repo/.git" => Some(PathBuf::from("/home/user/projects/repo")),
    original_repo_relative_checkout: "relative/repo/.git" => Some(PathBuf::from("relative/repo")),
    original_repo_missing_leading_slash: "repo/.git" => Some(PathBuf::from("repo")),
    original_repo_rejects_non_git_suffix: "/repo/.gitt" => None,
    original_repo_rejects_git_subdirectory: "/repo/.git/objects" => None,
    original_repo_rejects_plain_git: "/repo/git" => None,
    original_repo_rejects_root: "/" => None,
    original_repo_rejects_empty: "" => None,
}

const CAT_COMMIT: &str = "tree 0000000000000000000000000000000000000000
parent 1111111111111111111111111111111111111111
author Alice Smith <alice@example.com> 100 +0000
committer Bob Jones <bob@example.com> 200 +0100

Subject line

Body line 1
Body line 2
";

#[test]
fn parse_cat_file_commit_populates_identity_and_body() {
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), CAT_COMMIT).unwrap();
    assert_eq!(data.sha, oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    assert_eq!(data.author_name.as_str(), "Alice Smith");
    assert_eq!(data.author_email.as_str(), "alice@example.com");
    assert_eq!(data.author_timestamp, 100);
    assert_eq!(data.commit_timestamp, 100);
    assert_eq!(data.committer_name.as_str(), "Bob Jones");
    assert_eq!(data.committer_email.as_str(), "bob@example.com");
    assert_eq!(data.committer_timestamp, 200);
    assert_eq!(data.subject.as_str(), "Subject line");
    assert_eq!(
        data.message.as_str(),
        "Subject line\n\nBody line 1\nBody line 2"
    );
}

#[test]
fn parse_cat_file_commit_collects_parents() {
    let content = "parent 1111111111111111111111111111111111111111\nparent 2222222222222222222222222222222222222222\n\nmessage";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    let parents: Vec<_> = data
        .parents
        .iter()
        .map(|parent| parent.to_string())
        .collect();
    assert_eq!(
        parents,
        [
            "1111111111111111111111111111111111111111",
            "2222222222222222222222222222222222222222",
        ]
    );
}

#[test]
fn parse_cat_file_commit_ignores_invalid_parent_oid() {
    let content = "parent not-an-oid\nparent 1111111111111111111111111111111111111111\n\nmessage";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.parents.len(), 1);
    assert_eq!(
        data.parents[0].to_string(),
        "1111111111111111111111111111111111111111"
    );
}

#[test]
fn parse_cat_file_commit_accepts_short_parent_oid() {
    let content = "parent abc1234\n\nmessage";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.parents.len(), 1);
    assert_eq!(data.parents[0].display_short(), "abc1234");
}

#[test]
fn parse_cat_file_commit_without_parents_has_no_parents() {
    let data = parse_cat_file_commit(
        oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        "author A <a@x> 1 +0000\n\nsubject",
    )
    .unwrap();
    assert!(data.parents.is_empty());
}

#[test]
fn parse_cat_file_commit_separates_commit_and_author_timestamps() {
    let content = "author A <a@x> 5 +0000\ncommitter B <b@x> 9 +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.commit_timestamp, 5);
    assert_eq!(data.author_timestamp, 5);
    assert_eq!(data.committer_timestamp, 9);
}

#[test]
fn parse_cat_file_commit_keeps_last_author_and_committer() {
    let content = "author First <one@x> 1 +0000\nauthor Second <two@x> 2 +0000\ncommitter Third <three@x> 3 +0000\ncommitter Fourth <four@x> 4 +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_name.as_str(), "Second");
    assert_eq!(data.author_email.as_str(), "two@x");
    assert_eq!(data.committer_name.as_str(), "Fourth");
    assert_eq!(data.committer_email.as_str(), "four@x");
}

#[test]
fn parse_cat_file_commit_ignores_invalid_author_timestamp() {
    let content = "author Alice <alice@example.com> not-a-number +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_name.as_str(), "Alice");
    assert_eq!(data.author_email.as_str(), "alice@example.com");
    assert_eq!(data.author_timestamp, 0);
}

#[test]
fn parse_cat_file_commit_accepts_negative_timestamp() {
    let content = "author Alice <alice@example.com> -123 +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_timestamp, -123);
}

#[test]
fn parse_cat_file_commit_without_blank_line_has_empty_body() {
    let data = parse_cat_file_commit(
        oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        "author Alice <alice@example.com> 1 +0000\ncommitter Bob <bob@example.com> 2 +0000",
    )
    .unwrap();
    assert_eq!(data.subject.as_str(), "");
    assert_eq!(data.message.as_str(), "");
    assert_eq!(data.author_name.as_str(), "Alice");
}

#[test]
fn parse_cat_file_commit_empty_content_defaults() {
    let data = parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), "").unwrap();
    assert!(data.parents.is_empty());
    assert_eq!(data.author_name.as_str(), "");
    assert_eq!(data.author_email.as_str(), "");
    assert_eq!(data.subject.as_str(), "");
    assert_eq!(data.message.as_str(), "");
    assert_eq!(data.author_timestamp, 0);
}

#[test]
fn parse_cat_file_commit_message_starts_on_first_body_line() {
    let data = parse_cat_file_commit(
        oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        "author A <a@x> 1 +0000\n\n  indented subject  \nnext",
    )
    .unwrap();
    assert_eq!(data.subject.as_str(), "  indented subject  ");
    assert_eq!(data.message.as_str(), "  indented subject  \nnext");
}

#[test]
fn parse_cat_file_commit_ignores_unknown_headers() {
    let content = "tree abc\nencoding UTF-8\nmergetag something\nauthor A <a@x> 1 +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_name.as_str(), "A");
    assert_eq!(data.subject.as_str(), "subject");
}

#[test]
fn parse_cat_file_commit_name_with_spaces_and_email() {
    let content = "author Mary Jane Watson <mj@example.com> 10 +0200\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_name.as_str(), "Mary Jane Watson");
    assert_eq!(data.author_email.as_str(), "mj@example.com");
}

#[test]
fn parse_cat_file_commit_handles_header_without_email() {
    let content = "author JustAName 10 +0000\n\nsubject";
    let data =
        parse_cat_file_commit(oid("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), content).unwrap();
    assert_eq!(data.author_name.as_str(), "");
    assert_eq!(data.author_email.as_str(), "");
    assert_eq!(data.author_timestamp, 10);
}

macro_rules! branch_name_cases {
    ($($name:ident: $ref_name:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let branch = make_branch($ref_name, false, None, None);
                assert_eq!(branch.name(), $expected);
            }
        )*
    };
}

branch_name_cases! {
    branch_name_strips_local_prefix: "refs/heads/main" => "main",
    branch_name_strips_remote_prefix: "refs/remotes/origin/main" => "origin/main",
    branch_name_keeps_tag_ref: "refs/tags/v1.0" => "refs/tags/v1.0",
    branch_name_keeps_plain_name: "main" => "main",
    branch_name_keeps_nested_local: "refs/heads/feature/nested" => "feature/nested",
    branch_name_keeps_nested_remote: "refs/remotes/upstream/feature/nested" => "upstream/feature/nested",
}

macro_rules! branch_remote_cases {
    ($($name:ident: $ref_name:expr => ($is_remote:expr, $remote_name:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let branch = make_branch($ref_name, false, None, None);
                assert_eq!(branch.is_remote(), $is_remote);
                assert_eq!(branch.remote_name(), $remote_name);
            }
        )*
    };
}

branch_remote_cases! {
    branch_remote_local_ref: "refs/heads/main" => (false, None),
    branch_remote_remote_ref: "refs/remotes/origin/main" => (true, Some("origin")),
    branch_remote_nested_remote_ref: "refs/remotes/upstream/feature/foo" => (true, Some("upstream")),
    branch_remote_remote_without_branch: "refs/remotes/origin" => (true, Some("origin")),
    branch_remote_tag_ref: "refs/tags/v1.0" => (false, None),
    branch_remote_plain_origin_name: "origin/main" => (false, None),
}

#[test]
fn branch_tracking_status_returns_none_without_upstream() {
    assert_eq!(
        make_branch("refs/heads/main", false, None, None).tracking_status(),
        None
    );
}

#[test]
fn branch_tracking_status_returns_none_for_gone_upstream() {
    let branch = make_branch(
        "refs/heads/main",
        false,
        Some(upstream_with(
            "refs/remotes/origin/main",
            UpstreamTracking::Gone,
        )),
        None,
    );
    assert_eq!(branch.tracking_status(), None);
}

#[test]
fn branch_tracking_status_returns_tracked_counts() {
    let branch = make_branch(
        "refs/heads/main",
        false,
        Some(upstream_with(
            "refs/remotes/origin/main",
            tracked_status(3, 2),
        )),
        None,
    );
    assert_eq!(
        branch.tracking_status(),
        Some(UpstreamTrackingStatus {
            ahead: 3,
            behind: 2
        })
    );
}

#[test]
fn branch_priority_key_orders_head_and_recent_commit() {
    let head = make_branch("refs/heads/main", true, None, Some(commit_summary(100)));
    let other = make_branch("refs/heads/feature", false, None, Some(commit_summary(200)));
    assert_eq!(head.priority_key(), (true, Some(100)));
    assert_eq!(other.priority_key(), (false, Some(200)));
    assert!(head.priority_key() > other.priority_key());
}

#[test]
fn branch_priority_key_without_commit_is_none_timestamp() {
    let branch = make_branch("refs/heads/main", true, None, None);
    assert_eq!(branch.priority_key(), (true, None));
}

macro_rules! upstream_name_cases {
    ($($name:ident: $ref_name:expr => ($is_remote:expr, $remote_name:expr, $stripped:expr, $branch_name:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let upstream = upstream_with($ref_name, tracked_status(0, 0));
                assert_eq!(upstream.is_remote(), $is_remote);
                assert_eq!(upstream.remote_name(), $remote_name);
                assert_eq!(upstream.stripped_ref_name(), $stripped);
                assert_eq!(upstream.branch_name(), $branch_name);
            }
        )*
    };
}

upstream_name_cases! {
    upstream_remote_main: "refs/remotes/origin/main" => (true, Some("origin"), Some("origin/main"), Some("main")),
    upstream_remote_nested: "refs/remotes/origin/feature/nested" => (true, Some("origin"), Some("origin/feature/nested"), Some("feature/nested")),
    upstream_remote_upstream: "refs/remotes/upstream/develop" => (true, Some("upstream"), Some("upstream/develop"), Some("develop")),
    upstream_remote_without_branch: "refs/remotes/origin" => (true, Some("origin"), Some("origin"), None),
    upstream_local_ref: "refs/heads/main" => (false, None, None, None),
    upstream_plain_ref: "origin/main" => (false, None, None, None),
    upstream_tag_ref: "refs/tags/v1" => (false, None, None, None),
}

#[test]
fn upstream_tracking_gone_reports_status_none() {
    let tracking = UpstreamTracking::Gone;
    assert!(tracking.is_gone());
    assert_eq!(tracking.status(), None);
}

#[test]
fn upstream_tracking_tracked_reports_status_some() {
    let tracking = UpstreamTracking::from(UpstreamTrackingStatus {
        ahead: 4,
        behind: 5,
    });
    assert!(!tracking.is_gone());
    assert_eq!(
        tracking.status(),
        Some(UpstreamTrackingStatus {
            ahead: 4,
            behind: 5
        })
    );
}

#[test]
fn create_worktree_target_existing_branch_name() {
    let target = CreateWorktreeTarget::ExistingBranch {
        branch_name: "feature".to_string(),
    };
    assert_eq!(target.branch_name(), Some("feature"));
}

#[test]
fn create_worktree_target_new_branch_name() {
    let target = CreateWorktreeTarget::NewBranch {
        branch_name: "feature".to_string(),
        base_sha: Some("abc".to_string()),
    };
    assert_eq!(target.branch_name(), Some("feature"));
}

#[test]
fn create_worktree_target_detached_has_no_branch_name() {
    let target = CreateWorktreeTarget::Detached { base_sha: None };
    assert_eq!(target.branch_name(), None);
}

fn worktree(path: &str, ref_name: Option<&str>, sha: &str, is_main: bool) -> Worktree {
    Worktree {
        path: PathBuf::from(path),
        ref_name: ref_name.map(ss),
        sha: ss(sha),
        is_main,
        is_bare: false,
    }
}

macro_rules! worktree_branch_name_cases {
    ($($name:ident: $ref_name:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let worktree = worktree("/repo", $ref_name, "abcdef1234567", false);
                assert_eq!(worktree.branch_name(), $expected);
            }
        )*
    };
}

worktree_branch_name_cases! {
    worktree_branch_local_ref: Some("refs/heads/main") => Some("main"),
    worktree_branch_remote_ref: Some("refs/remotes/origin/main") => Some("origin/main"),
    worktree_branch_plain_ref: Some("main") => Some("main"),
    worktree_branch_detached: None => None,
}

#[test]
fn worktree_display_name_prefers_branch() {
    let wt = worktree("/repo", Some("refs/heads/feature"), "abcdef1234567", false);
    assert_eq!(wt.display_name(), "feature");
}

#[test]
fn worktree_display_name_uses_short_sha_when_detached() {
    let wt = worktree("/repo", None, "abcdef1234567", false);
    assert_eq!(wt.display_name(), "abcdef1");
}

#[test]
fn worktree_display_name_handles_short_sha() {
    let wt = worktree("/repo", None, "abc", false);
    assert_eq!(wt.display_name(), "abc");
}

#[test]
fn worktree_display_name_handles_empty_sha() {
    let wt = worktree("/repo", None, "", false);
    assert_eq!(wt.display_name(), "");
}

#[test]
fn worktree_directory_name_main_always_main_worktree() {
    let wt = worktree("/repo", Some("refs/heads/main"), "abc", true);
    assert_eq!(wt.directory_name(Some(Path::new("/repo"))), "main worktree");
    assert_eq!(wt.directory_name(None), "main worktree");
}

#[test]
fn worktree_directory_name_uses_file_name() {
    let wt = worktree("/a/feature", Some("refs/heads/feature"), "abc", false);
    assert_eq!(wt.directory_name(None), "feature");
    assert_eq!(wt.directory_name(Some(Path::new("/b/feature"))), "a");
    assert_eq!(wt.directory_name(Some(Path::new("/b/other"))), "feature");
}

#[test]
fn worktree_directory_name_disambiguates_against_anchor_name() {
    let wt = worktree("/a/b/feature", Some("refs/heads/feature"), "abc", false);
    assert_eq!(wt.directory_name(Some(Path::new("/x/feature"))), "b");
}

#[test]
fn worktree_directory_name_uses_display_name_when_path_has_no_name() {
    let wt = worktree("/", Some("refs/heads/feature"), "abc", false);
    assert_eq!(wt.directory_name(None), "feature");
}

#[test]
fn parse_worktrees_empty_input_returns_empty() {
    assert!(parse_worktrees(b"", None).is_empty());
    assert!(parse_worktrees(b"\0\0", Some(Path::new("/repo"))).is_empty());
}

#[test]
fn parse_worktrees_parses_main_and_linked_worktrees() {
    let input = b"worktree /repo\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/main\0\0worktree /repo-feature\0HEAD 2222222222222222222222222222222222222222\0branch refs/heads/feature\0\0";
    let worktrees = parse_worktrees(input, Some(Path::new("/repo")));
    assert_eq!(worktrees.len(), 2);
    assert_eq!(worktrees[0].path, PathBuf::from("/repo"));
    assert_eq!(
        worktrees[0].sha.as_str(),
        "1111111111111111111111111111111111111111"
    );
    assert_eq!(worktrees[0].ref_name.as_deref(), Some("refs/heads/main"));
    assert!(worktrees[0].is_main);
    assert!(!worktrees[0].is_bare);
    assert_eq!(worktrees[1].path, PathBuf::from("/repo-feature"));
    assert_eq!(worktrees[1].ref_name.as_deref(), Some("refs/heads/feature"));
    assert!(!worktrees[1].is_main);
}

#[test]
fn parse_worktrees_without_main_path_marks_none_main() {
    let input =
        b"worktree /repo\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/main\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert!(!worktrees[0].is_main);
}

#[test]
fn parse_worktrees_detached_head_has_no_ref_name() {
    let input = b"worktree /repo\0HEAD 1111111111111111111111111111111111111111\0detached\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].ref_name, None);
}

#[test]
fn parse_worktrees_bare_flag_is_recorded() {
    let input = b"worktree /repo.git\0HEAD 1111111111111111111111111111111111111111\0bare\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert!(worktrees[0].is_bare);
}

#[test]
fn parse_worktrees_preserves_line_breaks_in_paths() {
    let input = b"worktree /repo\r\nname\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/main\0\0worktree /other\0HEAD 2222222222222222222222222222222222222222\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 2);
    assert_eq!(worktrees[0].ref_name.as_deref(), Some("refs/heads/main"));
    assert_eq!(worktrees[0].path, PathBuf::from("/repo\r\nname"));
    assert_eq!(worktrees[1].ref_name, None);
}

#[test]
fn parse_worktrees_skips_entries_missing_path_or_head() {
    let input = b"worktree /repo\0branch refs/heads/main\0\0HEAD 1111111111111111111111111111111111111111\0\0worktree /ok\0HEAD aabbccdd\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].path, PathBuf::from("/ok"));
    assert_eq!(worktrees[0].sha.as_str(), "aabbccdd");
}

#[test]
fn parse_worktrees_ignores_locked_and_prunable_lines() {
    let input = b"worktree /repo\0HEAD aabbccdd\0branch refs/heads/main\0locked reason\0prunable gitdir file points to non-existent location\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].branch_name(), Some("main"));
}

#[test]
fn parse_worktrees_preserves_paths_with_spaces() {
    let input = b"worktree /home/user/my repo\0HEAD aabbccdd\0branch refs/heads/main\0";
    let worktrees = parse_worktrees(input, Some(Path::new("/home/user/my repo")));
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].path, PathBuf::from("/home/user/my repo"));
    assert!(worktrees[0].is_main);
}

#[test]
fn parse_worktrees_preserves_trailing_spaces_in_paths() {
    let input = b"worktree /odd  \0HEAD aabbccdd\0branch refs/heads/main\0";
    let worktrees = parse_worktrees(input, None);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].path, PathBuf::from("/odd  "));
    assert_eq!(worktrees[0].sha.as_str(), "aabbccdd");
    assert_eq!(worktrees[0].ref_name.as_deref(), Some("refs/heads/main"));
}

const TAG_SHA_A: &str = "1111111111111111111111111111111111111111";
const TAG_SHA_B: &str = "2222222222222222222222222222222222222222";

#[test]
fn parse_remote_tag_target_lightweight_tag() {
    let output = format!("{TAG_SHA_A}\trefs/tags/v1.0\n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
    assert_eq!(target.commit, TAG_SHA_A);
}

#[test]
fn parse_remote_tag_target_annotated_tag_peels_commit() {
    let output = format!("{TAG_SHA_A}\trefs/tags/v1.0\n{TAG_SHA_B}\trefs/tags/v1.0^{{}}\n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
    assert_eq!(target.commit, TAG_SHA_B);
}

#[test]
fn parse_remote_tag_target_peeled_line_may_come_first() {
    let output = format!("{TAG_SHA_B}\trefs/tags/v1.0^{{}}\n{TAG_SHA_A}\trefs/tags/v1.0\n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
    assert_eq!(target.commit, TAG_SHA_B);
}

#[test]
fn parse_remote_tag_target_ignores_other_tags() {
    let output = format!("{TAG_SHA_A}\trefs/tags/v2.0\n{TAG_SHA_B}\trefs/tags/v2.0^{{}}\n");
    assert!(parse_remote_tag_target(&output, "v1.0").is_none());
}

#[test]
fn parse_remote_tag_target_missing_tag_returns_none() {
    assert!(parse_remote_tag_target("", "v1.0").is_none());
    assert!(parse_remote_tag_target("garbage line", "v1.0").is_none());
}

#[test]
fn parse_remote_tag_target_handles_tag_names_with_slashes() {
    let output = format!("{TAG_SHA_A}\trefs/tags/release/v1.0\n");
    let target = parse_remote_tag_target(&output, "release/v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
}

#[test]
fn parse_remote_tag_target_trims_trailing_whitespace() {
    let output = format!("{TAG_SHA_A}\trefs/tags/v1.0   \n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
}

#[test]
fn parse_remote_tag_target_ignores_malformed_lines() {
    let output = format!("no-tab-here\n{TAG_SHA_A} refs/tags/v1.0\n{TAG_SHA_A}\trefs/tags/v1.0\n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_A);
}

#[test]
fn parse_remote_tag_target_last_object_line_wins() {
    let output = format!("{TAG_SHA_A}\trefs/tags/v1.0\n{TAG_SHA_B}\trefs/tags/v1.0\n");
    let target = parse_remote_tag_target(&output, "v1.0").unwrap();
    assert_eq!(target.object, TAG_SHA_B);
    assert_eq!(target.commit, TAG_SHA_B);
}

#[test]
fn conflict_side_for_accepted_version_matrix() {
    assert_eq!(
        ConflictSide::for_accepted_version(false, false),
        ConflictSide::Ours
    );
    assert_eq!(
        ConflictSide::for_accepted_version(true, false),
        ConflictSide::Theirs
    );
    assert_eq!(
        ConflictSide::for_accepted_version(false, true),
        ConflictSide::Theirs
    );
    assert_eq!(
        ConflictSide::for_accepted_version(true, true),
        ConflictSide::Ours
    );
}

#[test]
fn conflict_side_has_side_checks_presence() {
    let presence = UnmergedStagePresence {
        base: true,
        ours: true,
        theirs: false,
    };
    assert!(presence.has_side(ConflictSide::Ours));
    assert!(!presence.has_side(ConflictSide::Theirs));
}

#[test]
fn conflicts_with_side_filters_and_preserves_order() {
    let entries = vec![
        (
            rp("a"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: false,
            },
        ),
        (
            rp("b"),
            UnmergedStagePresence {
                base: false,
                ours: false,
                theirs: true,
            },
        ),
        (
            rp("c"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: true,
            },
        ),
    ];
    assert_eq!(
        conflicts_with_side(&entries, ConflictSide::Ours),
        vec![rp("a"), rp("c")]
    );
    assert_eq!(
        conflicts_with_side(&entries, ConflictSide::Theirs),
        vec![rp("b"), rp("c")]
    );
}

#[test]
fn conflicts_with_side_empty_entries_is_empty() {
    assert!(conflicts_with_side(&[], ConflictSide::Ours).is_empty());
}

#[test]
fn split_conflicts_without_chosen_side_adds_all() {
    let entries = vec![
        (
            rp("a"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: false,
            },
        ),
        (
            rp("b"),
            UnmergedStagePresence {
                base: false,
                ours: false,
                theirs: true,
            },
        ),
    ];
    let (add, remove) = split_conflicts_for_resolution(&entries, None);
    assert_eq!(add, vec![rp("a"), rp("b")]);
    assert!(remove.is_empty());
}

#[test]
fn split_conflicts_with_chosen_ours_removes_missing_side() {
    let entries = vec![
        (
            rp("a"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: false,
            },
        ),
        (
            rp("b"),
            UnmergedStagePresence {
                base: false,
                ours: false,
                theirs: true,
            },
        ),
        (
            rp("c"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: true,
            },
        ),
    ];
    let (add, remove) = split_conflicts_for_resolution(&entries, Some(ConflictSide::Ours));
    assert_eq!(add, vec![rp("a"), rp("c")]);
    assert_eq!(remove, vec![rp("b")]);
}

#[test]
fn split_conflicts_with_chosen_theirs_removes_missing_side() {
    let entries = vec![
        (
            rp("a"),
            UnmergedStagePresence {
                base: false,
                ours: true,
                theirs: false,
            },
        ),
        (
            rp("b"),
            UnmergedStagePresence {
                base: false,
                ours: false,
                theirs: true,
            },
        ),
    ];
    let (add, remove) = split_conflicts_for_resolution(&entries, Some(ConflictSide::Theirs));
    assert_eq!(add, vec![rp("b")]);
    assert_eq!(remove, vec![rp("a")]);
}

#[test]
fn split_conflicts_empty_entries_is_empty() {
    let (add, remove) = split_conflicts_for_resolution(&[], Some(ConflictSide::Ours));
    assert!(add.is_empty());
    assert!(remove.is_empty());
}

macro_rules! classify_cases {
    ($($name:ident: $stderr:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(classify_git_failure($stderr), $expected);
            }
        )*
    };
}

classify_cases! {
    classify_local_changes_checkout: "error: Your local changes to the following files would be overwritten by checkout:\n\tsrc/a.rs\nPlease commit your changes or stash them before you switch branches." => GitFailureKind::LocalChangesWouldBeOverwritten { files: vec!["src/a.rs".to_string()] },
    classify_local_changes_merge_lists_multiple: "error: Your local changes to the following files would be overwritten by merge:\n\tone.txt\n\ttwo.txt\nAborting" => GitFailureKind::LocalChangesWouldBeOverwritten { files: vec!["one.txt".to_string(), "two.txt".to_string()] },
    classify_local_changes_marker_without_files: "error: Your local changes to the following files would be overwritten by checkout:" => GitFailureKind::LocalChangesWouldBeOverwritten { files: vec![] },
    classify_untracked_checkout: "error: The following untracked working tree files would be overwritten by checkout:\n\tnew.txt\nPlease move or remove them before you switch branches." => GitFailureKind::UntrackedFilesWouldBeOverwritten { files: vec!["new.txt".to_string()] },
    classify_untracked_merge: "error: The following untracked working tree files would be overwritten by merge:\n\tnew.txt\n\tdir/other.txt" => GitFailureKind::UntrackedFilesWouldBeOverwritten { files: vec!["new.txt".to_string(), "dir/other.txt".to_string()] },
    classify_unmerged_resolve_index: "error: you need to resolve your current index first" => GitFailureKind::UnmergedFiles,
    classify_unmerged_needs_merge: "error: file.txt needs merge" => GitFailureKind::UnmergedFiles,
    classify_unmerged_files_marker: "error: Merging is not possible because you have unmerged files." => GitFailureKind::UnmergedFiles,
    classify_unmerged_is_unmerged: "fatal: path.txt is unmerged" => GitFailureKind::UnmergedFiles,
    classify_branch_not_fully_merged: "error: The branch 'feature' is not fully merged.\nIf you are sure you want to delete it, run 'git branch -D feature'." => GitFailureKind::BranchNotFullyMerged,
    classify_branch_not_fully_merged_case_insensitive: "error: branch is NOT FULLY MERGED" => GitFailureKind::BranchNotFullyMerged,
    classify_worktree_checked_out_at: "fatal: 'feature' is already checked out at '/tmp/worktree'" => GitFailureKind::BranchCheckedOutInWorktree { path: "/tmp/worktree".to_string() },
    classify_worktree_used_by_worktree: "fatal: 'feature' is used by worktree at '/tmp/other'" => GitFailureKind::BranchCheckedOutInWorktree { path: "/tmp/other".to_string() },
    classify_revision_invalid_reference: "fatal: invalid reference: missing" => GitFailureKind::RevisionNotFound,
    classify_revision_did_not_match_any: "fatal: pathspec 'file' did not match any files" => GitFailureKind::RevisionNotFound,
    classify_revision_not_a_valid: "fatal: 'foo' is not a valid ref" => GitFailureKind::RevisionNotFound,
    classify_revision_unknown_revision: "fatal: ambiguous argument 'x': unknown revision" => GitFailureKind::RevisionNotFound,
    classify_revision_not_commit_branch: "fatal: 'x' is not a commit and a branch 'x' cannot be created" => GitFailureKind::RevisionNotFound,
    classify_revision_bad_revision: "fatal: bad revision 'HEAD~1'" => GitFailureKind::RevisionNotFound,
    classify_revision_failed_resolve: "fatal: failed to resolve 'origin/main'" => GitFailureKind::RevisionNotFound,
    classify_revision_not_something_merge: "fatal: 'x' - not something we can merge" => GitFailureKind::RevisionNotFound,
    classify_revision_invalid_upstream: "fatal: invalid upstream 'origin/missing'" => GitFailureKind::RevisionNotFound,
    classify_invalid_branch_name_is_other: "fatal: 'bad name' is not a valid branch name" => GitFailureKind::Other,
    classify_invalid_branch_name_does_not_hide_revision: "fatal: 'x' is not a valid branch name: invalid reference" => GitFailureKind::RevisionNotFound,
    classify_unrelated_error_is_other: "fatal: unable to access repository" => GitFailureKind::Other,
    classify_empty_stderr_is_other: "" => GitFailureKind::Other,
}

#[test]
fn classify_prioritizes_untracked_files_over_local_changes() {
    let stderr = "error: Your local changes to the following files would be overwritten by checkout:\n\tl.txt\nerror: The following untracked working tree files would be overwritten by checkout:\n\tu.txt";
    assert_eq!(
        classify_git_failure(stderr),
        GitFailureKind::UntrackedFilesWouldBeOverwritten {
            files: vec!["u.txt".to_string()]
        }
    );
}

#[test]
fn classify_prioritizes_unmerged_over_branch_not_merged() {
    let stderr = "file is unmerged and branch is not fully merged";
    assert_eq!(classify_git_failure(stderr), GitFailureKind::UnmergedFiles);
}

#[test]
fn classify_worktree_path_requires_closing_quote() {
    assert_eq!(
        classify_git_failure("fatal: 'feature' is already checked out at '/tmp/worktree"),
        GitFailureKind::Other
    );
}

#[test]
fn mentions_any_detects_any_marker() {
    assert!(mentions_any("abc def", &["def", "xyz"]));
    assert!(!mentions_any("abc def", &["ghi", "xyz"]));
    assert!(!mentions_any("", &["x"]));
    assert!(!mentions_any("x", &[]));
}

#[test]
fn mentions_any_empty_marker_matches() {
    assert!(mentions_any("anything", &[""]));
}

#[test]
fn files_listed_after_marker_returns_none_without_marker() {
    assert_eq!(
        files_listed_after_marker("no marker here", &["MARKER"]),
        None
    );
}

#[test]
fn files_listed_after_marker_returns_empty_when_no_tab_lines() {
    assert_eq!(
        files_listed_after_marker("before\nMARKER info\nnothing", &["MARKER"]),
        Some(Vec::new())
    );
}

#[test]
fn files_listed_after_marker_stops_at_first_non_tab_line() {
    let stderr = "MARKER:\n\tone\n\ttwo\nplain\n\tthree\n";
    assert_eq!(
        files_listed_after_marker(stderr, &["MARKER"]),
        Some(vec!["one".to_string(), "two".to_string()])
    );
}

#[test]
fn files_listed_after_marker_preserves_spaces_in_filenames() {
    let stderr = "MARKER:\n\tdir/a file.txt\n";
    assert_eq!(
        files_listed_after_marker(stderr, &["MARKER"]),
        Some(vec!["dir/a file.txt".to_string()])
    );
}

#[test]
fn checked_out_worktree_path_extracts_from_checked_out_marker() {
    assert_eq!(
        checked_out_worktree_path("fatal: 'x' is already checked out at '/a/b'"),
        Some("/a/b".to_string())
    );
}

#[test]
fn checked_out_worktree_path_extracts_from_used_by_marker() {
    assert_eq!(
        checked_out_worktree_path("fatal: 'x' is used by worktree at '/c/d'"),
        Some("/c/d".to_string())
    );
}

#[test]
fn checked_out_worktree_path_returns_none_without_marker() {
    assert_eq!(checked_out_worktree_path("fatal: something else"), None);
}

#[test]
fn checked_out_worktree_path_returns_none_without_closing_quote() {
    assert_eq!(
        checked_out_worktree_path("fatal: 'x' is already checked out at '/a/b"),
        None
    );
}

#[test]
fn into_git_failure_wraps_other_errors_with_classified_kind() {
    let error = into_git_failure(anyhow!("fatal: bad revision 'x'"));
    let failure = error.downcast_ref::<GitFailure>().unwrap();
    assert_eq!(failure.kind, GitFailureKind::RevisionNotFound);
    assert_eq!(failure.message, "fatal: bad revision 'x'");
}

#[test]
fn into_git_failure_preserves_existing_git_failure() {
    let original = GitFailure {
        kind: GitFailureKind::Other,
        message: "custom".to_string(),
    };
    let error = into_git_failure(anyhow::Error::new(original));
    let failure = error.downcast_ref::<GitFailure>().unwrap();
    assert_eq!(failure.kind, GitFailureKind::Other);
    assert_eq!(failure.message, "custom");
}

#[test]
fn revision_not_found_constructs_git_failure() {
    let error = revision_not_found("missing".to_string());
    let failure = error.downcast_ref::<GitFailure>().unwrap();
    assert_eq!(failure.kind, GitFailureKind::RevisionNotFound);
    assert_eq!(failure.message, "missing");
}

macro_rules! missing_revision_cases {
    ($($name:ident: $message:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_missing_revision_error($message), $expected);
            }
        )*
    };
}

missing_revision_cases! {
    missing_revision_ambiguous_argument: "fatal: ambiguous argument 'foo'" => true,
    missing_revision_ambiguous_argument_uppercase: "FATAL: AMBIGUOUS ARGUMENT 'foo'" => true,
    missing_revision_path_exists_on_disk: "fatal: path 'a.rs' exists on disk, but not in 'HEAD'" => true,
    missing_revision_path_exists_on_disk_uppercase: "FATAL: PATH 'a.rs' EXISTS ON DISK, BUT NOT IN 'HEAD'" => true,
    missing_revision_in_index: "fatal: path 'a.rs' is in the index, but not at stage 2" => true,
    missing_revision_bad_revision: "fatal: bad revision 'HEAD~9'" => true,
    missing_revision_not_valid_object_name: "fatal: not a valid object name abc" => true,
    missing_revision_cannot_read_object: "error: cannot read object abc" => true,
    missing_revision_leading_whitespace: "  Fatal: ambiguous argument 'x'" => true,
    missing_revision_unrelated_error: "fatal: could not read from remote repository" => false,
    missing_revision_path_missing_remainder: "fatal: path 'a.rs' exists on disk" => false,
    missing_revision_stage_without_index: "path 'a.rs' is in the index" => false,
}

macro_rules! revision_option_cases {
    ($($name:ident: $revision:expr => $valid:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(ensure_revision_is_not_an_option($revision).is_ok(), $valid);
            }
        )*
    };
}

revision_option_cases! {
    revision_option_plain_head: "HEAD" => true,
    revision_option_empty: "" => true,
    revision_option_space_prefix: " -x" => true,
    revision_option_branch_name: "feature/foo" => true,
    revision_option_dash_prefix: "-x" => false,
    revision_option_double_dash: "--" => false,
    revision_option_single_dash: "-" => false,
    revision_option_double_dash_long: "--upload-pack=evil" => false,
}

#[test]
fn chunk_pathspecs_empty_returns_empty() {
    assert!(chunk_pathspecs(&[]).is_empty());
}

#[test]
fn chunk_pathspecs_small_list_is_single_chunk() {
    let paths = vec![rp("a.rs"), rp("b.rs"), rp("dir/c.rs")];
    let chunks = chunk_pathspecs(&paths);
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0], paths.as_slice());
}

#[test]
fn chunk_pathspecs_splits_when_next_path_exceeds_limit() {
    let first = rp(&"a".repeat(MAX_PATHSPEC_ARGUMENT_BYTES - 2));
    let second = rp("bb");
    let paths = vec![first.clone(), second.clone()];
    let chunks = chunk_pathspecs(&paths);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0], &[first][..]);
    assert_eq!(chunks[1], &[second][..]);
}

#[test]
fn chunk_pathspecs_keeps_exact_limit_together() {
    let first = rp(&"a".repeat(MAX_PATHSPEC_ARGUMENT_BYTES - 3));
    let second = rp("b");
    let paths = vec![first, second];
    let chunks = chunk_pathspecs(&paths);
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].len(), 2);
}

#[test]
fn chunk_pathspecs_oversized_first_path_stays_in_own_chunk() {
    let huge = rp(&"x".repeat(MAX_PATHSPEC_ARGUMENT_BYTES + 100));
    let next = rp("y");
    let paths = vec![huge, next];
    let chunks = chunk_pathspecs(&paths);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].len(), 1);
    assert_eq!(chunks[1].len(), 1);
}

macro_rules! git_version_valid_cases {
    ($($name:ident: $output:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let expected: (u32, u32) = $expected;
                assert_eq!(parse_git_version($output).unwrap(), expected);
            }
        )*
    };
}

git_version_valid_cases! {
    git_version_simple: "git version 2.34.1" => (2, 34),
    git_version_apple_suffix: "git version 2.39.5 (Apple Git-154)" => (2, 39),
    git_version_two_components: "git version 2.34" => (2, 34),
    git_version_more_components: "git version 10.20.30.40" => (10, 20),
    git_version_rc_suffix: "git version 2.3-rc1" => (2, 3),
    git_version_windows_suffix: "git version 2.45.1.windows.1" => (2, 45),
    git_version_leading_newline: "\ngit version 3.0.1" => (3, 0),
    git_version_trailing_newline: "git version 4.5\n" => (4, 5),
}

macro_rules! git_version_invalid_cases {
    ($($name:ident: $output:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(parse_git_version($output).is_err());
            }
        )*
    };
}

git_version_invalid_cases! {
    git_version_rejects_empty: "",
    git_version_rejects_wrong_prefix: "version 2.34.1",
    git_version_rejects_missing_major: "git version",
    git_version_rejects_invalid_major: "git version abc.def",
    git_version_rejects_missing_minor: "git version 2",
    git_version_rejects_invalid_minor: "git version 2.abc",
    git_version_rejects_non_git_line: "2.34.1",
}

macro_rules! binary_cases {
    ($($name:ident: $content:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_binary_content($content), $expected);
            }
        )*
    };
}

binary_cases! {
    binary_empty_is_text: b"" => false,
    binary_plain_text: b"hello world\n" => false,
    binary_nul_at_start: b"\x00hello" => true,
    binary_nul_in_middle: b"hello\x00world" => true,
    binary_control_chars_without_nul: b"\x01\x02\x03" => false,
    binary_newlines_and_tabs: b"line1\n\tline2\r\n" => false,
}

#[test]
fn is_binary_content_checks_only_first_8000_bytes() {
    let mut content = vec![b'a'; 8000];
    content.push(0);
    assert!(!is_binary_content(&content));
    content[7999] = 0;
    assert!(is_binary_content(&content));
}

#[test]
fn author_identity_formats_name_and_email() {
    assert_eq!(
        author_identity("Alice", "alice@example.com"),
        "Alice <alice@example.com>"
    );
}

#[test]
fn author_identity_uses_email_when_name_empty() {
    assert_eq!(
        author_identity("", "alice@example.com"),
        "alice@example.com"
    );
}

#[test]
fn author_identity_uses_name_when_email_empty() {
    assert_eq!(author_identity("Alice", ""), "Alice");
}

#[test]
fn author_identity_both_empty_is_empty() {
    assert_eq!(author_identity("", ""), "");
}

#[test]
fn author_identity_preserves_unicode() {
    assert_eq!(
        author_identity("Ålice", "ålice@example.com"),
        "Ålice <ålice@example.com>"
    );
}

#[test]
fn author_identity_does_not_trim_whitespace() {
    assert_eq!(author_identity(" Alice ", " a@b "), " Alice  < a@b >");
}

#[test]
fn git_user_identity_uses_author_identity() {
    let user = GitUser {
        name: ss("Alice"),
        email: ss("a@b.c"),
    };
    assert_eq!(user.identity(), "Alice <a@b.c>");
}

#[test]
fn git_user_identity_with_empty_email() {
    let user = GitUser {
        name: ss("Alice"),
        email: ss(""),
    };
    assert_eq!(user.identity(), "Alice");
}

#[test]
fn log_order_as_arg_values() {
    assert_eq!(LogOrder::DateOrder.as_arg(), "--date-order");
    assert_eq!(LogOrder::TopoOrder.as_arg(), "--topo-order");
    assert_eq!(LogOrder::AuthorDateOrder.as_arg(), "--author-date-order");
    assert_eq!(LogOrder::ReverseChronological.as_arg(), "--reverse");
}

#[test]
fn fetch_options_all_round_trips() {
    assert_eq!(FetchOptions::All.to_proto(), None);
    assert_eq!(
        FetchOptions::from_proto(None, false, None),
        FetchOptions::All
    );
    assert_eq!(FetchOptions::All.name().as_str(), "Fetch all remotes");
    assert_eq!(FetchOptions::All.to_string(), "--all");
}

#[test]
fn fetch_options_unshallow_round_trips() {
    assert_eq!(FetchOptions::Unshallow.to_proto(), None);
    assert_eq!(
        FetchOptions::from_proto(None, true, None),
        FetchOptions::Unshallow
    );
    assert_eq!(
        FetchOptions::from_proto(Some("origin".to_string()), true, None),
        FetchOptions::Unshallow
    );
    assert_eq!(
        FetchOptions::Unshallow.name().as_str(),
        "Fetch missing history"
    );
    assert_eq!(FetchOptions::Unshallow.to_string(), "--unshallow");
}

#[test]
fn fetch_options_remote_round_trips() {
    let remote = FetchOptions::Remote(Remote { name: ss("origin") });
    assert_eq!(remote.to_proto(), Some("origin".to_string()));
    assert_eq!(
        FetchOptions::from_proto(Some("origin".to_string()), false, None),
        remote
    );
    assert_eq!(remote.name().as_str(), "origin");
    assert_eq!(remote.to_string(), "origin");
}

#[test]
fn fetch_options_remote_differs_from_all_and_unshallow() {
    let remote = FetchOptions::Remote(Remote { name: ss("all") });
    assert_ne!(remote, FetchOptions::All);
    assert_ne!(remote, FetchOptions::Unshallow);
}

macro_rules! hash_prefix_cases {
    ($($name:ident: ($pattern:expr, $regex:expr, $match_case:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let filter = text_filter($pattern, $regex, $match_case);
                let expected: Vec<&str> = $expected;
                assert_eq!(filter.hash_prefixes(), expected);
            }
        )*
    };
}

hash_prefix_cases! {
    hash_prefix_single_seven: ("abc1234", false, false) => vec!["abc1234"],
    hash_prefix_two_words: ("abc1234 def5678", false, false) => vec!["abc1234", "def5678"],
    hash_prefix_comma_and_semicolon: ("abc1234,def5678; 0123456789ab", false, false) => vec!["abc1234", "def5678", "0123456789ab"],
    hash_prefix_tabs_and_newlines: ("abc1234\tdef5678\n0123456789ab", false, false) => vec!["abc1234", "def5678", "0123456789ab"],
    hash_prefix_uppercase: ("ABCDEF0", false, false) => vec!["ABCDEF0"],
    hash_prefix_forty: ("0123456789abcdef0123456789abcdef01234567", false, false) => vec!["0123456789abcdef0123456789abcdef01234567"],
    hash_prefix_sixty_four: ("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", false, false) => vec!["0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"],
    hash_prefix_too_short: ("abc123", false, false) => Vec::<&str>::new(),
    hash_prefix_too_long: ("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0", false, false) => Vec::<&str>::new(),
    hash_prefix_non_hex_word: ("abc1234 xyz1234", false, false) => Vec::<&str>::new(),
    hash_prefix_empty: ("", false, false) => Vec::<&str>::new(),
    hash_prefix_only_separators: (" , ; \t\n", false, false) => Vec::<&str>::new(),
    hash_prefix_regex_flag_irrelevant: ("abc1234", true, false) => vec!["abc1234"],
}

macro_rules! regex_detection_cases {
    ($($name:ident: ($pattern:expr, $regex:expr, $match_case:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(text_filter($pattern, $regex, $match_case).is_regex(), $expected);
            }
        )*
    };
}

regex_detection_cases! {
    regex_detection_disabled_flag: ("a+b", false, false) => false,
    regex_detection_plain_pattern: ("abc", true, false) => false,
    regex_detection_special_pattern: ("a+b", true, false) => true,
    regex_detection_character_class: ("[abc]", true, true) => true,
    regex_detection_invalid_pattern: ("(", true, false) => false,
    regex_detection_invalid_escape: ("\\", true, false) => false,
    regex_detection_dot: (".", true, false) => true,
    regex_detection_anchors: ("^abc$", true, false) => true,
}

macro_rules! text_match_cases {
    ($($name:ident: ($pattern:expr, $regex:expr, $match_case:expr, $message:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    text_filter($pattern, $regex, $match_case).matches($message),
                    $expected
                );
            }
        )*
    };
}

text_match_cases! {
    text_match_plain_sensitive_match: ("Fix", false, true, "Fix bug") => true,
    text_match_plain_sensitive_mismatch: ("Fix", false, true, "fix bug") => false,
    text_match_plain_insensitive_match: ("Fix", false, false, "fix bug") => true,
    text_match_plain_insensitive_upper: ("fix", false, false, "FIX BUG") => true,
    text_match_plain_empty_pattern: ("", false, false, "anything") => true,
    text_match_plain_substring: ("fix", false, false, "prefix fixture suffix") => true,
    text_match_regex_digits_insensitive: ("fix [0-9]+", true, false, "FIX 42") => true,
    text_match_regex_digits_sensitive_mismatch: ("Fix [0-9]+", true, true, "fix 42") => false,
    text_match_regex_invalid_falls_back_to_substring: ("(", true, true, "value (x)") => true,
    text_match_regex_without_special_is_substring: ("abc", true, true, "xabcx") => true,
}

macro_rules! matching_ranges_cases {
    ($($name:ident: ($pattern:expr, $regex:expr, $match_case:expr, $message:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let ranges = text_filter($pattern, $regex, $match_case).matching_ranges($message);
                let expected: Vec<std::ops::Range<usize>> = $expected;
                assert_eq!(ranges, expected);
            }
        )*
    };
}

matching_ranges_cases! {
    matching_ranges_empty_pattern: ("", false, false, "abc") => vec![],
    matching_ranges_single_sensitive: ("ab", false, true, "xxabxx") => vec![2..4],
    matching_ranges_repeated_sensitive: ("ab", false, true, "abxxab") => vec![0..2, 4..6],
    matching_ranges_case_insensitive: ("abc", false, false, "abcABC") => vec![0..3, 3..6],
    matching_ranges_case_insensitive_mixed: ("Fix", false, false, "prefix FIX fix") => vec![3..6, 7..10, 11..14],
    matching_ranges_unicode_case_insensitive: ("é", false, false, "xéÉx") => vec![1..3, 3..5],
    matching_ranges_sensitive_case_difference: ("ab", false, true, "ABab") => vec![2..4],
    matching_ranges_regex_digits: ("[0-9]+", true, false, "a12b345") => vec![1..3, 4..7],
    matching_ranges_regex_alternation: ("foo|bar", true, true, "bar foo") => vec![0..3, 4..7],
    matching_ranges_regex_empty_matches_filtered: ("a*", true, false, "bbb") => vec![],
    matching_ranges_non_matching: ("xyz", false, false, "abc") => vec![],
    matching_ranges_unicode_regex: ("é+", true, false, "aééé") => vec![1..7],
}

#[test]
fn log_filter_text_filter_ignores_missing_and_blank_patterns() {
    let mut filter = LogFilter::default();
    assert!(filter.text_filter().is_none());
    filter.text = Some(text_filter("   ", false, false));
    assert!(filter.text_filter().is_none());
    filter.text = Some(text_filter("abc", false, false));
    assert!(filter.text_filter().is_some());
}

#[test]
fn log_filter_has_commit_conditions() {
    let mut filter = LogFilter::default();
    assert!(!filter.has_commit_conditions());
    filter.authors = vec![ss("Alice")];
    assert!(filter.has_commit_conditions());
    let mut filter = LogFilter {
        authors: vec![ss("Alice")],
        ..Default::default()
    };
    filter.authors.clear();
    filter.after = Some(10);
    assert!(filter.has_commit_conditions());
    filter.after = None;
    filter.before = Some(20);
    assert!(filter.has_commit_conditions());
    filter.before = None;
    filter.text = Some(text_filter("   ", false, false));
    assert!(!filter.has_commit_conditions());
    filter.text = Some(text_filter("x", false, false));
    assert!(filter.has_commit_conditions());
}

#[test]
fn log_filter_matches_nothing_behavior() {
    let mut filter = LogFilter::default();
    assert!(!filter.matches_nothing());
    filter.revisions = vec![ss("main")];
    assert!(!filter.matches_nothing());
    filter.revisions = vec![ss("-bad"), ss("")];
    assert!(filter.matches_nothing());
    filter.revisions = vec![ss("-bad"), ss("main")];
    assert!(!filter.matches_nothing());
}

macro_rules! author_match_cases {
    ($($name:ident: ($authors:expr, $match_case:expr, $author_name:expr, $author_email:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let mut filter = LogFilter::default();
                filter.authors = $authors;
                filter.text = $match_case;
                assert_eq!(filter.author_matches($author_name, $author_email), $expected);
            }
        )*
    };
}

author_match_cases! {
    author_match_no_authors_accepts: (vec![], None, "Alice", "a@x") => true,
    author_match_exact_identity: (vec![ss("Alice <a@x>")], None, "Alice", "a@x") => true,
    author_match_case_insensitive_default: (vec![ss("alice <A@X>")], None, "Alice", "a@x") => true,
    author_match_case_sensitive_with_text: (vec![ss("alice <a@x>")], Some(text_filter("fix", false, true)), "Alice", "a@x") => false,
    author_match_case_sensitive_exact: (vec![ss("Alice <a@x>")], Some(text_filter("fix", false, true)), "Alice", "a@x") => true,
    author_match_multiple_authors: (vec![ss("Bob <b@x>"), ss("Alice <a@x>")], None, "Alice", "a@x") => true,
    author_match_name_only_identity: (vec![ss("Alice")], None, "Alice", "") => true,
    author_match_email_only_identity: (vec![ss("a@x")], None, "", "a@x") => true,
    author_match_missing_email_mismatch: (vec![ss("Alice <a@x>")], None, "Alice", "") => false,
    author_match_whitespace_mismatch: (vec![ss(" Alice <a@x>")], None, "Alice", "a@x") => false,
}

macro_rules! date_match_cases {
    ($($name:ident: ($after:expr, $before:expr, $timestamp:expr) => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let filter = LogFilter {
                    after: $after,
                    before: $before,
                    ..Default::default()
                };
                assert_eq!(filter.date_matches($timestamp), $expected);
            }
        )*
    };
}

date_match_cases! {
    date_match_no_bounds: (None, None, 100) => true,
    date_match_after_equal: (Some(100), None, 100) => true,
    date_match_after_greater: (Some(100), None, 101) => true,
    date_match_after_less: (Some(100), None, 99) => false,
    date_match_before_equal: (None, Some(100), 100) => true,
    date_match_before_less: (None, Some(100), 99) => true,
    date_match_before_greater: (None, Some(100), 101) => false,
    date_match_within_bounds: (Some(10), Some(20), 15) => true,
    date_match_outside_bounds: (Some(10), Some(20), 25) => false,
    date_match_negative_timestamp: (Some(-100), Some(0), -50) => true,
}

#[test]
fn log_filter_condition_args_default_is_empty() {
    assert!(LogFilter::default().condition_args().is_empty());
}

#[test]
fn log_filter_condition_args_after_and_before_only() {
    let filter = LogFilter {
        after: Some(100),
        before: Some(200),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec!["--after=@100", "--before=@200"]
    );
}

#[test]
fn log_filter_condition_args_plain_text_uses_fixed_strings() {
    let filter = LogFilter {
        text: Some(text_filter("fix", false, false)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec!["--grep=fix", "--fixed-strings", "--regexp-ignore-case"]
    );
}

#[test]
fn log_filter_condition_args_case_sensitive_omits_ignore_case() {
    let filter = LogFilter {
        text: Some(text_filter("fix", false, true)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec!["--grep=fix", "--fixed-strings"]
    );
}

#[test]
fn log_filter_condition_args_regex_uses_extended_regexp() {
    let filter = LogFilter {
        text: Some(text_filter("fix.*", true, false)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec!["--grep=fix.*", "--extended-regexp", "--regexp-ignore-case"]
    );
}

#[test]
fn log_filter_condition_args_regex_flag_without_special_is_fixed() {
    let filter = LogFilter {
        text: Some(text_filter("fix", true, false)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec!["--grep=fix", "--fixed-strings", "--regexp-ignore-case"]
    );
}

#[test]
fn log_filter_condition_args_authors_only_uses_anchored_regexp() {
    let filter = LogFilter {
        authors: vec![ss("Alice <a@x>")],
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec![
            "--extended-regexp",
            "--regexp-ignore-case",
            "--author=^Alice <a@x>$",
            "--no-use-mailmap",
        ]
    );
}

#[test]
fn log_filter_condition_args_authors_with_fixed_text_escape_backslashes() {
    let filter = LogFilter {
        authors: vec![ss("A\\B")],
        text: Some(text_filter("fix", false, false)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec![
            "--grep=fix",
            "--fixed-strings",
            "--regexp-ignore-case",
            "--author=A\\\\B",
            "--no-use-mailmap",
        ]
    );
}

#[test]
fn log_filter_condition_args_multiple_authors_join_with_pipe() {
    let filter = LogFilter {
        authors: vec![ss("A"), ss("B")],
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec![
            "--extended-regexp",
            "--regexp-ignore-case",
            "--author=^A$|^B$",
            "--no-use-mailmap",
        ]
    );
}

#[test]
fn log_filter_condition_args_match_case_true_authors_no_ignore_case() {
    let filter = LogFilter {
        authors: vec![ss("A")],
        text: Some(text_filter("x", false, true)),
        ..Default::default()
    };
    assert_eq!(
        filter.condition_args(),
        vec![
            "--grep=x",
            "--fixed-strings",
            "--author=A",
            "--no-use-mailmap",
        ]
    );
}

#[test]
fn log_filter_revision_args_defaults_to_all_revisions() {
    let filter = LogFilter::default();
    let args = filter.revision_args();
    assert_eq!(
        args,
        vec![
            "--ignore-missing",
            "--branches",
            "--remotes",
            "--tags",
            "HEAD"
        ]
    );
}

#[test]
fn log_filter_revision_args_uses_valid_revisions_only() {
    let filter = LogFilter {
        revisions: vec![ss("main"), ss(""), ss("-bad"), ss("origin/dev")],
        ..Default::default()
    };
    assert_eq!(
        filter.revision_args(),
        vec!["--ignore-missing", "main", "origin/dev"]
    );
}

#[test]
fn log_filter_revision_args_all_invalid_keeps_ignore_missing() {
    let filter = LogFilter {
        revisions: vec![ss(""), ss("-flag")],
        ..Default::default()
    };
    assert_eq!(filter.revision_args(), vec!["--ignore-missing"]);
}

#[test]
fn log_filter_revision_scope_args_end_with_double_dash() {
    let filter = LogFilter::default();
    let args = filter.revision_scope_args();
    assert_eq!(args.last().map(|arg| &**arg), Some("--"));
}

#[test]
fn log_filter_get_args_default_has_terminator() {
    let filter = LogFilter::default();
    let args = filter.get_args();
    let rendered: Vec<&str> = args.iter().map(|arg| &**arg).collect();
    assert_eq!(
        rendered,
        [
            "--ignore-missing",
            "--branches",
            "--remotes",
            "--tags",
            "HEAD",
            "--"
        ]
    );
}

#[test]
fn log_filter_get_args_with_paths_adds_history_flags_and_paths() {
    let filter = LogFilter {
        paths: vec![rp("src/lib.rs"), rp("")],
        ..Default::default()
    };
    let args = filter.get_args();
    let rendered: Vec<&str> = args.iter().map(|arg| &**arg).collect();
    assert_eq!(
        rendered,
        [
            "--full-history",
            "--simplify-merges",
            "--ignore-missing",
            "--branches",
            "--remotes",
            "--tags",
            "HEAD",
            "--",
            "src/lib.rs",
            ".",
        ]
    );
}

#[test]
fn log_filter_get_args_with_revisions_and_path() {
    let filter = LogFilter {
        revisions: vec![ss("main")],
        paths: vec![rp("dir/file.txt")],
        ..Default::default()
    };
    let rendered: Vec<String> = filter
        .get_args()
        .iter()
        .map(|arg| String::from(&**arg))
        .collect();
    assert_eq!(
        rendered,
        [
            "--full-history",
            "--simplify-merges",
            "--ignore-missing",
            "main",
            "--",
            "dir/file.txt"
        ]
    );
}

#[test]
fn log_filter_get_args_orders_conditions_before_revisions() {
    let filter = LogFilter {
        after: Some(5),
        authors: vec![ss("Alice")],
        paths: vec![rp("src")],
        revisions: vec![ss("dev")],
        ..Default::default()
    };
    let args: Vec<String> = filter
        .get_args()
        .iter()
        .map(|arg| String::from(&**arg))
        .collect();
    assert_eq!(args[0], "--after=@5");
    assert_eq!(args[1], "--extended-regexp");
    assert_eq!(args.last().map(String::as_str), Some("src"));
    let revision_position = args.iter().position(|arg| arg == "dev").unwrap();
    let path_position = args.iter().position(|arg| arg == "src").unwrap();
    assert!(revision_position < path_position);
}

macro_rules! hash_like_cases {
    ($($name:ident: $word:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(is_hash_like($word), $expected);
            }
        )*
    };
}

hash_like_cases! {
    hash_like_six_chars: "abcdef" => false,
    hash_like_seven_chars: "abcdef0" => true,
    hash_like_uppercase: "ABCDEF0" => true,
    hash_like_forty: "0123456789abcdef0123456789abcdef01234567" => true,
    hash_like_sixty_four: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" => true,
    hash_like_sixty_five: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0" => false,
    hash_like_non_hex: "abcdefg" => false,
    hash_like_empty: "" => false,
}

#[test]
fn exact_author_pattern_anchors_simple_name() {
    assert_eq!(exact_author_pattern("Alice"), "^Alice$");
}

#[test]
fn exact_author_pattern_escapes_regex_specials() {
    assert_eq!(exact_author_pattern("A.B+C"), "^A\\.B\\+C$");
    assert_eq!(exact_author_pattern("(Dev)"), "^\\(Dev\\)$");
    assert_eq!(exact_author_pattern("[a|b]"), "^\\[a\\|b\\]$");
}

#[test]
fn exact_author_pattern_escapes_backslash() {
    assert_eq!(exact_author_pattern("A\\B"), "^A\\\\B$");
}

#[test]
fn exact_author_pattern_keeps_angle_brackets() {
    assert_eq!(exact_author_pattern("Alice <a@x>"), "^Alice <a@x>$");
}

macro_rules! commit_hash_query_cases {
    ($($name:ident: $query:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(commit_hash_search_query($query), $expected);
            }
        )*
    };
}

commit_hash_query_cases! {
    commit_query_seven_hex: "abc1234" => Some("abc1234"),
    commit_query_trims_whitespace: "  abc1234  " => Some("abc1234"),
    commit_query_uppercase: "ABCDEF0" => Some("ABCDEF0"),
    commit_query_eight_hex: "01234567" => Some("01234567"),
    commit_query_forty: "0123456789abcdef0123456789abcdef01234567" => Some("0123456789abcdef0123456789abcdef01234567"),
    commit_query_sixty_four: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" => Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
    commit_query_too_short: "abc123" => None,
    commit_query_too_long: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0" => None,
    commit_query_non_hex: "abc123g" => None,
    commit_query_empty: "" => None,
    commit_query_message: "fix bug" => None,
    commit_query_whitespace_only: "   " => None,
}

#[test]
fn delete_branch_flags_match_remote_and_force() {
    assert_eq!(delete_branch_flag(false, false), "-d");
    assert_eq!(delete_branch_flag(false, true), "-D");
    assert_eq!(delete_branch_flag(true, false), "-dr");
    assert_eq!(delete_branch_flag(true, true), "-Dr");
}

#[test]
fn parse_tags_prefers_peeled_commit() {
    let output = format!("refs/tags/v1\x00{TAG_SHA_A}\x00{TAG_SHA_B}\n");
    let tags = parse_tags(&output);
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].name.as_str(), "v1");
    assert_eq!(tags[0].commit_sha.as_str(), TAG_SHA_B);
}

#[test]
fn parse_tags_uses_object_sha_for_lightweight_tag() {
    let output = format!("refs/tags/v1\x00{TAG_SHA_A}\x00\n");
    let tags = parse_tags(&output);
    assert_eq!(tags[0].commit_sha.as_str(), TAG_SHA_A);
}

#[test]
fn parse_tags_handles_missing_peeled_field() {
    let output = format!("refs/tags/v1\x00{TAG_SHA_A}");
    let tags = parse_tags(&output);
    assert_eq!(tags[0].commit_sha.as_str(), TAG_SHA_A);
}

#[test]
fn parse_tags_skips_non_tag_refs() {
    let output =
        format!("refs/heads/main\x00{TAG_SHA_A}\x00{TAG_SHA_B}\nrefs/tags/v2\x00{TAG_SHA_B}\x00\n");
    let tags = parse_tags(&output);
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].name.as_str(), "v2");
}

#[test]
fn parse_tags_skips_lines_missing_object_sha() {
    let output = "refs/tags/v1\nrefs/tags/v2\x00\nrefs/tags/v3\x00abc\x00\n";
    let tags = parse_tags(&output);
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].name.as_str(), "v2");
    assert_eq!(tags[1].name.as_str(), "v3");
}

#[test]
fn parse_tags_empty_output() {
    assert!(parse_tags("").is_empty());
}

#[test]
fn parse_tags_preserves_slash_names() {
    let output = format!("refs/tags/release/v1.0\x00{TAG_SHA_A}\x00\n");
    let tags = parse_tags(&output);
    assert_eq!(tags[0].name.as_str(), "release/v1.0");
}

#[test]
fn parse_recent_branches_extracts_checkout_destination() {
    let existing = HashSet::from(["main", "feature"]);
    let input = "checkout: moving from main to feature\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert_eq!(recent, vec![ss("feature")]);
}

#[test]
fn parse_recent_branches_deduplicates_preserving_order() {
    let existing = HashSet::from(["a", "b"]);
    let input = "checkout: moving from x to a\ncheckout: moving from a to b\ncheckout: moving from b to a\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert_eq!(recent, vec![ss("a"), ss("b")]);
}

#[test]
fn parse_recent_branches_filters_missing_branches() {
    let existing = HashSet::from(["main"]);
    let input = "checkout: moving from main to deleted\ncheckout: moving from deleted to main\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert_eq!(recent, vec![ss("main")]);
}

#[test]
fn parse_recent_branches_respects_limit() {
    let existing = HashSet::from(["a", "b", "c"]);
    let input = "checkout: moving from x to a\ncheckout: moving from a to b\ncheckout: moving from b to c\n";
    let recent = parse_recent_branches(input, &existing, 2);
    assert_eq!(recent, vec![ss("a"), ss("b")]);
}

#[test]
fn parse_recent_branches_ignores_non_checkout_lines() {
    let existing = HashSet::from(["main"]);
    let input = "commit: something\ncheckout: moving from HEAD to main\ncheckout: moving from main to main\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert_eq!(recent, vec![ss("main")]);
}

#[test]
fn parse_recent_branches_handles_destination_containing_to() {
    let existing = HashSet::from(["feature/to"]);
    let input = "checkout: moving from main to feature/to\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert_eq!(recent, vec![ss("feature/to")]);
}

#[test]
fn parse_recent_branches_ignores_missing_destination() {
    let existing = HashSet::from(["main"]);
    let input = "checkout: moving from main to\ncheckout: moving from main\n";
    let recent = parse_recent_branches(input, &existing, 10);
    assert!(recent.is_empty());
}

#[test]
fn parse_recent_branches_empty_input() {
    assert!(parse_recent_branches("", &HashSet::new(), 10).is_empty());
}

fn summary_line(sha: &str, subject: &str, timestamp: i64, author: &str, parents: &str) -> String {
    format!("{sha}\x00{subject}\x00{timestamp}\x00{author}\x00{parents}")
}

#[test]
fn parse_commit_summaries_parses_root_and_child() {
    let parent = TAG_SHA_A;
    let input = format!(
        "{}\n{}\n",
        summary_line("aaaa111", "First", 100, "Alice", parent),
        summary_line("bbbb222", "Second", 200, "Bob", ""),
    );
    let summaries = parse_commit_summaries(&input);
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].sha.as_str(), "aaaa111");
    assert_eq!(summaries[0].subject.as_str(), "First");
    assert_eq!(summaries[0].commit_timestamp, 100);
    assert_eq!(summaries[0].author_name.as_str(), "Alice");
    assert!(summaries[0].has_parent);
    assert_eq!(summaries[1].sha.as_str(), "bbbb222");
    assert!(!summaries[1].has_parent);
}

#[test]
fn parse_commit_summaries_missing_parents_field_means_no_parent() {
    let input = "aaaa111\x00Subject\x00100\x00Alice";
    let summaries = parse_commit_summaries(input);
    assert_eq!(summaries.len(), 1);
    assert!(!summaries[0].has_parent);
}

#[test]
fn parse_commit_summaries_whitespace_parents_means_no_parent() {
    let input = "aaaa111\x00Subject\x00100\x00Alice\x00   ";
    let summaries = parse_commit_summaries(input);
    assert!(!summaries[0].has_parent);
}

#[test]
fn parse_commit_summaries_skips_invalid_timestamp() {
    let input =
        "aaaa111\x00Subject\x00not-a-number\x00Alice\x00parent\nbbbb222\x00Good\x00200\x00Bob\x00";
    let summaries = parse_commit_summaries(input);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].sha.as_str(), "bbbb222");
}

#[test]
fn parse_commit_summaries_skips_missing_fields() {
    let input = "aaaa111\x00Subject\nbbbb222\x00Subject\x00100\n";
    let summaries = parse_commit_summaries(input);
    assert!(summaries.is_empty());
}

#[test]
fn parse_commit_summaries_empty_input() {
    assert!(parse_commit_summaries("").is_empty());
    assert!(parse_commit_summaries("\n\n").is_empty());
}

#[test]
fn parse_commit_summaries_preserves_empty_subject() {
    let input = "aaaa111\x00\x00100\x00Alice\x00";
    let summaries = parse_commit_summaries(input);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].subject.as_str(), "");
}

#[test]
fn parse_commit_summaries_ignores_extra_fields() {
    let input = "aaaa111\x00Subject\x00100\x00Alice\x00parent\textra";
    let summaries = parse_commit_summaries(input);
    assert_eq!(summaries.len(), 1);
    assert!(summaries[0].has_parent);
}

#[test]
fn parse_commit_summaries_accepts_negative_timestamp() {
    let input = "aaaa111\x00Subject\x00-42\x00Alice\x00";
    let summaries = parse_commit_summaries(input);
    assert_eq!(summaries[0].commit_timestamp, -42);
}

#[test]
fn parse_unmerged_entries_empty_listing() {
    assert!(parse_unmerged_entries(b"").unwrap().is_empty());
}

#[test]
fn parse_unmerged_entries_base_stage_only() {
    let oid_hex = "1111111111111111111111111111111111111111";
    let listing = format!("100644 {oid_hex} 1\tfile.txt\x00");
    let entries = parse_unmerged_entries(listing.as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, rp("file.txt"));
    assert_eq!(
        entries[0].stages,
        UnmergedStagePresence {
            base: true,
            ours: false,
            theirs: false
        }
    );
    assert_eq!(entries[0].base_oid, Some(oid(oid_hex)));
    assert_eq!(entries[0].ours_oid, None);
    assert_eq!(entries[0].theirs_oid, None);
}

#[test]
fn parse_unmerged_entries_ours_and_theirs_stages() {
    let oid_a = "1111111111111111111111111111111111111111";
    let oid_b = "2222222222222222222222222222222222222222";
    let listing = format!("100644 {oid_a} 2\tfile.txt\x00100755 {oid_b} 3\tfile.txt\x00");
    let entries = parse_unmerged_entries(listing.as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].stages,
        UnmergedStagePresence {
            base: false,
            ours: true,
            theirs: true
        }
    );
    assert_eq!(entries[0].ours_oid, Some(oid(oid_a)));
    assert_eq!(entries[0].theirs_oid, Some(oid(oid_b)));
    assert_eq!(entries[0].ours_mode, Some(0o100644));
    assert_eq!(entries[0].theirs_mode, Some(0o100755));
}

#[test]
fn parse_unmerged_entries_all_three_stages_grouped() {
    let oid_a = "1111111111111111111111111111111111111111";
    let oid_b = "2222222222222222222222222222222222222222";
    let oid_c = "3333333333333333333333333333333333333333";
    let listing = format!(
        "100644 {oid_a} 1\tfile.txt\x00100644 {oid_b} 2\tfile.txt\x00100644 {oid_c} 3\tfile.txt\x00"
    );
    let entries = parse_unmerged_entries(listing.as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].stages,
        UnmergedStagePresence {
            base: true,
            ours: true,
            theirs: true
        }
    );
    assert_eq!(entries[0].base_oid, Some(oid(oid_a)));
    assert_eq!(entries[0].ours_oid, Some(oid(oid_b)));
    assert_eq!(entries[0].theirs_oid, Some(oid(oid_c)));
}

#[test]
fn parse_unmerged_entries_multiple_paths() {
    let oid_a = "1111111111111111111111111111111111111111";
    let listing = format!("100644 {oid_a} 2\ta.txt\x00100644 {oid_a} 3\tb.txt\x00");
    let entries = parse_unmerged_entries(listing.as_bytes()).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].path, rp("a.txt"));
    assert_eq!(entries[1].path, rp("b.txt"));
}

#[test]
fn parse_unmerged_entries_ignores_empty_records() {
    let oid_a = "1111111111111111111111111111111111111111";
    let listing = format!("\x00100644 {oid_a} 2\tfile.txt\x00\x00");
    let entries = parse_unmerged_entries(listing.as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
}

#[test]
fn parse_unmerged_entries_rejects_unknown_stage() {
    let oid_a = "1111111111111111111111111111111111111111";
    let listing = format!("100644 {oid_a} 4\tfile.txt\x00");
    let error = parse_unmerged_entries(listing.as_bytes())
        .unwrap_err()
        .to_string();
    assert!(error.contains("Unknown revision 4"));
}

#[test]
fn parse_unmerged_entries_rejects_missing_tab() {
    let error = parse_unmerged_entries(b"100644 abcdef")
        .unwrap_err()
        .to_string();
    assert!(error.contains("malformed unmerged entry"));
}

#[test]
fn parse_unmerged_entries_rejects_missing_fields() {
    let error = parse_unmerged_entries(b"100644 abcdef\tfile\x00")
        .unwrap_err()
        .to_string();
    assert!(error.contains("malformed unmerged entry"));
}

#[test]
fn parse_unmerged_entries_rejects_too_many_metadata_fields() {
    let oid_a = "1111111111111111111111111111111111111111";
    let listing = format!("100644 {oid_a} 2 extra\tfile.txt\x00");
    let error = parse_unmerged_entries(listing.as_bytes())
        .unwrap_err()
        .to_string();
    assert!(error.contains("malformed unmerged entry"));
}

#[test]
fn parse_unmerged_entries_rejects_invalid_mode() {
    let oid_a = "1111111111111111111111111111111111111111";
    let listing = format!("900644 {oid_a} 2\tfile.txt\x00");
    let error = parse_unmerged_entries(listing.as_bytes())
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid mode"));
}

#[test]
fn parse_unmerged_entries_rejects_invalid_oid() {
    let listing = b"100644 nothex 2\tfile.txt\x00";
    assert!(parse_unmerged_entries(listing).is_err());
}

#[test]
fn parse_unmerged_entries_rejects_invalid_utf8() {
    let mut listing = vec![0xffu8, 0xfe];
    listing.push(0);
    let error = parse_unmerged_entries(&listing).unwrap_err().to_string();
    assert!(error.contains("not valid UTF-8"));
}

#[test]
fn probe_operation_empty_directory_returns_none() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(probe_operation_in_progress(dir.path()), None);
}

#[test]
fn probe_operation_detects_merge_in_progress() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(MERGE_HEAD_FILE), "abc").unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::Merge)
    );
}

#[test]
fn probe_operation_detects_cherry_pick_in_progress() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(CHERRY_PICK_HEAD_FILE), "abc").unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::CherryPick)
    );
}

#[test]
fn probe_operation_detects_revert_in_progress() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(REVERT_HEAD_FILE), "abc").unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::Revert)
    );
}

#[test]
fn sequencer_operation_is_named_by_the_first_command() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(sequencer_operation(dir.path()), None);

    std::fs::create_dir(dir.path().join("sequencer")).unwrap();
    for (todo, expected) in [
        (
            "pick abc one\nrevert def two\n",
            Some(RepositoryOperation::CherryPick),
        ),
        ("revert abc one\n", Some(RepositoryOperation::Revert)),
        (
            "\n# a comment\nrevert abc one\n",
            Some(RepositoryOperation::Revert),
        ),
        ("# only a comment\n", None),
        ("exec true\n", None),
    ] {
        std::fs::write(dir.path().join("sequencer/todo"), todo).unwrap();
        assert_eq!(sequencer_operation(dir.path()), expected, "{todo:?}");
    }
}

#[test]
fn probe_operation_detects_rebase_merge_directory() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(crate::REBASE_MERGE_DIR)).unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::Rebase)
    );
}

#[test]
fn probe_operation_detects_rebase_apply_without_applying_marker() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(crate::REBASE_APPLY_DIR)).unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::Rebase)
    );
}

#[test]
fn probe_operation_ignores_rebase_apply_with_applying_marker() {
    let dir = tempfile::tempdir().unwrap();
    let apply = dir.path().join(crate::REBASE_APPLY_DIR);
    std::fs::create_dir(&apply).unwrap();
    std::fs::write(apply.join(REBASE_APPLYING_MARKER), "").unwrap();
    assert_eq!(probe_operation_in_progress(dir.path()), None);
}

#[test]
fn probe_operation_prefers_rebase_over_other_markers() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(MERGE_HEAD_FILE), "abc").unwrap();
    std::fs::write(dir.path().join(CHERRY_PICK_HEAD_FILE), "abc").unwrap();
    std::fs::create_dir(dir.path().join(crate::REBASE_MERGE_DIR)).unwrap();
    assert_eq!(
        probe_operation_in_progress(dir.path()),
        Some(RepositoryOperation::Rebase)
    );
}

#[test]
fn read_rebased_branch_reads_head_name() {
    let dir = tempfile::tempdir().unwrap();
    let rebase = dir.path().join(crate::REBASE_MERGE_DIR);
    std::fs::create_dir(&rebase).unwrap();
    std::fs::write(rebase.join("head-name"), "refs/heads/feature/x\n").unwrap();
    assert_eq!(
        read_rebased_branch(dir.path()),
        Some("feature/x".to_string())
    );
}

#[test]
fn read_rebased_branch_ignores_non_branch_head_name() {
    let dir = tempfile::tempdir().unwrap();
    let rebase = dir.path().join(crate::REBASE_MERGE_DIR);
    std::fs::create_dir(&rebase).unwrap();
    std::fs::write(rebase.join("head-name"), "refs/tags/v1\n").unwrap();
    assert_eq!(read_rebased_branch(dir.path()), None);
}

#[test]
fn read_rebased_branch_ignores_detached_head() {
    let dir = tempfile::tempdir().unwrap();
    let rebase = dir.path().join(crate::REBASE_MERGE_DIR);
    std::fs::create_dir(&rebase).unwrap();
    std::fs::write(rebase.join("head-name"), "detached HEAD\n").unwrap();
    assert_eq!(read_rebased_branch(dir.path()), None);
}

#[test]
fn read_rebased_branch_checks_apply_directory_as_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let apply = dir.path().join(crate::REBASE_APPLY_DIR);
    std::fs::create_dir(&apply).unwrap();
    std::fs::write(apply.join("head-name"), "refs/heads/main").unwrap();
    assert_eq!(read_rebased_branch(dir.path()), Some("main".to_string()));
}

#[test]
fn read_rebased_branch_missing_directory_is_none() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_rebased_branch(dir.path()), None);
}

#[test]
fn checkpoint_author_envs_sets_all_identity_variables() {
    let envs = checkpoint_author_envs();
    assert_eq!(envs.len(), 4);
    assert_eq!(envs.get("GIT_AUTHOR_NAME").map(String::as_str), Some("Zed"));
    assert_eq!(
        envs.get("GIT_AUTHOR_EMAIL").map(String::as_str),
        Some("hi@zed.dev")
    );
    assert_eq!(
        envs.get("GIT_COMMITTER_NAME").map(String::as_str),
        Some("Zed")
    );
    assert_eq!(
        envs.get("GIT_COMMITTER_EMAIL").map(String::as_str),
        Some("hi@zed.dev")
    );
}

#[test]
fn git_status_args_without_prefixes() {
    let args = git_status_args(&[]);
    assert_eq!(
        args,
        vec![
            OsString::from("status"),
            OsString::from("--porcelain=v1"),
            OsString::from("--untracked-files=all"),
            OsString::from("--no-renames"),
            OsString::from("-z"),
            OsString::from("--"),
        ]
    );
}

#[test]
fn git_status_args_formats_empty_prefix_as_dot() {
    let args = git_status_args(&[rp("")]);
    assert_eq!(args.last().unwrap(), &OsString::from("."));
}

#[test]
fn git_status_args_preserves_prefix_order() {
    let args = git_status_args(&[rp("src"), rp("README.md")]);
    assert_eq!(
        args[6..].to_vec(),
        vec![OsString::from("src"), OsString::from("README.md")]
    );
}

#[test]
fn git_status_args_handles_nested_path() {
    let args = git_status_args(&[rp("dir/sub file.txt")]);
    assert_eq!(args.last().unwrap(), &OsString::from("dir/sub file.txt"));
}

#[test]
fn parse_remote_urls_extracts_fetch_urls() {
    let output = "origin\thttps://github.com/zed/zed.git (fetch)\nupstream\tgit@github.com:zed/zed.git (fetch)\n";
    let urls = parse_remote_urls(output);
    assert_eq!(
        urls.get("origin").map(String::as_str),
        Some("https://github.com/zed/zed.git")
    );
    assert_eq!(
        urls.get("upstream").map(String::as_str),
        Some("git@github.com:zed/zed.git")
    );
}

#[test]
fn parse_remote_urls_ignores_push_lines() {
    let output = "origin\thttps://example.com/fetch.git (fetch)\norigin\thttps://example.com/push.git (push)\n";
    let urls = parse_remote_urls(output);
    assert_eq!(urls.len(), 1);
    assert_eq!(
        urls.get("origin").map(String::as_str),
        Some("https://example.com/fetch.git")
    );
}

#[test]
fn parse_remote_urls_accepts_bracketed_suffix() {
    let output = "origin https://example.com/repo.git (fetch) [fetch]\n";
    let urls = parse_remote_urls(output);
    assert_eq!(
        urls.get("origin").map(String::as_str),
        Some("https://example.com/repo.git")
    );
}

#[test]
fn parse_remote_urls_rejects_unrecognized_suffix() {
    assert!(parse_remote_urls("origin https://example.com/repo.git (fetch) extra\n").is_empty());
    assert!(parse_remote_urls("origin https://example.com/repo.git\n").is_empty());
}

#[test]
fn parse_remote_urls_trims_url_whitespace() {
    let output = "origin   https://example.com/repo.git (fetch)\n";
    let urls = parse_remote_urls(output);
    assert_eq!(
        urls.get("origin").map(String::as_str),
        Some("https://example.com/repo.git")
    );
}

#[test]
fn parse_remote_urls_last_duplicate_wins() {
    let output = "origin\thttps://one.example/repo.git (fetch)\norigin\thttps://two.example/repo.git (fetch)\n";
    let urls = parse_remote_urls(output);
    assert_eq!(
        urls.get("origin").map(String::as_str),
        Some("https://two.example/repo.git")
    );
}

#[test]
fn parse_remote_urls_empty_output() {
    assert!(parse_remote_urls("").is_empty());
}

#[test]
fn parse_containing_branches_orders_local_before_remote() {
    let output = "refs/remotes/origin/main\nrefs/heads/feature\nrefs/heads/main\nrefs/remotes/upstream/dev\n";
    let branches = parse_containing_branches(output);
    let names: Vec<_> = branches.iter().map(|branch| branch.as_str()).collect();
    assert_eq!(names, ["feature", "main", "origin/main", "upstream/dev"]);
}

#[test]
fn parse_containing_branches_skips_remote_head() {
    let output = "refs/remotes/origin/HEAD\nrefs/remotes/origin/main\n";
    let branches = parse_containing_branches(output);
    let names: Vec<_> = branches.iter().map(|branch| branch.as_str()).collect();
    assert_eq!(names, ["origin/main"]);
}

#[test]
fn parse_containing_branches_ignores_tags() {
    let output = "refs/tags/v1.0\nrefs/heads/main\n";
    let branches = parse_containing_branches(output);
    let names: Vec<_> = branches.iter().map(|branch| branch.as_str()).collect();
    assert_eq!(names, ["main"]);
}

#[test]
fn parse_containing_branches_empty_output() {
    assert!(parse_containing_branches("").is_empty());
    assert!(parse_containing_branches("\n\n").is_empty());
}

#[test]
fn parse_containing_branches_preserves_slashes_in_names() {
    let output = "refs/heads/feature/nested\nrefs/remotes/origin/release/v1\n";
    let branches = parse_containing_branches(output);
    let names: Vec<_> = branches.iter().map(|branch| branch.as_str()).collect();
    assert_eq!(names, ["feature/nested", "origin/release/v1"]);
}

#[test]
fn parse_containing_branches_skips_refs_ending_with_head_segment_elsewhere() {
    let output = "refs/remotes/origin/feature/HEAD\nrefs/remotes/origin/HEAD/x\n";
    let branches = parse_containing_branches(output);
    let names: Vec<_> = branches.iter().map(|branch| branch.as_str()).collect();
    assert_eq!(names, ["origin/HEAD/x"]);
}

#[test]
fn parse_log_authors_deduplicates_and_sorts() {
    let output = "bob\x00bob@example.com\nAlice\x00alice@example.com\nbob\x00bob@example.com\ncarol\x00carol@example.com\n";
    let authors = parse_log_authors(output);
    let names: Vec<_> = authors.iter().map(|author| author.name.as_str()).collect();
    assert_eq!(names, ["Alice", "bob", "carol"]);
}

#[test]
fn parse_log_authors_sorts_case_insensitively() {
    let output = "beta\x00b@x\nAlpha\x00a@x\ngamma\x00g@x\n";
    let authors = parse_log_authors(output);
    let names: Vec<_> = authors.iter().map(|author| author.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "beta", "gamma"]);
}

#[test]
fn parse_log_authors_distinguishes_same_name_different_email() {
    let output = "Alice\x00one@x\nAlice\x00two@x\n";
    let authors = parse_log_authors(output);
    assert_eq!(authors.len(), 2);
    assert_eq!(authors[0].email.as_str(), "one@x");
    assert_eq!(authors[1].email.as_str(), "two@x");
}

#[test]
fn parse_log_authors_ignores_lines_without_nul() {
    let output = "no separator\nAlice\x00a@x\n";
    let authors = parse_log_authors(output);
    assert_eq!(authors.len(), 1);
    assert_eq!(authors[0].name.as_str(), "Alice");
}

#[test]
fn parse_log_authors_allows_empty_email() {
    let authors = parse_log_authors("Alice\x00\n");
    assert_eq!(authors.len(), 1);
    assert_eq!(authors[0].email.as_str(), "");
}

#[test]
fn parse_log_authors_empty_output() {
    assert!(parse_log_authors("").is_empty());
}

#[test]
fn parse_file_history_empty_output_returns_empty_histories() {
    let histories =
        parse_file_history_changed_files_output("", &[rp("a.rs"), rp("b.rs")], &HashSet::new());
    assert_eq!(histories.len(), 2);
    assert!(histories.iter().all(|history| history.file_sets.is_empty()));
}

#[test]
fn parse_file_history_no_queried_paths_returns_empty() {
    let histories =
        parse_file_history_changed_files_output("sha\x00a.rs\x00", &[], &HashSet::new());
    assert!(histories.is_empty());
}

#[test]
fn parse_file_history_collects_sorted_file_sets_per_path() {
    let output = "commitsha\n\x00b.rs\x00a.rs\x00\x1eothersha\x00a.rs\x00c.rs\x00";
    let histories =
        parse_file_history_changed_files_output(output, &[rp("a.rs"), rp("b.rs")], &HashSet::new());
    let expected_run = vec![rp("a.rs"), rp("b.rs")];
    assert_eq!(histories[0].file_sets.len(), 2);
    assert_eq!(histories[0].file_sets[0], expected_run);
    assert_eq!(histories[0].file_sets[1], vec![rp("a.rs"), rp("c.rs")]);
    assert_eq!(histories[1].file_sets.len(), 1);
    assert_eq!(histories[1].file_sets[0], expected_run);
}

#[test]
fn parse_file_history_skips_shallow_boundary_commits() {
    let output = "shallow\x00a.rs\x00\x1enormal\x00a.rs\x00";
    let shallow = HashSet::from(["shallow".to_string()]);
    let histories = parse_file_history_changed_files_output(output, &[rp("a.rs")], &shallow);
    assert_eq!(histories[0].file_sets.len(), 1);
    assert_eq!(histories[0].file_sets[0], vec![rp("a.rs")]);
}

#[test]
fn parse_file_history_deduplicates_paths_in_record() {
    let output = "sha\x00a.rs\x00a.rs\x00";
    let histories = parse_file_history_changed_files_output(output, &[rp("a.rs")], &HashSet::new());
    assert_eq!(histories[0].file_sets.len(), 1);
    assert_eq!(histories[0].file_sets[0], vec![rp("a.rs")]);
}

#[test]
fn parse_file_history_ignores_empty_path_fields() {
    let output = "sha\x00\x00a.rs\x00\x00";
    let histories = parse_file_history_changed_files_output(output, &[rp("a.rs")], &HashSet::new());
    assert_eq!(histories[0].file_sets.len(), 1);
    assert_eq!(histories[0].file_sets[0], vec![rp("a.rs")]);
}

#[test]
fn parse_file_history_skips_record_with_no_files() {
    let output = "sha\x1eother\x00a.rs\x00";
    let histories = parse_file_history_changed_files_output(output, &[rp("a.rs")], &HashSet::new());
    assert_eq!(histories[0].file_sets.len(), 1);
    assert_eq!(histories[0].file_sets[0], vec![rp("a.rs")]);
}

#[test]
fn parse_file_history_records_for_each_queried_path() {
    let output = "sha\x00a.rs\x00b.rs\x00";
    let histories =
        parse_file_history_changed_files_output(output, &[rp("a.rs"), rp("c.rs")], &HashSet::new());
    assert_eq!(histories[0].file_sets.len(), 1);
    assert!(histories[1].file_sets.is_empty());
}

#[test]
fn parse_file_history_strips_leading_newline_from_paths() {
    let output = "sha\x00\n\n\na.rs\x00";
    let histories = parse_file_history_changed_files_output(output, &[rp("a.rs")], &HashSet::new());
    assert_eq!(histories[0].file_sets.len(), 1);
    assert_eq!(histories[0].file_sets[0], vec![rp("a.rs")]);
}

#[test]
fn parse_initial_graph_output_parses_single_commit() {
    let sha = "1111111111111111111111111111111111111111";
    let parent = "2222222222222222222222222222222222222222";
    let line = format!("{sha}\x00{parent}\x00HEAD -> main, tag: v1, origin/main\x001700000000");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].sha.to_string(), sha);
    assert_eq!(commits[0].parents.len(), 1);
    assert_eq!(commits[0].parents[0].to_string(), parent);
    let refs: Vec<_> = commits[0]
        .ref_names
        .iter()
        .map(|name| name.as_str())
        .collect();
    assert_eq!(refs, ["HEAD -> main", "tag: v1", "origin/main"]);
    assert_eq!(commits[0].committer_timestamp, 1700000000);
}

#[test]
fn parse_initial_graph_output_skips_invalid_sha() {
    let line = "not-an-oid\x00\x00\x0010";
    assert!(parse_initial_graph_output([line].into_iter()).is_empty());
}

#[test]
fn parse_initial_graph_output_skips_missing_parents_field() {
    let sha = "1111111111111111111111111111111111111111";
    assert!(parse_initial_graph_output([sha].into_iter()).is_empty());
}

#[test]
fn parse_initial_graph_output_filters_bad_parents() {
    let sha = "1111111111111111111111111111111111111111";
    let parent = "2222222222222222222222222222222222222222";
    let line = format!("{sha}\x00zz {parent} yy\x00\x0010");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    assert_eq!(commits[0].parents.len(), 1);
    assert_eq!(commits[0].parents[0].to_string(), parent);
}

#[test]
fn parse_initial_graph_output_empty_parents_and_refs() {
    let sha = "1111111111111111111111111111111111111111";
    let line = format!("{sha}\x00\x00\x0010");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    assert!(commits[0].parents.is_empty());
    assert!(commits[0].ref_names.is_empty());
}

#[test]
fn parse_initial_graph_output_filters_grafted_and_replaced_decorations() {
    let sha = "1111111111111111111111111111111111111111";
    let line = format!("{sha}\x00\x00grafted, replaced, HEAD -> main, tag: v1\x0010");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    let refs: Vec<_> = commits[0]
        .ref_names
        .iter()
        .map(|name| name.as_str())
        .collect();
    assert_eq!(refs, ["HEAD -> main", "tag: v1"]);
}

#[test]
fn parse_initial_graph_output_defaults_timestamp_when_missing_or_invalid() {
    let sha = "1111111111111111111111111111111111111111";
    let line = format!("{sha}\x00\x00");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    assert_eq!(commits[0].committer_timestamp, 0);
    let line = format!("{sha}\x00\x00refs/heads/main\x00not-a-timestamp");
    let commits = parse_initial_graph_output([line.as_str()].into_iter());
    assert_eq!(commits[0].committer_timestamp, 0);
}

#[test]
fn parse_initial_graph_output_skips_blank_lines() {
    let sha = "1111111111111111111111111111111111111111";
    let line = format!("{sha}\x00\x00\x0010");
    let commits = parse_initial_graph_output(["", line.as_str(), ""].into_iter());
    assert_eq!(commits.len(), 1);
}

#[test]
fn parse_initial_graph_output_parses_multiple_commits() {
    let lines = [
        "1111111111111111111111111111111111111111\x00\x00\x001",
        "2222222222222222222222222222222222222222\x00\x00\x002",
    ];
    let commits = parse_initial_graph_output(lines.into_iter());
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].committer_timestamp, 1);
    assert_eq!(commits[1].committer_timestamp, 2);
}

#[test]
fn initial_graph_commit_tag_names_extracts_tags() {
    let data = InitialGraphCommitData {
        sha: oid("1111111111111111111111111111111111111111"),
        parents: Default::default(),
        ref_names: vec![
            ss("HEAD -> main"),
            ss("tag: v1"),
            ss("tag: v2"),
            ss("origin/main"),
        ],
        committer_timestamp: 0,
        dotted_parents: Vec::new(),
    };
    assert_eq!(data.tag_names(), vec!["v1", "v2"]);
}

#[test]
fn initial_graph_commit_tag_names_skips_empty_tag() {
    let data = InitialGraphCommitData {
        sha: oid("1111111111111111111111111111111111111111"),
        parents: Default::default(),
        ref_names: vec![ss("tag: "), ss("tag: v1")],
        committer_timestamp: 0,
        dotted_parents: Vec::new(),
    };
    assert_eq!(data.tag_names(), vec!["v1"]);
}

#[test]
fn initial_graph_commit_tag_names_none_without_tags() {
    let data = InitialGraphCommitData {
        sha: oid("1111111111111111111111111111111111111111"),
        parents: Default::default(),
        ref_names: vec![ss("HEAD"), ss("origin/main")],
        committer_timestamp: 0,
        dotted_parents: Vec::new(),
    };
    assert!(data.tag_names().is_empty());
}

#[test]
fn initial_graph_commit_tag_names_preserves_spaces_in_tag() {
    let data = InitialGraphCommitData {
        sha: oid("1111111111111111111111111111111111111111"),
        parents: Default::default(),
        ref_names: vec![ss("tag: release 1.0")],
        committer_timestamp: 0,
        dotted_parents: Vec::new(),
    };
    assert_eq!(data.tag_names(), vec!["release 1.0"]);
}

#[test]
fn visible_graph_empty_input_returns_empty() {
    let result = visible_graph_commits(&[], |_| true);
    assert!(result.is_empty());
}

fn graph_commit(sha: u8, parent: Option<u8>) -> Arc<InitialGraphCommitData> {
    let mut parents = SmallVec::new();
    if let Some(parent) = parent {
        parents.push(oid(&parent.to_string().repeat(40)));
    }
    Arc::new(InitialGraphCommitData {
        sha: oid(&sha.to_string().repeat(40)),
        parents,
        ref_names: vec![],
        committer_timestamp: sha as i64,
        dotted_parents: Vec::new(),
    })
}

#[test]
fn visible_graph_all_visible_preserves_commits() {
    let commits = vec![
        graph_commit(3, Some(2)),
        graph_commit(2, Some(1)),
        graph_commit(1, None),
    ];
    let visible = visible_graph_commits(&commits, |_| true);
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[0].sha.to_string(), "3".repeat(40));
    assert_eq!(visible[2].sha.to_string(), "1".repeat(40));
}

#[test]
fn visible_graph_none_visible_is_empty() {
    let commits = vec![
        graph_commit(3, Some(2)),
        graph_commit(2, Some(1)),
        graph_commit(1, None),
    ];
    let visible = visible_graph_commits(&commits, |_| false);
    assert!(visible.is_empty());
}

#[test]
fn visible_graph_filters_by_sha() {
    let commits = vec![
        graph_commit(3, Some(2)),
        graph_commit(2, Some(1)),
        graph_commit(1, None),
    ];
    let visible =
        visible_graph_commits(&commits, |commit| commit.sha.to_string() == "2".repeat(40));
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].sha.to_string(), "2".repeat(40));
}

#[test]
fn visible_graph_preserves_ref_names_and_timestamp() {
    let mut commit = graph_commit(2, None);
    Arc::get_mut(&mut commit).unwrap().ref_names = vec![ss("tag: v1")];
    let visible = visible_graph_commits(&[commit], |_| true);
    assert_eq!(visible[0].ref_names, vec![ss("tag: v1")]);
    assert_eq!(visible[0].committer_timestamp, 2);
}

#[test]
fn conflict_checkout_groups_empty_listing() {
    let groups = conflict_checkout_groups("");
    assert_eq!(groups[0], ("-m", Vec::new()));
    assert_eq!(groups[1], ("--ours", Vec::new()));
    assert_eq!(groups[2], ("--theirs", Vec::new()));
}

#[test]
fn conflict_checkout_groups_groups_ours_theirs_and_both() {
    let listing = "100644 abc 2\tours.txt\x00100644 abc 3\ttheirs.txt\x00100644 abc 2\tboth.txt\x00100644 abc 3\tboth.txt\x00";
    let groups = conflict_checkout_groups(listing);
    assert_eq!(groups[0], ("-m", vec!["both.txt".to_string()]));
    assert_eq!(groups[1], ("--ours", vec!["ours.txt".to_string()]));
    assert_eq!(groups[2], ("--theirs", vec!["theirs.txt".to_string()]));
}

#[test]
fn conflict_checkout_groups_ignores_base_stage_only() {
    let listing = "100644 abc 1\tbase.txt\x00";
    let groups = conflict_checkout_groups(listing);
    assert!(groups.iter().all(|(_, paths)| paths.is_empty()));
}

#[test]
fn conflict_checkout_groups_sorts_paths_within_each_group() {
    let listing = "100644 abc 2\tz.txt\x00100644 abc 2\ta.txt\x00100644 abc 3\tm.txt\x00";
    let groups = conflict_checkout_groups(listing);
    assert_eq!(
        groups[1],
        ("--ours", vec!["a.txt".to_string(), "z.txt".to_string()])
    );
    assert_eq!(groups[2], ("--theirs", vec!["m.txt".to_string()]));
}

#[test]
fn conflict_checkout_groups_ignores_malformed_entries() {
    let listing = "garbage\x00100644 abc 2\tgood.txt\x00";
    let groups = conflict_checkout_groups(listing);
    assert_eq!(groups[1], ("--ours", vec!["good.txt".to_string()]));
}

fn branch_line(
    head: &str,
    head_sha: &str,
    parent_sha: &str,
    ref_name: &str,
    upstream_name: &str,
    tracking: &str,
    date: &str,
    author: &str,
    subject: &str,
) -> String {
    [
        head,
        head_sha,
        parent_sha,
        ref_name,
        upstream_name,
        tracking,
        date,
        author,
        subject,
    ]
    .join("\x00")
}

#[test]
fn parse_branch_input_parses_head_with_upstream() {
    let line = branch_line(
        "*",
        "aaaa111",
        "bbbb222",
        "refs/heads/main",
        "refs/remotes/origin/main",
        "[ahead 2, behind 1]",
        "1700000000",
        "Alice",
        "Initial commit",
    );
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(branches.len(), 1);
    let branch = &branches[0];
    assert!(branch.is_head);
    assert_eq!(branch.ref_name.as_str(), "refs/heads/main");
    assert_eq!(
        branch.upstream,
        Some(upstream_with(
            "refs/remotes/origin/main",
            tracked_status(2, 1)
        ))
    );
    let commit = branch.most_recent_commit.as_ref().unwrap();
    assert_eq!(commit.sha.as_str(), "aaaa111");
    assert_eq!(commit.subject.as_str(), "Initial commit");
    assert_eq!(commit.commit_timestamp, 1700000000);
    assert_eq!(commit.author_name.as_str(), "Alice");
    assert!(commit.has_parent);
}

#[test]
fn parse_branch_input_non_head_and_no_parent() {
    let line = branch_line(
        " ",
        "aaaa111",
        "",
        "refs/heads/feature",
        "",
        "",
        "0",
        "Bob",
        "Root",
    );
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(branches.len(), 1);
    assert!(!branches[0].is_head);
    assert_eq!(branches[0].upstream, None);
    assert!(!branches[0].most_recent_commit.as_ref().unwrap().has_parent);
}

#[test]
fn parse_branch_input_gone_upstream() {
    let line = branch_line(
        "*",
        "aaaa111",
        "",
        "refs/heads/main",
        "refs/remotes/origin/main",
        "[gone]",
        "1",
        "A",
        "S",
    );
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(
        branches[0].upstream,
        Some(upstream_with(
            "refs/remotes/origin/main",
            UpstreamTracking::Gone
        ))
    );
}

#[test]
fn parse_branch_input_multiple_lines() {
    let input = format!(
        "{}\n{}\n",
        branch_line("*", "aaa", "", "refs/heads/main", "", "", "1", "A", "one"),
        branch_line(
            " ",
            "bbb",
            "aaa",
            "refs/heads/feature",
            "",
            "",
            "2",
            "B",
            "two"
        ),
    );
    let branches = parse_branch_input(&input).unwrap();
    assert_eq!(branches.len(), 2);
    assert!(branches[0].is_head);
    assert!(!branches[1].is_head);
}

#[test]
fn parse_branch_input_skips_empty_lines() {
    let input = "\n\n";
    assert!(parse_branch_input(input).unwrap().is_empty());
}

#[test]
fn parse_branch_input_skips_line_with_missing_fields() {
    let input = "head\x00sha\x00parent\x00refs/heads/main";
    assert!(parse_branch_input(input).unwrap().is_empty());
}

#[test]
fn parse_branch_input_skips_line_with_invalid_date() {
    let line = branch_line(
        "*",
        "aaa",
        "",
        "refs/heads/main",
        "",
        "",
        "not-a-date",
        "A",
        "S",
    );
    assert!(parse_branch_input(&line).unwrap().is_empty());
}

#[test]
fn parse_branch_input_skips_line_with_invalid_tracking() {
    let line = branch_line(
        "*",
        "aaa",
        "",
        "refs/heads/main",
        "refs/remotes/origin/main",
        "bad",
        "1",
        "A",
        "S",
    );
    assert!(parse_branch_input(&line).unwrap().is_empty());
}

#[test]
fn parse_branch_input_preserves_subject_spaces() {
    let line = branch_line(
        "*",
        "aaa",
        "",
        "refs/heads/main",
        "",
        "",
        "1",
        "A",
        "Fix bug: handle edge case",
    );
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(
        branches[0]
            .most_recent_commit
            .as_ref()
            .unwrap()
            .subject
            .as_str(),
        "Fix bug: handle edge case"
    );
}

#[test]
fn parse_branch_input_accepts_negative_date() {
    let line = branch_line("*", "aaa", "", "refs/heads/main", "", "", "-5", "A", "S");
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(
        branches[0]
            .most_recent_commit
            .as_ref()
            .unwrap()
            .commit_timestamp,
        -5
    );
}

#[test]
fn parse_branch_input_accepts_sha256_head() {
    let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let line = branch_line("*", sha, "", "refs/heads/main", "", "", "1", "A", "S");
    let branches = parse_branch_input(&line).unwrap();
    assert_eq!(
        branches[0]
            .most_recent_commit
            .as_ref()
            .unwrap()
            .sha
            .as_str(),
        sha
    );
}

macro_rules! upstream_track_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(parse_upstream_track($input).unwrap(), $expected);
            }
        )*
    };
}

upstream_track_cases! {
    upstream_track_empty: "" => tracked_status(0, 0),
    upstream_track_empty_brackets: "[]" => tracked_status(0, 0),
    upstream_track_ahead_only: "[ahead 3]" => tracked_status(3, 0),
    upstream_track_behind_only: "[behind 2]" => tracked_status(0, 2),
    upstream_track_ahead_and_behind: "[ahead 3, behind 2]" => tracked_status(3, 2),
    upstream_track_behind_and_ahead: "[behind 2, ahead 3]" => tracked_status(3, 2),
    upstream_track_zero_counts: "[ahead 0, behind 0]" => tracked_status(0, 0),
    upstream_track_gone: "[gone]" => UpstreamTracking::Gone,
    upstream_track_gone_with_ahead: "[ahead 4, gone]" => UpstreamTracking::Gone,
    upstream_track_unknown_component_ignored: "[unknown]" => tracked_status(0, 0),
    upstream_track_unknown_between: "[ahead 1, unknown, behind 2]" => tracked_status(1, 2),
    upstream_track_last_ahead_wins: "[ahead 1, ahead 4]" => tracked_status(4, 0),
    upstream_track_last_behind_wins: "[behind 5, behind 3]" => tracked_status(0, 3),
    upstream_track_no_space_after_prefix_ignored: "[ahead1]" => tracked_status(0, 0),
    upstream_track_leading_space_component_ignored: "[ ahead 1]" => tracked_status(0, 0),
}

macro_rules! upstream_track_invalid_cases {
    ($($name:ident: $input:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(parse_upstream_track($input).is_err());
            }
        )*
    };
}

upstream_track_invalid_cases! {
    upstream_track_rejects_missing_open_bracket: "ahead 1",
    upstream_track_rejects_missing_close_bracket: "[ahead 1",
    upstream_track_rejects_missing_open_with_close: "ahead 1]",
    upstream_track_rejects_non_numeric_ahead: "[ahead abc]",
    upstream_track_rejects_overflow_ahead: "[ahead 4294967296]",
    upstream_track_rejects_non_numeric_behind: "[behind xyz]",
    upstream_track_rejects_overflow_behind: "[behind 999999999999999999999]",
}
